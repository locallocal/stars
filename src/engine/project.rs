//! Git and file reads stay on a serial worker. Only the engine may apply a
//! snapshot to the library, select a new project or start a worktree session.
use super::{Command, Core, Sender, Ui, Update, protocol::Reply};
use crate::{
    notes,
    projects::{self, Snapshot},
    redaction::{redact, sensitive},
    remote::Mode,
    session::Link,
    store::{
        Store,
        workspace::{Action, Setup},
    },
};
use anyhow::{Context, Result, ensure};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
    time::Instant,
};

pub(super) enum Scan {
    Symbols(Arc<Snapshot>, String, i64),
    Files(PathBuf, i64, Vec<PathBuf>),
    History(i64, PathBuf),
    Read(i64, PathBuf, Option<Setup>),
    Refresh(Arc<Snapshot>),
    Create(i64, PathBuf, String),
    Preview(PathBuf, String, bool),
}

pub(super) fn startup_project(
    db: &Store,
    mode: Mode,
    initial: Option<PathBuf>,
    restore_recent: bool,
) -> Result<Option<PathBuf>> {
    if initial.is_some() || !restore_recent {
        return Ok(initial);
    }
    if !mode.headless()
        && let Some(root) = db.selected_project()?
        && root.is_dir()
    {
        return Ok(Some(root));
    }
    Ok(db.roots()?.into_iter().find(|root| root.is_dir()))
}

pub(super) fn scanner(tx: Sender, ui: Ui) -> mpsc::Sender<Scan> {
    let (jobs, queue) = mpsc::channel::<Scan>();
    thread::spawn(move || {
        for job in queue {
            if let Err(e) = job.execute(&tx, &ui) {
                let _ = tx.send(Command::Failed(format!("{e:#}")));
            }
        }
    });
    jobs
}

impl Scan {
    fn execute(self, tx: &Sender, ui: &Ui) -> Result<()> {
        let update = match self {
            Self::Symbols(project, q, id) => {
                let results = crate::context::symbols(&project, q.trim_start_matches('#'));
                Update::Symbols(id, q, results)
            }
            Self::Files(root, id, files) => {
                let refs = files
                    .iter()
                    .take(24)
                    .map(|file| crate::context::reference(&root, file))
                    .collect::<Result<Vec<_>>>()?;
                Update::Seed(id, refs.join(" "))
            }
            Self::History(id, path) => Update::Messages(id, crate::transcript::history(&path)?),
            Self::Preview(path, file, diff) => {
                let contents = projects::preview(&path, &file, diff)?;
                Update::Preview(path, file, diff, contents)
            }
            Self::Read(space, root, setup) => return Self::inspect(tx, space, root, setup),
            Self::Refresh(base) => {
                // A checkout may be briefly unavailable. Report completion on
                // the background channel without cancelling a foreground edit.
                let snapshot = super::refresh::snapshot(&base);
                let _ = tx.send(Command::Refreshed(base, snapshot));
                return Ok(());
            }
            Self::Create(space, root, slug) => {
                let tree = projects::create_worktree(&root, &slug)?;
                return Self::inspect(tx, space, tree.path, None);
            }
        };
        let _ = ui.send_blocking(update);
        Ok(())
    }

    fn inspect(tx: &Sender, space: i64, root: PathBuf, setup: Option<Setup>) -> Result<()> {
        let snapshot = projects::inspect(&root)?;
        let _ = tx.send(Command::Inspected(space, Arc::new(snapshot), setup));
        Ok(())
    }
}

impl Core {
    pub(super) fn prepared(
        &mut self,
        path: PathBuf,
        agent: Option<String>,
        prompt: String,
        reply: Option<Reply>,
    ) -> Result<()> {
        let result = self.open_worktree(path, agent, prompt, reply.is_some());
        if let Some(ch) = reply {
            let _ = ch.send(result.map_err(|e| redact(&format!("{e:#}"))));
        } else {
            result?;
        }
        Ok(())
    }

    fn open_worktree(
        &mut self,
        path: PathBuf,
        agent: Option<String>,
        prompt: String,
        from_cli: bool,
    ) -> Result<String> {
        self.jobs
            .send(Scan::Read(self.db.current_workspace()?, path.clone(), None))?;
        let Some(agent) = agent else {
            return Ok(path.display().to_string());
        };
        let link = Link {
            profile: self.db.selected_profile(),
            ..Default::default()
        };
        let id = self.launch_plain(path.clone(), agent, link)?;
        if !prompt.is_empty() {
            if from_cli {
                self.queue_prompt(id, prompt);
            } else {
                self.send(Update::Seed(id, prompt));
            }
        }
        Ok(format!("{} · session #{id}", path.display()))
    }

