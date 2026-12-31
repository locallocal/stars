//! Validate a launch before allocating a PTY. A resumed session keeps its
//! database ID and binding, while every new process gets a fresh generation.
use super::{Command, Core, Live, Update};
use crate::{
    agents::{SHELL, is_agent},
    collaboration::Inbox,
    hosts,
    jobs::{self, Owner},
    pty::Pty,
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
}

impl LaunchPlan {
    fn spawn(&self, core: &Core, id: i64, home: Option<&Path>) -> Result<(Pty, Option<Inbox>)> {
        let generation = core.generation;
        let tx = core.tx.clone();
        let emit = move |event| {
            let _ = tx.send(Command::Stream(id, generation, event));
        };
        let dimensions = core.views.size;
        if let Some(config) = &self.host {
            ensure!(config.root == self.root, "目标绑定的工作树不匹配");
            let pty = Pty::spawn_host(config, &self.agent, dimensions, emit)?;
            return Ok((pty, None));
        }

        let paths = core.db.launchers()?;
        let inbox = if is_agent(&self.agent) {
            let hook = core.tx.clone();
            Inbox::open(move |msg| {
                let _ = hook.send(Command::Hook(id, generation, msg));
            })
            .ok()
        } else {
            None
        };
        let pty = Pty::spawn(
            &self.agent,
            &self.root,
            paths.get(&self.agent).map(PathBuf::as_path),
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

    fn start(mut self, core: &mut Core) -> Result<i64> {
        if let Some(parent) = self.link.parent {
            ensure!(
                core.db
                    .sessions()?
                    .iter()
                    .any(|s| s.id == parent && (self.owner.is_some() || s.root == self.root)),
                "父会话不可用"
            );
        }
        if self.agent == SHELL.id || self.host.is_some() {
            self.link = Link::default();
        }
        let home = core.db.profile_home(self.link.profile, &self.agent)?;
        let (cols, rows) = core.views.size;
        let vt = Vt::new(cols, rows)?;
        let stats = if self.host.is_some() {
            Telemetry::new(SHELL.id, &self.root)
        } else if home.is_none() {
            Telemetry::new(&self.agent, &self.root)
        } else {
            Telemetry::for_profile(&self.agent, &self.root, home.as_deref())
        };
        core.db.visit(&self.root)?;
        let id = match self.existing {
            Some(id) => id,
            None => core.db.create(&self.root, &self.agent, &self.link)?,
        };
        core.generation += 1;
        let started = self
            .spawn(core, id, home.as_deref())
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
            link: self.link,
            root: self.root,
            agent: self.agent,
            metrics: Metrics::default(),
            pid: Some(pty.pid()),
            exit: None,
        };
        let live = Live {
            remote: self.host.is_some(),
            #[cfg(unix)]
            alias: None,
            #[cfg(unix)]
            clients: vec![],
            worker: Default::default(),
            owner: self.owner,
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

impl Core {
    pub(super) fn launch(
        &mut self,
        root: PathBuf,
        agent: String,
        existing: Option<i64>,
        mut link: Link,
    ) -> Result<i64> {
        let host = existing
            .map(|id| hosts::for_session(&self.db, id))
            .transpose()?
            .flatten();
        if let Some(id) = existing {
            link = self
                .db
                .sessions()?
                .into_iter()
                .find(|s| s.id == id && s.root == root && s.agent == agent)
                .context("会话已移除")?
                .link;
            if self.live.contains_key(&id) {
                self.views.select(Some(id));
                return Ok(id);
            }
        }
        LaunchPlan {
            root,
            agent,
            existing,
            link,
            owner: None,
            host,
        }
        .start(self)
    }

    pub(super) fn open_host(&mut self, id: i64, agent: String) -> Result<()> {
        let config = hosts::load(&self.db, id)?;
        LaunchPlan {
            root: config.root.clone(),
            agent,
            existing: None,
            link: Link::default(),
            owner: None,
            host: Some(config),
        }
        .start(self)?;
        Ok(())
    }

    pub(super) fn launch_job(&mut self, job: jobs::Launch) -> Result<i64> {
        ensure!(is_agent(&job.agent), "请选择 Agent");
        ensure!(
            !job.prompt.trim().is_empty() && job.prompt.len() <= super::delivery::MAX_PROMPT_BYTES,
            "任务为空或过长"
        );
        let kind = match job.owner {
            Owner::Run(_) => "run",
            Owner::Bot(_) => "bot",
            Owner::Race(_) => "race",
        };
        let id = LaunchPlan {
            root: job.root,
            agent: job.agent,
            existing: None,
            link: Link {
                profile: job.profile,
                parent: job.parent,
                kind: kind.into(),
                chat: false,
            },
            owner: Some(job.owner),
            host: None,
        }
        .start(self)?;
        self.queue_prompt(id, job.prompt);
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

    pub(super) fn exited(&mut self, id: i64, code: u32) -> Result<()> {
        let Some(mut live) = self.live.remove(&id) else {
            return Ok(());
        };
        if let Some(owner) = live.owner {
            if live.initial.is_some() {
                self.services.event(
                    owner,
                    jobs::Event::Failed(format!("Agent 在接收任务前退出 · {code}")),
                );
            }
            self.services.event(owner, jobs::Event::Exited(code));
        }
        if self.views.is_visible(id) {
            if self.views.active == Some(id) {
                self.refresh = Some(live.root.clone());
            }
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
        for (&id, l) in &self.live {
            if target.is_none_or(|t| t == id) {
                match l.pty.ports() {
                    Ok(p) => ports.extend(p),
                    Err(_) => failed = true,
                }
            }
        }
        self.send(Update::Guard(target, ports.into_iter().collect(), failed));
    }

    pub(super) fn close(&mut self, id: i64) -> Result<()> {
        if let Some(live) = self.live.get_mut(&id) {
            live.sample(&self.db, &self.ui, id, Some(-1))?;
            live.pty.kill()?;
            if let Some(owner) = live.owner {
                self.services.event(owner, jobs::Event::Exited(130));
            }
        }
        self.live.remove(&id);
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
