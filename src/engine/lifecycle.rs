//! Validate a launch before allocating a PTY. A resumed session keeps its
//! database ID and binding, while every new process gets a fresh generation.
use super::{Command, Core, Live, Update};
use crate::{
    agents::{SHELL, is_agent, is_program},
    bots::tools::Runtime,
    collaboration::Inbox,
    hosts,
    jobs::{self, Owner},
    pty::{self, Launcher, Pty},
    session::{Link, Metrics, Session},
    telemetry::Telemetry,
    vt::Vt,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

struct LaunchPlan {
    root: PathBuf,
    agent: String,
    existing: Option<i64>,
    link: Link,
    owner: Option<Owner>,
    host: Option<hosts::Config>,
    args: Vec<String>,
    managed_prompt: Option<String>,
}

impl LaunchPlan {
    fn local(root: PathBuf, agent: String, link: Link) -> Self {
        Self {
            root,
            agent,
            link,
            existing: None,
            owner: None,
            host: None,
            args: Vec::new(),
            managed_prompt: None,
        }
    }

    fn spawn(
        &mut self,
        core: &Core,
        id: i64,
        home: Option<&Path>,
        bot: Option<&Runtime>,
    ) -> Result<(Pty, Option<Inbox>)> {
        let generation = core.generation;
        let tx = core.tx.clone();
        let emit = move |event| {
            let _ = tx.send(Command::Stream(id, generation, event));
        };
        let dimensions = pty::size(core.views.size, core.views.cell);
        if let Some(config) = &self.host {
            ensure!(config.root == self.root, "目标绑定的项目目录不匹配");
            let pty = if let Some(prompt) = self.managed_prompt.take() {
                let tx = core.tx.clone();
                Pty::spawn_managed(config, &self.agent, prompt, emit, move |answer| {
                    let _ = tx.send(Command::Hook(
                        id,
                        generation,
                        None,
                        crate::session::Message {
                            role: "system".into(),
                            title: "worker_done".into(),
                            text: answer,
                            ..Default::default()
                        },
                    ));
                })?
            } else {
                Pty::spawn_host(config, &self.agent, dimensions, emit)?
            };
            return Ok((pty, None));
        }

        let paths = core.db.launchers()?;
        let inbox = if is_agent(&self.agent) {
            let hook = core.tx.clone();
            let result = Inbox::open(move |turn, msg| {
                let _ = hook.send(Command::Hook(id, generation, turn, msg));
            });
            // The bot's authenticated commands and job reports require IPC.
            if bot.is_some() {
                Some(result?)
            } else {
                result.ok()
            }
        } else {
            None
        };
        let pty = Pty::spawn(
            Launcher {
                id: &self.agent,
                configured: paths.get(&self.agent).map(PathBuf::as_path),
                args: &self.args,
                bot,
            },
            &self.root,
            home,
            inbox
                .as_ref()
                .map(Inbox::path)
                .as_deref()
                .map(|path| (path, id, core.server.path.as_path())),
            dimensions,
            emit,
        )?;
        Ok((pty, inbox))
    }

    fn register(&self, core: &Core, id: i64) -> Result<i64> {
        if let Some(config) = &self.host
            && self.existing.is_none()
        {
            hosts::remember(&core.db, id, config.id)?;
            let _ = core.services.hosts.send(hosts::Request::Refresh);
        }
        core.db.begin_run(id)
    }

    fn bot_id(&self, db: &crate::store::Store) -> Result<Option<i64>> {
        let id = match (self.owner, self.existing) {
            (Some(Owner(job)), existing) => {
                let bot = db.job_bot_id(job, &self.root, &self.agent, self.link.profile)?;
                if let Some(id) = existing {
                    ensure!(db.session_bot_id(id)? == bot, "无法验证此会话所属的助手");
                }
                bot
            }
            (None, Some(session)) if self.link.kind == "bot" => db.session_bot_id(session)?,
            _ => {
                // The link on a fresh desktop/branch request is caller-supplied.
                ensure!(self.link.kind != "bot", "无法验证此会话所属的助手");
                return Ok(None);
            }
        };
        ensure!(
            is_agent(&self.agent) && self.root.canonicalize()? == self.root,
            "无法验证此会话所属的助手"
        );
        let host: Option<i64> =
            db.0.query_row("SELECT host FROM bot_config WHERE id=?1", [id], |r| {
                r.get(0)
            })?;
        ensure!(
            host == self.host.as_ref().map(|c| c.id),
            "助手的运行环境已更改"
        );
        Ok(Some(id))
    }

    fn start(mut self, core: &mut Core) -> Result<i64> {
        ensure!(is_program(&self.agent), "未知的启动程序");
        if let Some(parent) = self.link.parent {
            ensure!(
                core.db.0.query_row(
                    "SELECT EXISTS(SELECT 1 FROM session WHERE id=?1 AND root=?2)",
                    rusqlite::params![parent, self.root.to_string_lossy()],
                    |r| r.get::<_, bool>(0)
                )?,
                "父会话不可用"
            );
        }
        let bot_id = self.bot_id(&core.db)?;
        if self.agent == SHELL.id {
            self.link = Link::default();
        }
        if self.host.is_some() {
            ensure!(self.link.profile == 0, "远端会话仅使用目标环境的登录账号");
        }
        if self.existing.is_some() && self.link.profile != 0 {
            ensure!(
                core.db.has_profile(self.link.profile)?,
                "账号已删除，无法重新启动此会话"
            );
        }
        let home = core.db.profile_home(self.link.profile, &self.agent)?;
        let bot = bot_id
            .filter(|_| self.host.is_none())
            .map(|id| {
                Runtime::prepare(
                    &core.db,
                    id,
                    &self.agent,
                    self.link.profile,
                    home.as_deref(),
                )
            })
            .transpose()?;
        let log_home = bot
            .as_ref()
            .map(|scope| scope.home.as_path())
            .or(home.as_deref());
        let (cols, rows) = core.views.size;
        let vt = Vt::new(cols, rows, &core.views.settings, core.views.cell)?;
        let stats = if self.host.is_some() || !core.views.settings.native_logs {
            Telemetry::terminal_only(&self.root)
        } else if log_home.is_none() {
            Telemetry::new(&self.agent, &self.root)
        } else {
            Telemetry::for_profile(&self.agent, &self.root, log_home)
        };
        if self.owner.is_none() {
            if self.existing.is_none() {
                core.db.visit(&self.root)?;
            }
            ensure!(
                core.db.contains_project(&self.root)?,
                "项目已属于其他工作区"
            );
        }
        let id = match (self.existing, bot_id) {
            (Some(id), _) => id,
            (None, Some(bot_id)) => {
                core.db
                    .create_bot_session(&self.root, &self.agent, &self.link, bot_id)?
            }
            (None, None) => core.db.create(&self.root, &self.agent, &self.link)?,
        };
        core.generation += 1;
        let started = self
            .spawn(core, id, home.as_deref(), bot.as_ref())
            .and_then(|(pty, inbox)| {
                let run = self.register(core, id)?;
                Ok((pty, inbox, run))
            });
        let (pty, inbox, run) = match started {
            Ok(process) => process,
            Err(e) => {
                if self.existing.is_none() {
                    core.db.delete(id)?;
                }
                core.detect()?;
                return Err(e);
            }
        };
        let session = Session {
            id,
            bot_id,
            link: self.link,
            root: self.root,
            agent: self.agent,
            metrics: Metrics::default(),
            pid: Some(pty.pid()),
            exit: None,
        };
        let live = Live {
            profile: session.link.profile,
            remote: self.host.is_some(),
            #[cfg(unix)]
            alias: None,
            #[cfg(unix)]
            clients: vec![],
            worker: Default::default(),
            owner: self.owner,
            coordinator: bot.as_ref().is_some_and(|scope| scope.coordinator),
            bot_access: bot.map(|scope| scope.access),
            size: (cols, rows),
            initial: None,
            vt,
            pty,
            stats,
            last: session.metrics.clone(),
            run,
            accounted: Metrics::default(),
            _inbox: inbox,
            messages: vec![],
            agent: session.agent.clone(),
            outbox: None,
            generation: core.generation,
            root: session.root.clone(),
        };
        core.started(session, live)?;
        Ok(id)
    }
}

fn reserve_bot(db: &crate::store::Store, bot: i64, session: i64) -> Result<()> {
    ensure!(db.0.execute("INSERT OR IGNORE INTO bot_resume(bot,session)
        SELECT ?1,?2 WHERE NOT EXISTS(
            SELECT 1 FROM bot_job WHERE bot=?1 AND state IN ('launching','running','waiting','approval','planning','queued')
        )",rusqlite::params![bot,session])?==1,"该助手已有任务或活动会话");
    Ok(())
}

impl Live {
    pub(super) fn idle_job(&self) -> bool {
        self.owner.is_some()
            && self.worker.done()
            && self.initial.is_none()
            && self.outbox.is_none()
            && self.approval().is_none()
    }
}

impl Core {
    /// Branches and daemon clients cannot opt into the
    /// desktop user's private launch arguments.
    pub(super) fn launch_plain(&mut self, root: PathBuf, agent: String, link: Link) -> Result<i64> {
        LaunchPlan::local(root, agent, link).start(self)
    }

    pub(super) fn start_desktop(
        &mut self,
        root: PathBuf,
        agent: String,
        existing: Option<i64>,
        link: Link,
    ) -> Result<i64> {
        let mut plan = LaunchPlan::local(root, agent, link);
        if let Some(id) = existing {
            plan.existing = Some(id);
            plan.host = hosts::for_session(&self.db, id)?;
            plan.link = self
                .db
                .sessions()?
                .into_iter()
                .find(|s| s.id == id && s.root == plan.root && s.agent == plan.agent)
                .context("会话已移除")?
                .link;
            if self.live.contains_key(&id) {
                self.views.select(Some(id));
                return Ok(id);
            }
            if plan.link.kind == "bot" {
                let bot = self.db.session_bot_id(id)?;
                ensure!(plan.host.is_none(), "请在任务看板中重新执行远程任务");
                // A reopened historical PTY has no scheduler job. It must
                // reserve the same execution slot as a queued assignment.
                reserve_bot(&self.db, bot, id)?;
                let result = plan.start(self);
                if result.is_err() {
                    self.release_bot(id)?;
                }
                return result;
            }
        } else if !self.mobile.mode.headless()
            && is_agent(&plan.agent)
            && let Some(args) = self.views.settings.agent_args.get(&plan.agent)
        {
            plan.args.clone_from(args);
        }
        plan.start(self)
    }

    pub(super) fn open_host(&mut self, id: i64, agent: String, root: PathBuf) -> Result<()> {
        let config = hosts::for_project(&self.db, id, &root, false)?;
        let mut plan = LaunchPlan::local(config.root.clone(), agent, Link::default());
        plan.host = Some(config);
        plan.start(self)?;
        Ok(())
    }

    pub(super) fn launch_job(&mut self, job: jobs::Launch) -> Result<i64> {
        ensure!(is_agent(&job.agent), "请选择 Agent");
        ensure!(
            !job.prompt.trim().is_empty() && job.prompt.len() <= super::delivery::MAX_PROMPT_BYTES,
            "任务为空或过长"
        );
        let bot = self
            .db
            .job_bot_id(job.owner.0, &job.root, &job.agent, job.profile)?;
        let host: Option<i64> =
            self.db
                .0
                .query_row("SELECT host FROM bot_config WHERE id=?1", [bot], |row| {
                    row.get(0)
                })?;
        let mut existing = None;
        if let Some((id, same_runtime)) = self.db.project_chat(bot)? {
            let compatible = same_runtime && hosts::session_matches(&self.db, id, host)?;
            if let Some(live) = self.live.get_mut(&id) {
                ensure!(
                    live.pty.has_exited() || live.idle_job(),
                    "该助手已有任务或活动会话"
                );
                if compatible && !live.remote && !live.pty.has_exited() {
                    ensure!(job.root.canonicalize()? == job.root, "工作目录已变化");
                    // Only the scheduler ticket changes between turns. Keep
                    // the native conversation, process and usage ledger.
                    live.owner = Some(job.owner);
                    self.queue_prompt(id, job.prompt);
                    return Ok(id);
                }
                // Remote commands are one-shot. Their completion hook may
                // precede the matching PTY exit by a single engine tick.
                self.exited(id, 0)?;
            }
            existing = compatible.then_some(id);
        }
        let host = host
            .map(|id| hosts::for_project(&self.db, id, &job.root, true))
            .transpose()?;
        let mut prompt = Some(job.prompt);
        let id = LaunchPlan {
            root: job.root,
            agent: job.agent,
            existing,
            link: Link {
                profile: job.profile,
                parent: None,
                kind: "bot".into(),
                chat: false,
            },
            owner: Some(job.owner),
            managed_prompt: if host.is_some() { prompt.take() } else { None },
            host,
            args: Vec::new(),
        }
        .start(self)?;
        if let Some(prompt) = prompt {
            self.queue_prompt(id, prompt);
        }
        Ok(id)
    }

    fn started(&mut self, session: Session, live: Live) -> Result<()> {
        let background = live.owner.is_some() || self.mobile.mode.headless();
        let id = session.id;
        self.live.insert(id, live);
        if background {
            return self.library();
        }
        self.views.select(Some(id));
        self.send(Update::Started(session));
        self.send(Update::Limits(self.db.limits()?));
        Ok(())
    }

    fn release_bot(&self, id: i64) -> Result<()> {
        if self
            .db
            .0
            .execute("DELETE FROM bot_resume WHERE session=?1", [id])?
            > 0
        {
            let _ = self.services.bots.send(crate::bots::Request::Refresh);
        }
        Ok(())
    }

    pub(super) fn exited(&mut self, id: i64, code: u32) -> Result<()> {
        let Some(mut live) = self.live.remove(&id) else {
            return Ok(());
        };
        if live.owner.is_none() && live.bot_access.is_some() {
            self.release_bot(id)?;
        }
        if let Some(owner) = live.owner {
            if live.initial.is_some() {
                self.services.event(
                    owner,
                    jobs::Event::Failed(format!("Agent 在接收任务前退出 · {code}")),
                );
            }
            self.services.event(owner, jobs::Event::Exited(code));
        }
        self.refresh.mark(&live.root);
        if self.views.is_visible(id) {
            self.send(Update::Frame(id, Arc::new(live.vt.frame()?)));
        }
        live.sample(&self.db, &self.ui, id, Some(i64::from(code)))?;
        self.send(Update::Exited(id, code));
        self.send(Update::Limits(self.db.limits()?));
        Ok(())
    }

    pub(super) fn check_ports(&self, target: Option<i64>) {
        let mut ports = BTreeSet::new();
        let mut failed = false;
        let mut running = 0;
        for (&id, l) in &self.live {
            if target.is_none_or(|t| t == id) {
                if target.is_some() || !l.idle_job() {
                    running += 1;
                }
                match l.pty.ports() {
                    Ok(p) => ports.extend(p),
                    Err(_) => failed = true,
                }
            }
        }
        self.send(Update::Guard(
            target,
            ports.into_iter().collect(),
            failed,
            running,
        ));
    }

    pub(super) fn close(&mut self, id: i64) -> Result<()> {
        if let Some(live) = self.live.get_mut(&id) {
            live.sample(&self.db, &self.ui, id, Some(-1))?;
            live.pty.kill()?;
            if let Some(owner) = live.owner {
                self.services.event(owner, jobs::Event::Exited(130));
            }
        }
        if let Some(live) = self.live.remove(&id)
            && live.owner.is_none()
            && live.bot_access.is_some()
        {
            self.release_bot(id)?;
        }
        self.db.delete(id)?;
        if self.views.active == Some(id) {
            self.views.select(None);
        }
        self.library()
    }

    pub(super) fn close_all(&mut self) -> Result<()> {
        for (&id, live) in &mut self.live {
            live.sample(&self.db, &self.ui, id, Some(-1))?;
            live.pty.kill()?;
        }
        self.live.clear();
        self.host = Default::default();
        self.send(Update::Quit);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::reserve_bot;
    use crate::store::Store;
    use anyhow::Result;

    #[test]
    fn a_reopened_bot_session_cannot_bypass_active_or_pending_work() -> Result<()> {
        let db = Store::memory()?;
        db.0.execute_batch(
            "
            CREATE TABLE bot_job(bot INTEGER,state TEXT);
            CREATE TABLE bot_resume(bot INTEGER PRIMARY KEY,session INTEGER UNIQUE);
            INSERT INTO bot_job VALUES(1,'done'),(2,'queued'),(3,'approval'),(4,'running'),(6,'planning');
        ",
        )?;
        reserve_bot(&db, 1, 101)?;
        assert!(reserve_bot(&db, 1, 102).is_err());
        for bot in [2, 3, 4, 6] {
            assert!(reserve_bot(&db, bot, 103).is_err());
        }
        reserve_bot(&db, 5, 105)?;
        db.0.execute("DELETE FROM bot_resume WHERE session=101", [])?;
        reserve_bot(&db, 1, 102)?;
        Ok(())
    }
}
