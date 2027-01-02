//! A single engine thread owns PTYs, Ghostty state and the session ledger.
//! Background workers return commands through the same queue as the desktop.
mod access;
mod catalog;
mod cli;
mod delivery;
#[cfg(feature = "desktop")]
mod health;
mod lifecycle;
mod project;
mod protocol;
mod reactor;
mod refresh;
mod router;
mod terminal;
#[cfg(all(test, unix))]
mod tests;

use self::{
    delivery::{Delivery, Initial, Worker},
    project::Scan,
    protocol::Ui,
    terminal::Views,
};
use crate::{
    bots,
    collaboration::Inbox,
    hosts, integrations as issues,
    jobs::{self, Owner},
    pty::Pty,
    race,
    redaction::redact,
    remote, runs,
    session::{Message, Metrics},
    store::Store,
    telemetry::Telemetry,
    vt::Vt,
};
use anyhow::Result;
#[cfg(feature = "desktop")]
pub(crate) use health::HealthSample;
pub(crate) use protocol::{Command, Sender, Update};
#[cfg(unix)]
use std::sync::Arc;
use std::{collections::HashMap, path::PathBuf, sync::mpsc, thread, time::Instant};

pub(crate) fn start(initial: Option<PathBuf>) -> (Sender, async_channel::Receiver<Update>) {
    start_as(initial, remote::Mode::Desktop)
}

pub(crate) fn start_as(
    initial: Option<PathBuf>,
    mode: remote::Mode,
) -> (Sender, async_channel::Receiver<Update>) {
    start_with_restore(initial, mode, true)
}

pub(crate) fn start_with_restore(
    initial: Option<PathBuf>,
    mode: remote::Mode,
    restore_recent: bool,
) -> (Sender, async_channel::Receiver<Update>) {
    let (ui, events) = async_channel::bounded(64);
    let (tx, rx) = mpsc::sync_channel(1024);
    let sender = tx.clone();
    thread::spawn(
        move || match Core::open(sender, ui.clone(), mode, initial, restore_recent) {
            Ok(mut core) => core.run(rx),
            Err(e) => {
                let _ = ui.send_blocking(Update::Unavailable(redact(&format!(
                    "后台初始化失败 · {e:#}"
                ))));
            }
        },
    );
    (tx, events)
}

struct Core {
    mobile: remote::Server,
    server: crate::cli::Server,
    services: Services,
    db: Store,
    ui: Ui,
    tx: Sender,
    jobs: mpsc::Sender<Scan>,
    live: HashMap<i64, Live>,
    preparing_races: Vec<i64>,
    views: Views,
    generation: u64,
    refresh: refresh::Refresh,
    host: crate::preview::Host,
    run_host: crate::preview::Host,
    host_root: Option<PathBuf>,
    quota_refresh: Instant,
    #[cfg(feature = "desktop")]
    health: Option<mpsc::SyncSender<()>>,
}

/// Owned by the engine until the corresponding PTY exits or is closed.
/// A session ID can survive restarts. The generation identifies this PTY only.
struct Live {
    profile: i64,
    bot_access: Option<String>,
    generation: u64,
    run: i64,
    root: PathBuf,
    agent: String,
    remote: bool,
    #[cfg(unix)]
    alias: Option<String>,
    #[cfg(unix)]
    clients: Vec<async_channel::Sender<Arc<[u8]>>>,
    vt: Vt,
    pty: Pty,
    size: (u16, u16),
    owner: Option<Owner>,
    worker: Worker,
    initial: Option<Initial>,
    outbox: Option<Delivery>,
    _inbox: Option<Inbox>,
    stats: Telemetry,
    accounted: Metrics,
    last: Metrics,
    messages: Vec<Message>,
}

impl Core {
    fn open(
        tx: Sender,
        ui: Ui,
        mode: remote::Mode,
        initial: Option<PathBuf>,
        restore_recent: bool,
    ) -> Result<Self> {
        let db = Store::open().or_else(|e| {
            if mode.headless() {
                return Err(e);
            }
            let _ = ui.send_blocking(Update::Error(redact(&format!(
                "无法写入本地索引，使用临时会话 · {e}"
            ))));
            Store::memory()
        })?;
        let server = crate::cli::listen(tx.clone())?;
        let core = Self {
            mobile: remote::Server::new(mode, tx.clone(), ui.clone(), &db)?,
            services: Services::start(tx.clone(), ui.clone()),
            jobs: project::scanner(tx.clone(), ui.clone()),
            #[cfg(feature = "desktop")]
            health: (!mode.headless()).then(|| health::start(ui.clone())),
            server,
            db,
            ui,
            tx,
            live: HashMap::new(),
            preparing_races: Vec::new(),
            views: Views::default(),
            generation: 0,
            refresh: refresh::Refresh::default(),
            host: Default::default(),
            run_host: crate::preview::Host::docked(),
            host_root: None,
            quota_refresh: Instant::now(),
        };
        let initial = project::startup_project(&core.db, mode, initial, restore_recent)?;
        core.library()?;
        core.detect()?;
        core.profiles()?;
        if let Some(path) = initial {
            core.jobs
                .send(Scan::Read(core.db.current_workspace()?, path, None))?;
        }
        Ok(core)
    }

    fn send(&self, e: Update) {
        let _ = self.ui.send_blocking(e);
    }
    fn error(&self, msg: String) {
        self.send(Update::Error(redact(&msg)));
    }
}

struct Services {
    hosts: mpsc::Sender<hosts::Request>,
    runs: mpsc::Sender<runs::Request>,
    race: mpsc::Sender<race::Request>,
    bots: mpsc::Sender<bots::Request>,
    issues: mpsc::Sender<issues::Request>,
}
impl Services {
    fn start(tx: Sender, ui: Ui) -> Self {
        Self {
            hosts: hosts::start(tx.clone(), ui.clone()),
            runs: runs::start(tx.clone(), ui.clone()),
            bots: bots::start(tx.clone(), ui.clone()),
            race: race::start(tx.clone(), ui.clone()),
            issues: issues::start(tx, ui),
        }
    }
    fn event(&self, owner: Owner, event: jobs::Event) {
        match owner {
            Owner::Run(key) => {
                let _ = self.runs.send(runs::Request::Job(key, event));
            }
            Owner::Bot(key) => {
                let _ = self.bots.send(bots::Request::Job(key, event));
            }
            Owner::Race(key) => {
                let _ = self.race.send(race::Request::Job(key, event));
            }
        }
    }
}