    pub(super) fn workspace_action(&mut self, action: Action) -> Result<()> {
        if let Action::Add(root, setup) = action {
            crate::store::workspace::valid_name(&setup.name)?;
            ensure!(
                crate::agents::is_agent(&setup.agent) && self.db.has_profile(setup.profile)?,
                "请选择 Agent 和账号"
            );
            self.jobs
                .send(Scan::Read(self.db.current_workspace()?, root, Some(setup)))?;
            return Ok(());
        }
        let switching = matches!(action, Action::Create(..) | Action::Switch(..));
        let saving = matches!(action, Action::Save(..));
        self.db.change_workspace(action)?;
        if saving {
            return Ok(());
        }
        if switching {
            self.hide_browser();
            self.run_host.close();
            self.refresh = Default::default();
            self.views.select(None);
            self.views.show(Vec::new());
        }
        self.library()?;
        if switching {
            let _ = self.services.bots.send(crate::bots::Request::Refresh);
            let _ = self.services.hosts.send(crate::hosts::Request::Refresh);
            if let Some(path) = startup_project(&self.db, self.mobile.mode, None, true)? {
                self.jobs
                    .send(Scan::Read(self.db.current_workspace()?, path, None))?;
            }
        }
        Ok(())
    }

    pub(super) fn inspected(
        &mut self,
        space: i64,
        s: Arc<Snapshot>,
        setup: Option<Setup>,
    ) -> Result<()> {
        let active = self.db.current_workspace()? == space;
        if !active && setup.is_none() {
            return Ok(());
        }
        if let Some(main) = s.worktrees.first()
            && main.path != s.root
        {
            self.db.register_tree(&main.path, &s.root)?;
        }
        let request = if let Some(setup) = setup
            && let Some(id) = self.db.add_project(space, &s.root, &setup.name)?
        {
            crate::bots::Request::Project {
                id,
                agent: setup.agent,
                profile: setup.profile,
                host: setup.host,
            }
        } else {
            crate::bots::Request::Refresh
        };
        if !active {
            let _ = self.services.bots.send(request);
            self.send(Update::Workspace(Box::new(self.db.catalog()?)));
            return Ok(());
        }
        if self.mobile.mode.headless() {
            self.db.visit(&s.root)?;
            ensure!(self.db.contains_project(&s.root)?, "项目已属于其他工作区");
        } else {
            self.db.select_project(&s.root)?;
        }
        self.library()?;
        let _ = self.services.bots.send(request);

        if self.host_root.as_ref().is_some_and(|r| r != &s.root) {
            self.hide_browser();
        }
        if !self.mobile.mode.headless() {
            self.refresh.select(s.clone(), Instant::now());
        }
        self.send(Update::Project(s.clone(), true));
        let _ = self.services.runs.send(crate::runs::Request::Refresh);
        let _ = self.services.race.send(crate::race::Request::Select(None));
        self.send(Update::Address(
            s.root.clone(),
            self.db.preview_for(&s.root),
        ));
        let notes = crate::notes::refresh(&self.db.0, &s)?;
        self.publish_notes(s.root.clone(), notes);
        Ok(())
    }

