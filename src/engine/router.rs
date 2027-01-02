//! Only route here. Each destination owns its validation, effects and replies.
use super::{Command, Core, Update, project::Scan};
use crate::{agents::is_agent, jobs, redaction::redact};
use anyhow::{Result, ensure};
use std::{ops::ControlFlow, sync::mpsc, time::Instant};

fn forward<T>(tx: &mpsc::Sender<T>, request: T, service: &str) -> Result<()> {
    tx.send(request)
        .map_err(|_| anyhow::anyhow!("{service}服务已停止"))
}

impl Core {
    pub(super) fn dispatch(&mut self, cmd: Command) -> Result<ControlFlow<()>> {
        use Command::*;
        match cmd {
            Hosts(r) => forward(&self.services.hosts, r, "运行环境")?,
            Runs(r) => forward(&self.services.runs, r, "任务编排")?,
            Bots(r @ crate::bots::Request::Change(crate::bots::Change::Create { .. })) => {
                if let Err(error) = forward(&self.services.bots, r, "助手") {
                    self.send(Update::Bots(crate::bots::Event::Created(Err(
                        error.to_string()
                    ))));
                }
            }
            Bots(r) => forward(&self.services.bots, r, "助手")?,
            Race(r) => {
                let profile = match &r {
                    crate::race::Request::New { profile, .. } => {
                        ensure!(self.db.has_profile(*profile)?, "找不到此账号");
                        Some(*profile)
                    }
                    _ => None,
                };
                forward(&self.services.race, r, "方案对比")?;
                if let Some(id) = profile {
                    self.preparing_races.push(id);
                }
            }
            RacePrepared(id) => {
                if let Some(i) = self.preparing_races.iter().position(|&p| p == id) {
                    self.preparing_races.swap_remove(i);
                }
            }
            Issues(r) => forward(&self.services.issues, r, "外部任务")?,
            Remote(r) => {
                self.mobile.run(r, &self.db)?;
            }
            Mobile(r) => self.companion(r),
            #[cfg(unix)]
            Attach(r) => self.attach(r),
            Cli(c) => self.dispatch_cli(c),
            Launch(job) => {
                let owner = job.owner;
                let result = match self.launch_job(job) {
                    Ok(id) => jobs::Event::Started(id),
                    Err(e) => jobs::Event::Failed(redact(&format!("{e:#}"))),
                };
                self.services.event(owner, result);
            }
            Reply(reply) => self.reply_to_job(reply)?,
            OpenHost(id, agent, root) => self.open_host(id, agent, root)?,
            Workspace(action) => self.workspace_action(action)?,
            RefreshWorkspace => self.send(Update::Workspace(Box::new(self.db.catalog()?))),
            Start(root, agent, existing, link) => {
                ensure!(self.db.contains_project(&root)?, "项目不在此工作区");
                self.start_desktop(root, agent, existing, link)?;
            }
            Branch(root, agent, link, text) => {
                ensure!(self.db.contains_project(&root)?, "项目不在此工作区");
                ensure!(link.parent.is_some() && is_agent(&agent), "请选择 Agent");
                let id = self.launch_plain(root, agent, link)?;
                self.send(Update::Seed(id, text));
            }
            Prepared(path, agent, prompt, reply) => self.prepared(path, agent, prompt, reply)?,
            Inspect(path) => {
                self.jobs
                    .send(Scan::Read(self.db.current_workspace()?, path, None))?
            }
            WindowActive(active) => {
                self.refresh
                    .window_active(active, &self.jobs, Instant::now())?
            }
            // A save refreshes the tree without reselecting a project that
            // the user may already have left while the write was in flight.
            FileSaved(path) => self.refresh.mark(&path),
            Inspected(workspace, s, setup) => self.inspected(workspace, s, setup)?,
            Refreshed(base, snapshot) => self.refreshed(base, snapshot),
            Forget(root) => self.forget(root)?,
            Failed(e) => self.error(e),
            Preview(path, file, diff) => self.jobs.send(Scan::Preview(path, file, diff))?,
            Create(path, slug) => {
                self.jobs
                    .send(Scan::Create(self.db.current_workspace()?, path, slug))?
            }
            Symbols(project, q, id) => self.jobs.send(Scan::Symbols(project, q, id))?,
            Files(root, id, files) => self.jobs.send(Scan::Files(root, id, files))?,
            History(id) => self.history(id)?,
            Notes(root, request) => {
                ensure!(request.root() == root, "批注不属于当前项目");
                self.notes(request)?;
            }
            Detect => self.detect()?,
            TerminalSettings(settings, cell) => self.set_terminal_settings(settings, cell)?,
            Configure(id, path) => self.configure(id, path)?,
            Profile(id) => {
                self.db.select_profile(id)?;
                self.profiles()?;
            }
            AddProfile(name) => {
                let id = self.db.add_profile(&name)?;
                self.db.select_profile(id)?;
                self.profiles()?;
            }
            DeleteProfile(id) => {
                ensure!(id != 0, "默认账号不能删除");
                ensure!(
                    !self.preparing_races.contains(&id),
                    "请等待方案对比启动完成"
                );
                ensure!(
                    !self.live.values().any(|l| l.profile == id),
                    "请先关闭使用此账号的运行中会话"
                );
                self.db.delete_profile(id)?;
                self.profiles()?;
            }
            Budget(id, short, long) => {
                self.db.budget(id, short, long)?;
                self.profiles()?;
            }
            Dashboard => self.dashboard()?,
            View(id, chat) => self.db.set_view(id, chat)?,
            Hook(id, g, msg) => self.hook(id, g, msg),
            Deliver(id, text, notes) => self.deliver(id, text, notes)?,
            RunPreview(target) => self.run_preview(target)?,
            RunBounds([x, y, w, h]) => self.run_host.position(x, y, w, h),
            #[cfg(all(feature = "desktop", target_os = "macos"))]
            PreviewLanguage(index) => {
                self.host.set_language(index);
                self.run_host.set_language(index);
            }
            Browser(root, target) => self.browser(root, target)?,
            HideBrowser => self.hide_browser(),
            Position([x, y, w, h]) => self.host.position(x, y, w, h),
            Select(id) => self.views.select(id),
            Visible(ids) => self.views.show(ids),
            Size(id, cols, rows) => self.set_size(id, cols, rows)?,
            Stream(id, g, event) => self.stream(id, g, event)?,
            Input(id, input) => self.input(id, input)?,
            Check(target) => self.check_ports(target),
            Close(Some(id)) => self.close(id)?,
            Close(None) => {
                self.close_all()?;
                return Ok(ControlFlow::Break(()));
            }
            Shutdown => return Ok(ControlFlow::Break(())),
        }
        Ok(ControlFlow::Continue(()))
    }
}