    pub(super) fn forget(&mut self, root: PathBuf) -> Result<()> {
        ensure!(
            !self.live.values().any(|l| l.root == root
                || self
                    .db
                    .0
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM project WHERE root=?1 AND parent=?2)",
                        rusqlite::params![l.root.to_string_lossy(), root.to_string_lossy()],
                        |r| r.get::<_, bool>(0)
                    )
                    .unwrap_or(true)),
            "请先关闭该项目所有运行中的会话"
        );
        if self.host_root.as_ref() == Some(&root) {
            self.hide_browser();
        }
        self.db.remove_project(&root)?;
        let _ = self.services.bots.send(crate::bots::Request::Refresh);
        let _ = self.services.hosts.send(crate::hosts::Request::Refresh);
        self.refresh.forget(&root);
        self.library()
    }

    pub(super) fn history(&self, id: i64) -> Result<()> {
        if let Some(path) = self
            .db
            .sessions()?
            .into_iter()
            .find(|s| s.id == id && !self.live.contains_key(&id))
            .and_then(|s| s.metrics.transcript)
        {
            self.jobs.send(Scan::History(id, path))?;
        }
        Ok(())
    }

    pub(super) fn notes(&mut self, request: notes::Request) -> Result<()> {
        let root = request.root().to_owned();
        self.publish_notes(root, notes::handle(&self.db.0, request)?);
        Ok(())
    }

    pub(super) fn run_preview(&mut self, target: Option<(i64, String)>) -> Result<()> {
        self.run_host.close();
        let Some((id, target)) = target else {
            return Ok(());
        };
        self.run_host.position(0., 0., 0., 0.);
        let ui = self.ui.clone();
        let result = self
            .db
            .sessions()?
            .into_iter()
            .find(|s| s.id == id)
            .context("找不到工作树")
            .and_then(|s| {
                self.run_host.open(&s.root, &target, move |text| {
                    let _ = ui.send_blocking(Update::Seed(id, text));
                })
            });
        if let Err(e) = result {
            self.send(Update::RunPreviewError(id, redact(&format!("{e:#}"))));
        }
        Ok(())
    }

    pub(super) fn browser(&mut self, root: PathBuf, target: String) -> Result<()> {
        ensure!(self.db.roots()?.contains(&root), "请先打开项目");
        let ui = self.ui.clone();
        let path = root.clone();
        self.host.open(&root, &target, move |s| {
            let _ = ui.send_blocking(Update::Picked(path.clone(), s));
        })?;
        self.host_root = Some(root.clone());
        if !sensitive(&target) && !target.contains(['?', '#']) {
            self.db.0.execute(
                "INSERT OR REPLACE INTO preview_target VALUES(?1,?2)",
                rusqlite::params![root.to_string_lossy(), target],
            )?;
        }
        self.send(Update::Address(root, Some(target)));
        Ok(())
    }

    pub(super) fn hide_browser(&mut self) {
        self.host.close();
        self.host_root = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn unchanged_and_unavailable_roots_do_not_fail_a_foreground_operation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = Arc::new(projects::inspect(dir.path())?);
        let (tx, commands) = mpsc::sync_channel(2);
        let (ui, updates) = async_channel::bounded(2);
        Scan::Refresh(base.clone()).execute(&tx, &ui)?;
        assert!(
            matches!(commands.try_recv()?, Command::Refreshed(_, Some(s))
            if Arc::ptr_eq(&s, &base))
        );
        dir.close()?;
        Scan::Refresh(base).execute(&tx, &ui)?;
        assert!(matches!(commands.try_recv()?, Command::Refreshed(_, None)));
        assert!(updates.try_recv().is_err());
        Ok(())
    }

    #[test]
    fn background_visits_do_not_redirect_desktop_restore() -> Result<()> {
        let db = Store::memory()?;
        let dir = tempfile::tempdir()?;
        let foreground = dir.path().join("workspace");
        let job = dir.path().join("worktree");
        std::fs::create_dir(&foreground)?;
        std::fs::create_dir(&job)?;
        let startup = |initial, restore| startup_project(&db, Mode::Desktop, initial, restore);
        assert_eq!(startup(None, true)?, None);
        db.select_project(&foreground)?;
        db.visit(&job)?;
        assert_eq!(db.roots()?, [job.clone(), foreground.clone()]);
        assert_eq!(startup(None, true)?, Some(foreground.clone()));
        assert_eq!(startup(None, false)?, None);
        for restore in [false, true] {
            assert_eq!(startup(Some(job.clone()), restore)?, Some(job.clone()));
        }
        assert_eq!(
            startup_project(&db, Mode::Daemon(None), None, true)?,
            Some(job.clone())
        );
        std::fs::remove_dir(&foreground)?;
        assert_eq!(startup(None, true)?, Some(job));
        Ok(())
    }

    #[test]
    fn failed_preview_returns_to_engine_and_scanner_keeps_serving_the_ui() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        std::fs::write(root.join("hello.rs"), "fn main() {}")?;
        let (tx, commands) = mpsc::sync_channel(4);
        let (ui, updates) = async_channel::bounded(4);
        let jobs = scanner(tx, ui);
        for file in ["missing.rs", "hello.rs"] {
            jobs.send(Scan::Preview(root.clone(), file.into(), false))?;
        }
        drop(jobs);
        assert!(matches!(
            commands.recv_timeout(Duration::from_secs(5))?,
            Command::Failed(_)
        ));
        assert!(
            matches!(updates.recv_blocking()?,Update::Preview(path,file,false,text)
            if path==root && file=="hello.rs" && text=="fn main() {}")
        );
        Ok(())
    }
}
