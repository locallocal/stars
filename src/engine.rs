//! A single writer owns session lifetimes, Ghostty and the SQLite connection.
//! Git operations run on a serial worker so a large diff cannot stall keystrokes.
mod access;
use crate::{
    bots, hosts, integrations as issues,
    jobs::{self, Owner},
    race, remote, runs,
};
use crate::{
    collaboration::Inbox,
    ledger::{Bucket, Limits, Link, Profile},
    projects::{self, Snapshot},
    pty::{self, Pty},
    store::{Session, Store},
    telemetry::{Metrics, Telemetry, redact},
    transcript::Message,
    vt::{Frame, Input, Vt},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

pub enum Command {
    Hosts(hosts::Request),
    OpenHost(i64, String),
    Remote(remote::Request),
    Mobile(remote::Mobile),
    #[cfg(unix)]
    Attach(crate::cli::attach::Request),
    Launch(jobs::Launch),
    Cli(jobs::Cli),
    Runs(runs::Request),
    Bots(bots::Request),
    Race(race::Request),
    Issues(issues::Request),
    Prepared(
        PathBuf,
        Option<String>,
        String,
        Option<mpsc::Sender<Result<String, String>>>,
    ),
    Visible(Vec<i64>),
    Inspect(PathBuf),
    Forget(PathBuf),
    Create(PathBuf, String),
    Preview(PathBuf, String, bool),
    Detect,
    Configure(&'static str, Option<PathBuf>),
    Start(PathBuf, String, Option<i64>, Link),
    Branch(PathBuf, String, Link, String),
    View(i64, bool),
    History(i64),
    Deliver(i64, String, Option<crate::notes::Request>),
    Hook(i64, u64, Message),
    Profile(i64),
    AddProfile(String),
    Budget(i64, String),
    Dashboard,
    Notes(PathBuf, crate::notes::Request),
    Browser(PathBuf, String),
    RunPreview(Option<(i64, String)>),
    RunBounds([f64; 4]),
    Position([f64; 4]),
    HideBrowser,
    Symbols(Arc<Snapshot>, String, i64),
    Files(PathBuf, i64, Vec<PathBuf>),
    Select(Option<i64>),
    Input(i64, Input),
    Size(i64, u16, u16),
    Check(Option<i64>),
    Close(Option<i64>),
    Stream(i64, u64, pty::Event),
    Inspected(Arc<Snapshot>, bool),
    Failed(String),
    Shutdown,
}

pub enum Update {
    Hosts(hosts::Event),
    Remote(remote::Status),
    Runs(runs::Event),
    Bots(bots::Event),
    Race(race::Event),
    Issues(issues::Event),
    Library(Vec<PathBuf>, Vec<Session>),
    Detected(Vec<&'static str>, HashMap<String, PathBuf>),
    Project(Arc<Snapshot>, bool),
    Preview(PathBuf, String, bool, String),
    Started(Session),
    Profiles(Vec<Profile>, i64),
    Limits(Vec<Limits>),
    Buckets(Vec<Bucket>),
    Notes(PathBuf, Vec<crate::notes::Note>),
    Messages(i64, Vec<Message>),
    Hook(i64, Message),
    Seed(i64, String),
    Sent(i64, String),
    Address(PathBuf, Option<String>),
    Picked(PathBuf, String),
    RunPreviewError(i64, String),
    Symbols(i64, String, Vec<String>),
    Frame(i64, Arc<Frame>),
    Metrics(i64, Metrics),
    Exited(i64, u32),
    Guard(Option<i64>, Vec<u16>, bool),
    Health(f32, f64),
    Error(String),
    Unavailable(String),
    Quit,
}

pub type Sender = SyncSender<Command>;
type Ui = async_channel::Sender<Update>;

struct Live {
    remote: bool,
    alias: Option<String>,
    clients: Vec<async_channel::Sender<Arc<[u8]>>>,
    summary: String,
    waiting: bool,
    done: bool,
    approval: bool,
    owner: Option<Owner>,
    size: (u16, u16),
    initial: Option<(Instant, Instant, String)>,
    vt: Vt,
    pty: Pty,
    stats: Telemetry,
    _inbox: Option<Inbox>,
    run: i64,
    accounted: Metrics,
    agent: String,
    messages: Vec<Message>,
    outbox: Option<Option<crate::notes::Request>>,
    last: Metrics,
    generation: u64,
    root: PathBuf,
}

enum Scan {
    Symbols(Arc<Snapshot>, String, i64),
    Files(PathBuf, i64, Vec<PathBuf>),
    History(i64, PathBuf),
    Read(PathBuf, bool),
    Create(PathBuf, String),
    Preview(PathBuf, String, bool),
}
fn scanner(tx: Sender, ui: Ui) -> mpsc::Sender<Scan> {
    let (jobs, queue) = mpsc::channel();
    thread::spawn(move || {
        for job in queue {
            let res: Result<()> = (|| {
                let (root, select) = match job {
                    Scan::Symbols(project, q, id) => {
                        let results = crate::context::symbols(&project, q.trim_start_matches('#'));
                        let _ = ui.send_blocking(Update::Symbols(id, q, results));
                        return Ok(());
                    }
                    Scan::Files(root, id, files) => {
                        let refs = files
                            .iter()
                            .take(24)
                            .map(|f| crate::context::reference(&root, f))
                            .collect::<Result<Vec<_>>>()?;
                        let _ = ui.send_blocking(Update::Seed(id, refs.join(" ")));
                        return Ok(());
                    }
                    Scan::History(id, path) => {
                        let msgs = crate::transcript::history(&path)?;
                        let _ = ui.send_blocking(Update::Messages(id, msgs));
                        return Ok(());
                    }
                    Scan::Read(path, select) => (path, select),
                    Scan::Create(path, slug) => {
                        (projects::create_worktree(&path, &slug)?.path, true)
                    }
                    Scan::Preview(path, file, diff) => {
                        let contents = projects::preview(&path, &file, diff)?;
                        let _ = ui.send_blocking(Update::Preview(path, file, diff, contents));
                        return Ok(());
                    }
                };
                let s = projects::inspect(&root)?;
                let _ = tx.send(Command::Inspected(Arc::new(s), select));
                Ok(())
            })();
            if let Err(e) = res {
                let _ = tx.send(Command::Failed(format!("{e:#}")));
            }
        }
    });
    jobs
}

pub fn start(initial: Option<PathBuf>) -> (Sender, async_channel::Receiver<Update>) {
    start_as(initial, remote::Mode::Desktop)
}
pub fn start_as(
    initial: Option<PathBuf>,
    mode: remote::Mode,
) -> (Sender, async_channel::Receiver<Update>) {
    let (ui, events) = async_channel::bounded(64);
    let (tx, rx) = mpsc::sync_channel(1024);
    let sender = tx.clone();
    thread::spawn(move || {
        let result = (|| -> Result<()> {
            let db = Store::open().or_else(|e| {
                if mode.headless() {
                    return Err(e);
                }
                ui.send_blocking(Update::Error(redact(&format!(
                    "无法写入本地索引，使用临时会话 · {e}"
                ))))
                .ok();
                Store::memory()
            })?;
            let server = crate::cli::listen(sender.clone())?;
            let mut core = Core {
                mobile: remote::Server::new(mode, sender.clone(), ui.clone(), &db)?,
                services: Services::start(sender.clone(), ui.clone()),
                server,
                visible: Default::default(),
                changed: Default::default(),
                db,
                ui: ui.clone(),
                tx: sender.clone(),
                jobs: scanner(sender, ui.clone()),
                live: HashMap::new(),
                active: None,
                size: (90, 32),
                dirty: false,
                generation: 0,
                refresh: None,
                refresh_inflight: false,
                host: Default::default(),
                run_host: crate::preview::Host::docked(),
                host_root: None,
                quota_refresh: Instant::now(),
            };
            let roots = core.db.roots()?;
            core.library()?;
            core.detect()?;
            core.profiles()?;
            if let Some(path) = initial.or_else(|| roots.first().cloned()) {
                core.jobs.send(Scan::Read(path, true))?;
            }
            let mut system = sysinfo::System::new();
            let mut tick = Instant::now();
            let mut draw = Instant::now();
            loop {
                // No spinning, even when many sessions are dormant.
                let mut due = if core.dirty { draw.min(tick) } else { tick };
                for live in core.live.values() {
                    if let Some((when, _, _)) = &live.initial {
                        due = due.min(*when);
                    }
                }
                match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Ok(cmd) => match core.handle(cmd) {
                        Ok(true) => break,
                        Ok(false) => (),
                        Err(e) => core.error(format!("{e:#}")),
                    },
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                }
                core.flush_initial();
                if core.dirty && Instant::now() >= draw {
                    core.dirty = false;
                    if let Err(e) = core.publish_frame() {
                        core.error(e.to_string());
                    }
                    draw = Instant::now() + Duration::from_millis(8);
                }
                if Instant::now() >= tick {
                    system.refresh_cpu_usage();
                    system.refresh_memory();
                    core.send(Update::Health(
                        system.global_cpu_usage(),
                        system.used_memory() as f64 / 1073741824.,
                    ));
                    if let Err(e) = core.poll() {
                        core.error(e.to_string());
                    }
                    tick = Instant::now() + Duration::from_millis(1500);
                }
                if ui.is_closed() {
                    break;
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            let _ = ui.send_blocking(Update::Unavailable(redact(&format!(
                "后台初始化失败 · {e:#}"
            ))));
        }
    });
    (tx, events)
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
struct Core {
    mobile: remote::Server,
    server: crate::cli::Server,
    services: Services,
    visible: BTreeSet<i64>,
    changed: BTreeSet<i64>,
    db: Store,
    ui: Ui,
    tx: Sender,
    jobs: mpsc::Sender<Scan>,
    live: HashMap<i64, Live>,
    active: Option<i64>,
    size: (u16, u16),
    dirty: bool,
    generation: u64,
    refresh: Option<PathBuf>,
    refresh_inflight: bool,
    host: crate::preview::Host,
    run_host: crate::preview::Host,
    host_root: Option<PathBuf>,
    quota_refresh: Instant,
}

impl Core {
    fn send(&self, e: Update) {
        let _ = self.ui.send_blocking(e);
    }
    fn error(&self, msg: String) {
        self.send(Update::Error(redact(&msg)));
    }
    fn detect(&self) -> Result<()> {
        let paths = self.db.launchers()?;
        self.send(Update::Detected(
            pty::PRESETS
                .iter()
                .filter(|p| {
                    paths
                        .get(p.id)
                        .map_or_else(|| pty::available(p.id), |path| pty::executable(path))
                })
                .map(|p| p.id)
                .collect(),
            paths,
        ));
        Ok(())
    }
    fn library(&self) -> Result<()> {
        let mut sessions = self.db.sessions()?;
        for s in &mut sessions {
            if let Some(l) = self.live.get(&s.id) {
                s.pid = Some(l.pty.pid());
                s.metrics = l.stats.snapshot();
            }
        }
        self.send(Update::Library(self.db.roots()?, sessions));
        Ok(())
    }
    fn profiles(&self) -> Result<()> {
        self.send(Update::Profiles(
            self.db.profiles()?,
            self.db.selected_profile(),
        ));
        self.send(Update::Limits(self.db.limits()?));
        Ok(())
    }
    fn sample(db: &Store, ui: &Ui, id: i64, l: &mut Live, exit: Option<i64>) -> Result<bool> {
        l.stats.poll();
        let messages = l.stats.messages();
        if messages != l.messages {
            l.messages = messages.clone();
            let _ = ui.send_blocking(Update::Messages(id, messages));
        }
        let m = l.stats.snapshot();
        let changed = m.tokens != l.last.tokens
            || m.five_hour != l.last.five_hour
            || m.seven_day != l.last.seven_day;
        if m != l.last || exit.is_some() {
            db.metrics(id, &m)?;
            db.record(l.run, &mut l.accounted, &m, exit)?;
            l.last = m.clone();
            let _ = ui.send_blocking(Update::Metrics(id, m));
        }
        Ok(changed)
    }
    fn poll(&mut self) -> Result<()> {
        self.mobile.tick(&self.db)?;
        let mut changed = false;
        for (&id, l) in &mut self.live {
            let bot = l.owner.filter(|owner| matches!(owner, Owner::Bot(_)));
            let prior = bot.and_then(|_| {
                l.messages
                    .iter()
                    .rev()
                    .find(|m| m.role == "approval")
                    .cloned()
            });
            changed |= Self::sample(&self.db, &self.ui, id, l, None)?;
            if let Some(owner) = bot {
                let current = l.messages.iter().rev().find(|m| m.role == "approval");
                if current != prior.as_ref() {
                    let msg = current.cloned().unwrap_or_else(|| Message {
                        role: "system".into(),
                        title: "approval_resolved".into(),
                        ..Default::default()
                    });
                    self.services.event(owner, jobs::Event::Message(msg));
                }
            }
        }
        if changed || self.quota_refresh.elapsed() > Duration::from_secs(30) {
            self.quota_refresh = Instant::now();
            self.send(Update::Limits(self.db.limits()?));
        }
        if !self.refresh_inflight
            && let Some(root) = self.refresh.take()
        {
            self.jobs.send(Scan::Read(root, false))?;
            self.refresh_inflight = true;
        }
        Ok(())
    }
    fn publish_frame(&mut self) -> Result<()> {
        for id in std::mem::take(&mut self.changed) {
            if (self.active == Some(id) || self.visible.contains(&id))
                && let Some(l) = self.live.get_mut(&id)
            {
                let f = l.vt.frame()?;
                self.send(Update::Frame(id, Arc::new(f)));
            }
        }
        Ok(())
    }
    fn mark(&mut self, id: i64) {
        self.dirty = true;
        self.changed.insert(id);
    }
    fn resize(&mut self, id: i64, cols: u16, rows: u16) -> Result<()> {
        if let Some(l) = self.live.get_mut(&id) {
            if l.size != (cols, rows) {
                let reply = l.vt.resize(cols, rows)?;
                l.pty.resize(cols, rows)?;
                l.size = (cols, rows);
                if !reply.is_empty() {
                    l.pty.write(&reply)?;
                }
            }
            self.mark(id);
        }
        Ok(())
    }
    fn flush_initial(&mut self) {
        let now = Instant::now();
        let ready: Vec<_> = self
            .live
            .iter_mut()
            .filter_map(|(&id, l)| {
                l.initial
                    .take_if(|(at, deadline, text)| {
                        if now < *at {
                            return false;
                        }
                        if now < *deadline && l.pty.line_too_long(text.len() + 1) {
                            *at = now + Duration::from_millis(200);
                            return false;
                        }
                        true
                    })
                    .map(|(_, _, t)| (id, l.owner, t))
            })
            .collect();
        for (id, owner, text) in ready {
            if let Err(e) = self.handle(Command::Deliver(id, text, None)) {
                if let Some(o) = owner {
                    self.services.event(o, jobs::Event::Failed(e.to_string()));
                }
                self.error(e.to_string());
            }
        }
    }
    fn launch(
        &mut self,
        root: PathBuf,
        agent: String,
        existing: Option<i64>,
        link: Link,
        owner: Option<Owner>,
    ) -> Result<i64> {
        let host = existing
            .map(|id| hosts::for_session(&self.db, id))
            .transpose()?
            .flatten();
        self.launch_at(root, agent, existing, link, owner, host)
    }
    fn launch_at(
        &mut self,
        root: PathBuf,
        agent: String,
        existing: Option<i64>,
        mut link: Link,
        owner: Option<Owner>,
        host: Option<hosts::Config>,
    ) -> Result<i64> {
        if let Some(id) = existing {
            link = self
                .db
                .sessions()?
                .into_iter()
                .find(|s| s.id == id && s.root == root && s.agent == agent)
                .ok_or_else(|| anyhow::anyhow!("会话已移除"))?
                .link;
            if self.live.contains_key(&id) {
                self.active = Some(id);
                self.mark(id);
                return Ok(id);
            }
        }
        if let Some(parent) = link.parent {
            ensure!(
                self.db
                    .sessions()?
                    .iter()
                    .any(|s| s.id == parent && (owner.is_some() || s.root == root)),
                "父会话不可用"
            );
        }
        if agent == "shell" || host.is_some() {
            link = Link::default();
        }
        let home = self.db.profile_home(link.profile, &agent)?;
        let (cols, rows) = self.size;
        let vt = Vt::new(cols, rows)?;
        let stats = if host.is_some() {
            Telemetry::new("shell", &root)
        } else if home.is_none() {
            Telemetry::new(&agent, &root)
        } else {
            Telemetry::for_profile(&agent, &root, home.as_deref())
        };
        self.db.visit(&root)?;
        let id = if let Some(id) = existing {
            id
        } else {
            self.db.create(&root, &agent)?
        };
        self.generation += 1;
        let generation = self.generation;
        let tx = self.tx.clone();
        let paths = self.db.launchers()?;
        let hook = self.tx.clone();
        let inbox = if agent != "shell" && host.is_none() {
            Inbox::open(move |msg| {
                let _ = hook.send(Command::Hook(id, generation, msg));
            })
            .ok()
        } else {
            None
        };
        let emit = move |e| {
            let _ = tx.send(Command::Stream(id, generation, e));
        };
        let started = if let Some(config) = &host {
            ensure!(config.root == root, "目标绑定的工作树不匹配");
            Pty::spawn_host(config, &agent, (cols, rows), emit)
        } else {
            Pty::spawn(
                &agent,
                &root,
                paths.get(&agent).map(|p| p.as_path()),
                home.as_deref(),
                inbox
                    .as_ref()
                    .map(Inbox::path)
                    .as_deref()
                    .map(|path| (path, id, self.server.path.as_path())),
                (cols, rows),
                emit,
            )
        };
        let pty = match started {
            Ok(p) => p,
            Err(e) => {
                if existing.is_none() {
                    self.db.delete(id)?;
                }
                self.detect()?;
                return Err(e);
            }
        };
        if let Some(config) = &host
            && existing.is_none()
        {
            if let Err(e) = hosts::remember(&self.db, id, config.id) {
                self.db.delete(id)?;
                return Err(e);
            }
            let _ = self.services.hosts.send(hosts::Request::Refresh);
        }
        self.db.set_link(id, &link)?;
        let run = self.db.begin_run(id)?;
        let pid = pty.pid();
        let metrics = Metrics::default();
        self.db.metrics(id, &metrics)?;
        self.live.insert(
            id,
            Live {
                remote: host.is_some(),
                alias: None,
                clients: vec![],
                summary: String::new(),
                waiting: false,
                done: false,
                approval: false,
                owner,
                size: (cols, rows),
                initial: None,
                vt,
                pty,
                stats,
                last: metrics.clone(),
                run,
                accounted: Metrics::default(),
                _inbox: inbox,
                messages: vec![],
                agent: agent.clone(),
                outbox: None,
                generation,
                root: root.clone(),
            },
        );
        if owner.is_some() || self.mobile.mode.headless() {
            self.library()?;
            return Ok(id);
        }
        self.active = Some(id);
        self.mark(id);
        self.send(Update::Started(Session {
            id,
            link,
            root,
            agent,
            metrics,
            pid: Some(pid),
            exit: None,
        }));
        self.send(Update::Limits(self.db.limits()?));
        Ok(id)
    }
    fn stream(&mut self, id: i64, generation: u64, event: pty::Event) -> Result<()> {
        let Some(l) = self
            .live
            .get_mut(&id)
            .filter(|l| l.generation == generation)
        else {
            return Ok(());
        };
        match event {
            pty::Event::Output(b) => {
                if !l.clients.is_empty() {
                    let shared: Arc<[u8]> = Arc::from(b.as_slice());
                    l.clients.retain(|c| c.try_send(shared.clone()).is_ok());
                }
                l.stats.feed(&b);
                // FinalTerm markers should reach the sidebar on the same turn,
                // independently of the slower native transcript refresh.
                let metrics = l.stats.snapshot();
                if (metrics.status.as_str(), metrics.exit_code)
                    != (l.last.status.as_str(), l.last.exit_code)
                {
                    l.last.status = metrics.status.clone();
                    l.last.exit_code = metrics.exit_code;
                    let _ = self.ui.send_blocking(Update::Metrics(id, metrics));
                }
                let reply = l.vt.feed(&b);
                if self.active == Some(id) || self.visible.contains(&id) {
                    self.changed.insert(id);
                    self.dirty = true;
                }
                if self.active == Some(id) {
                    self.refresh = Some(l.root.clone());
                }
                if !reply.is_empty() {
                    l.pty.write(&reply)?;
                }
            }
            pty::Event::Delivered(text) => {
                let request = l.outbox.take().flatten();
                self.send(Update::Sent(id, text));
                if let Some(request) = request {
                    let root = request.root().to_owned();
                    self.send(Update::Notes(
                        root,
                        crate::notes::handle(&self.db.0, request)?,
                    ));
                }
            }
            pty::Event::Error(e) => {
                if l.outbox.take().is_some()
                    && let Some(o) = l.owner
                {
                    self.services.event(o, jobs::Event::Failed(e.clone()));
                }
                self.error(e)
            }
            pty::Event::Exit(code) => {
                let mut l = self.live.remove(&id).unwrap();
                if let Some(o) = l.owner {
                    if l.initial.is_some() {
                        self.services.event(
                            o,
                            jobs::Event::Failed(format!("Agent 在接收任务前退出 · {code}")),
                        );
                    }
                    self.services.event(o, jobs::Event::Exited(code));
                }
                if self.active == Some(id) || self.visible.contains(&id) {
                    if self.active == Some(id) {
                        self.refresh = Some(l.root.clone());
                    }
                    self.send(Update::Frame(id, Arc::new(l.vt.frame()?)));
                }
                Self::sample(&self.db, &self.ui, id, &mut l, Some(code as i64))?;
                self.send(Update::Exited(id, code));
                self.send(Update::Limits(self.db.limits()?));
            }
        }
        Ok(())
    }
    fn queue_prompt(&mut self, id: i64, prompt: String) {
        if let Some(l) = self.live.get_mut(&id) {
            let text = prompt
                .chars()
                .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
                .map(|c| if c == '\t' { ' ' } else { c })
                .collect();
            let now = Instant::now();
            l.initial = Some((
                now + Duration::from_millis(850),
                now + Duration::from_secs(12),
                text,
            ));
        }
    }
    fn cli(&mut self, c: jobs::Cli) -> Result<()> {
        let action = c.args.get(1).map(String::as_str);
        if let Some(id) = c.session {
            ensure!(self.live.contains_key(&id), "来源会话不可用");
        }
        match c.args.first().map(String::as_str) {
            Some("remote" | "pair" | "devices" | "revoke" | "daemon") => {
                ensure!(c.session.is_none(), "请在独立终端管理接管服务");
                if c.args.first().is_some_and(|s| s == "daemon") && action == Some("stop") {
                    ensure!(self.mobile.mode.headless(), "当前实例为桌面端");
                    ensure!(
                        self.live.is_empty() || c.flag("--confirm") == Some("stop"),
                        "仍有运行中的会话，确认结束全部进程请加 --confirm stop"
                    );
                    self.tx
                        .try_send(Command::Close(None))
                        .map_err(|_| anyhow::anyhow!("引擎繁忙"))?;
                    let _ = c.reply.send(Ok("starsd 正在退出".into()));
                } else {
                    let result = self
                        .mobile
                        .run(remote::Request::parse(&c.args)?, &self.db)?;
                    let _ = c.reply.send(Ok(result));
                }
            }
            Some("run") => {
                self.services
                    .runs
                    .send(runs::Request::Cli(c))
                    .map_err(|_| anyhow::anyhow!("编排服务不可用"))?;
            }
            Some("bot" | "schedule") => {
                ensure!(c.session.is_none(), "请在工作台或独立终端管理自动化");
                self.services
                    .bots
                    .send(bots::Request::Cli(c))
                    .map_err(|_| anyhow::anyhow!("星使服务不可用"))?;
            }
            Some("trigger") => {
                ensure!(c.session.is_none(), "请在独立终端触发");
                let kind = action.context("需要触发器名称")?;
                ensure!(issues::KINDS.contains(&kind), "未知触发器");
                self.services
                    .bots
                    .send(bots::Request::Trigger(
                        kind.into(),
                        issues::clean(&c.args[2..].join(" ")),
                    ))
                    .map_err(|_| anyhow::anyhow!("星使服务不可用"))?;
                let _ = c.reply.send(Ok("事件已入队".into()));
            }
            Some("issues") => {
                ensure!(c.session.is_none(), "请在独立终端查询");
                self.services
                    .issues
                    .send(issues::Request::Cli(c))
                    .map_err(|_| anyhow::anyhow!("集成服务不可用"))?;
            }
            Some("preview") if action == Some("open") => {
                ensure!(!self.mobile.mode.headless(), "无头服务未启用桌面预览");
                let target = c.args.get(2).context("缺少预览地址")?;
                let shot = c.args.iter().any(|s| s == "--screenshot");
                ensure!(
                    c.session.is_none_or(|id| self.live[&id].root == c.cwd),
                    "请选择当前工作树"
                );
                let ui = self.ui.clone();
                let path = c.cwd.clone();
                self.host.open_for_cli(
                    &c.cwd,
                    target,
                    move |draft| {
                        let _ = ui.send_blocking(Update::Picked(path.clone(), draft));
                    },
                    shot.then(|| c.reply.clone()),
                )?;
                self.host_root = Some(c.cwd.clone());
                if !shot {
                    let _ = c.reply.send(Ok("预览已打开".into()));
                }
            }
            Some("worktree") if action == Some("create") => {
                let slug = c.flag("--name").context("需要 --name")?.to_owned();
                let agent = c.flag("--agent").map(str::to_owned);
                let prompt = c.flag("--prompt").unwrap_or_default().to_owned();
                ensure!(
                    agent.is_some() || prompt.is_empty(),
                    "--prompt 需要指定 --agent"
                );
                ensure!(
                    agent
                        .as_ref()
                        .is_none_or(|a| pty::PRESETS[..10].iter().any(|p| p.id == a)),
                    "未知 Agent"
                );
                if let Some(id) = c.session {
                    ensure!(self.live[&id].root == c.cwd, "只能在当前工作树创建分支");
                }
                let tx = self.tx.clone();
                thread::spawn(move || match projects::create_worktree(&c.cwd, &slug) {
                    Ok(tree) => {
                        let _ = tx.send(Command::Prepared(tree.path, agent, prompt, Some(c.reply)));
                    }
                    Err(e) => {
                        let _ = c.reply.send(Err(redact(&format!("{e:#}"))));
                    }
                });
            }
            Some("status") => {
                let mut rows = self
                    .live
                    .iter()
                    .map(|(id, l)| {
                        format!(
                            "#{id}  {}  PID {}  {}",
                            l.agent,
                            l.pty.pid(),
                            l.root.display()
                        )
                    })
                    .collect::<Vec<_>>();
                rows.sort();
                let _ = c.reply.send(Ok(format!(
                    "Stars {} · {} running\n{}",
                    env!("CARGO_PKG_VERSION"),
                    rows.len(),
                    rows.join("\n")
                )));
            }
            _ => bail!("未知命令，请执行 stars --help"),
        }
        Ok(())
    }
    fn handle(&mut self, cmd: Command) -> Result<bool> {
        use Command::*;
        match cmd {
            Hosts(r) => self
                .services
                .hosts
                .send(r)
                .map_err(|_| anyhow::anyhow!("主机服务已停止"))?,
            OpenHost(id, agent) => {
                let cfg = hosts::load(&self.db, id)?;
                self.launch_at(
                    cfg.root.clone(),
                    agent,
                    None,
                    Link::default(),
                    None,
                    Some(cfg),
                )?;
            }
            Remote(r) => {
                self.mobile.run(r, &self.db)?;
            }
            Mobile(r) => self.companion(r),
            #[cfg(unix)]
            Attach(r) => self.attach(r),
            Runs(r) => self
                .services
                .runs
                .send(r)
                .map_err(|_| anyhow::anyhow!("编排服务已停止"))?,
            Bots(r) => self
                .services
                .bots
                .send(r)
                .map_err(|_| anyhow::anyhow!("星使服务已停止"))?,
            Race(r) => self
                .services
                .race
                .send(r)
                .map_err(|_| anyhow::anyhow!("竞速服务已停止"))?,
            Issues(r) => self
                .services
                .issues
                .send(r)
                .map_err(|_| anyhow::anyhow!("集成服务已停止"))?,
            Launch(j) => {
                let kind = match j.owner {
                    Owner::Run(_) => "run",
                    Owner::Bot(_) => "bot",
                    Owner::Race(_) => "race",
                };
                let result = (|| -> Result<i64> {
                    ensure!(
                        j.agent != "shell" && pty::PRESETS.iter().any(|p| p.id == j.agent),
                        "请选择 Agent"
                    );
                    ensure!(
                        !j.prompt.trim().is_empty() && j.prompt.len() <= 131072,
                        "任务为空或过长"
                    );
                    let id = self.launch(
                        j.root,
                        j.agent,
                        None,
                        Link {
                            profile: j.profile,
                            parent: j.parent,
                            kind: kind.into(),
                            chat: false,
                        },
                        Some(j.owner),
                    )?;
                    self.queue_prompt(id, j.prompt);
                    Ok(id)
                })();
                self.services.event(
                    j.owner,
                    match result {
                        Ok(id) => jobs::Event::Started(id),
                        Err(e) => jobs::Event::Failed(redact(&format!("{e:#}"))),
                    },
                );
            }
            Cli(c) => {
                let reply = c.reply.clone();
                if let Err(e) = self.cli(c) {
                    let _ = reply.send(Err(redact(&format!("{e:#}"))));
                }
            }
            Prepared(path, agent, prompt, reply) => {
                let result = (|| -> Result<String> {
                    self.jobs.send(Scan::Read(path.clone(), true))?;
                    if let Some(agent) = agent {
                        let id = self.launch(
                            path.clone(),
                            agent,
                            None,
                            Link {
                                profile: self.db.selected_profile(),
                                ..Default::default()
                            },
                            None,
                        )?;
                        if !prompt.is_empty() {
                            if reply.is_some() {
                                self.queue_prompt(id, prompt)
                            } else {
                                self.send(Update::Seed(id, prompt))
                            }
                        }
                        Ok(format!("{} · session #{id}", path.display()))
                    } else {
                        Ok(path.display().to_string())
                    }
                })();
                if let Some(ch) = reply {
                    let _ = ch.send(result.map_err(|e| redact(&format!("{e:#}"))));
                } else {
                    result?;
                }
            }
            Inspect(path) => self.jobs.send(Scan::Read(path, true))?,
            Inspected(s, select) => {
                if select {
                    self.db.visit(&s.root)?;
                    self.library()?;
                } else {
                    self.refresh_inflight = false;
                }
                if select && self.host_root.as_ref().is_some_and(|r| r != &s.root) {
                    self.host.close();
                    self.host_root = None;
                }
                self.send(Update::Project(s.clone(), select));
                if select {
                    self.send(Update::Address(
                        s.root.clone(),
                        self.db.preview_for(&s.root),
                    ));
                }
                let notes = crate::notes::refresh(&self.db.0, &s)?;
                self.send(Update::Notes(s.root.clone(), notes));
            }
            Forget(root) => {
                ensure!(
                    !self.live.values().any(|l| l.root == root),
                    "请先关闭该项目所有运行中的会话"
                );
                if self.host_root.as_ref() == Some(&root) {
                    self.host.close();
                    self.host_root = None;
                }
                self.db.remove_project(&root)?;
                self.library()?;
            }
            Failed(e) => {
                self.refresh_inflight = false;
                self.error(e);
            }
            Preview(path, file, diff) => self.jobs.send(Scan::Preview(path, file, diff))?,
            Create(path, slug) => self.jobs.send(Scan::Create(path, slug))?,
            Detect => self.detect()?,
            Configure(id, path) => {
                ensure!(
                    pty::PRESETS[..10].iter().any(|p| p.id == id),
                    "未知的 Agent"
                );
                if let Some(p) = &path {
                    ensure!(pty::executable(p), "所选文件无法执行，请检查路径与执行权限");
                }
                self.db.set_launcher(id, path.as_deref())?;
                self.detect()?;
            }
            Start(root, agent, existing, link) => {
                self.launch(root, agent, existing, link, None)?;
            }
            Branch(root, agent, link, text) => {
                ensure!(link.parent.is_some() && agent != "shell", "请选择 Agent");
                let id = self.launch(root, agent, None, link, None)?;
                self.send(Update::Seed(id, text));
            }
            Profile(id) => {
                self.db.select_profile(id)?;
                self.profiles()?;
            }
            AddProfile(name) => {
                let id = self.db.add_profile(&name)?;
                self.db.select_profile(id)?;
                self.profiles()?;
            }
            Budget(id, values) => {
                self.db.budget(id, &values)?;
                self.profiles()?;
            }
            Dashboard => {
                let mut data = self.db.buckets()?;
                let active: BTreeSet<_> = self.live.values().map(|l| l.run).collect();
                let now = chrono::Local::now().timestamp();
                for row in &mut data {
                    if active.contains(&row.run) {
                        row.stop = now;
                    }
                }
                self.send(Update::Buckets(data));
                self.send(Update::Limits(self.db.limits()?));
            }
            View(id, chat) => self.db.set_view(id, chat)?,
            History(id) => {
                if let Some(path) = self
                    .db
                    .sessions()?
                    .into_iter()
                    .find(|s| s.id == id && !self.live.contains_key(&id))
                    .and_then(|s| s.metrics.transcript)
                {
                    self.jobs.send(Scan::History(id, path))?;
                }
            }
            Hook(id, g, m) => {
                if self.live.get(&id).is_some_and(|l| l.generation == g) {
                    if let Some(o) = self.live[&id].owner {
                        self.services.event(o, jobs::Event::Message(m.clone()));
                    }
                    if let Some(l) = self.live.get_mut(&id) {
                        if m.role == "system"
                            && matches!(
                                m.title.as_str(),
                                "question" | "waiting_user" | "worker_done" | "heartbeat"
                            )
                        {
                            if m.title != "heartbeat" || !l.waiting {
                                l.waiting = matches!(m.title.as_str(), "question" | "waiting_user");
                                l.done = m.title == "worker_done";
                                l.approval = m.title == "waiting_user";
                                l.summary = crate::remote::summary(&m.text);
                            }
                        } else if m.role == "approval" {
                            l.approval = false;
                        }
                    }
                    self.send(Update::Hook(id, m));
                }
            }
            Deliver(id, text, notes) => {
                let l = self
                    .live
                    .get_mut(&id)
                    .ok_or_else(|| anyhow::anyhow!("会话未运行，草稿已保留"))?;
                ensure!(l.agent != "shell", "不能将反馈发送到 Shell");
                ensure!(!l.remote, "请在目标终端核对当前连接并直接输入");
                ensure!(l.initial.is_none(), "任务正在准备中，请等待首次投递");
                ensure!(
                    !text.trim().is_empty()
                        && text.len() <= 128 * 1024
                        && !text.chars().any(|c| c.is_control() && c != '\n'),
                    "草稿含控制字符或超过 128 KiB"
                );
                let bytes = l.vt.prompt(&text)?;
                ensure!(l.outbox.is_none(), "上一条还在发送");
                ensure!(
                    notes.as_ref().is_none_or(|r| r.root() == l.root),
                    "批注工作区不一致"
                );
                l.pty.deliver(bytes, text)?;
                l.waiting = false;
                l.done = false;
                l.approval = false;
                l.summary.clear();
                l.outbox = Some(notes);
            }
            Notes(root, request) => {
                ensure!(request.root() == root, "批注不属于当前项目");
                self.send(Update::Notes(
                    root,
                    crate::notes::handle(&self.db.0, request)?,
                ));
            }
            RunPreview(None) => self.run_host.close(),
            RunPreview(Some((id, target))) => {
                self.run_host.close();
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
            }
            RunBounds([x, y, w, h]) => self.run_host.position(x, y, w, h),
            Browser(root, target) => {
                ensure!(self.db.roots()?.contains(&root), "请先打开项目");
                let ui = self.ui.clone();
                let path = root.clone();
                self.host.open(&root, &target, move |s| {
                    let _ = ui.send_blocking(Update::Picked(path.clone(), s));
                })?;
                self.host_root = Some(root.clone());
                if !crate::telemetry::sensitive(&target) && !target.contains(['?', '#']) {
                    self.db.0.execute(
                        "INSERT OR REPLACE INTO preview_target VALUES(?1,?2)",
                        rusqlite::params![root.to_string_lossy(), target],
                    )?;
                }
                self.send(Update::Address(root, Some(target)));
            }
            HideBrowser => {
                self.host.close();
                self.host_root = None;
            }
            Position([x, y, w, h]) => self.host.position(x, y, w, h),
            Symbols(project, q, id) => self.jobs.send(Scan::Symbols(project, q, id))?,
            Files(root, id, files) => self.jobs.send(Scan::Files(root, id, files))?,
            Select(id) => {
                self.active = id;
                if let Some(id) = id {
                    self.mark(id);
                }
            }
            Visible(ids) => {
                let next: BTreeSet<_> = ids.into_iter().collect();
                self.changed.extend(next.difference(&self.visible).copied());
                self.visible = next;
                self.dirty |= !self.changed.is_empty();
            }
            Size(id, cols, rows) => {
                let size = (cols.clamp(10, 600), rows.clamp(2, 300));
                if self.active == Some(id) {
                    self.size = size;
                }
                self.resize(id, size.0, size.1)?;
            }
            Stream(id, g, e) => self.stream(id, g, e)?,
            Input(id, input) => {
                if let Some(l) = self.live.get_mut(&id) {
                    if !matches!(
                        input,
                        crate::vt::Input::Scroll(_) | crate::vt::Input::Mouse(..)
                    ) && l.initial.take().is_some()
                    {
                        if let Some(owner) = l.owner {
                            self.services.event(
                                owner,
                                jobs::Event::Failed("手动接管，已停止自动输入任务".into()),
                            );
                        }
                        let _ = self.ui.send_blocking(Update::Error(
                            "会话已手动接管，已取消待发送的首条任务".into(),
                        ));
                    }
                    let bytes = l.vt.input(input)?;
                    if !bytes.is_empty() {
                        l.pty.write(&bytes)?;
                    }
                    self.mark(id);
                }
            }
            Check(target) => {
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
            Close(Some(id)) => {
                if let Some(l) = self.live.get_mut(&id) {
                    Self::sample(&self.db, &self.ui, id, l, Some(-1))?;
                    l.pty.kill()?;
                    if let Some(o) = l.owner {
                        self.services.event(o, jobs::Event::Exited(130));
                    }
                }
                self.live.remove(&id);
                self.db.delete(id)?;
                if self.active == Some(id) {
                    self.active = None;
                }
                self.library()?;
            }
            Close(None) => {
                for (&id, l) in &mut self.live {
                    Self::sample(&self.db, &self.ui, id, l, Some(-1))?;
                    l.pty.kill()?;
                }
                self.live.clear();
                self.host = Default::default();
                self.send(Update::Quit);
                return Ok(true);
            }
            Shutdown => return Ok(true),
        }
        Ok(false)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::vt::Input;
    use std::{env, fs, os::unix::fs::PermissionsExt, process::Command as Child};
    // Run in a fresh process to isolate data, PATH and CLI profiles even under
    // cargo's parallel test runner. The probe never invokes a real model CLI.
    #[test]
    fn workspace_roundtrip() -> Result<()> {
        let Some(test_root) = env::var_os("STARS_ENGINE_TEST_ROOT") else {
            let d = tempfile::tempdir()?;
            let root = d.path().canonicalize()?;
            let script = root.join("echo-agent");
            fs::write(
                &script,
                r#"#!/bin/sh
printf '\033]133;C\007READY\r\n'
read -r line
printf '\033]133;D;0\007\033[32mreceived [%s]\033[0m\r\n' "$line"
read -r finish
"#,
            )?;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
            let mut child = Child::new(env::current_exe()?);
            for preset in &pty::PRESETS[..10] {
                child
                    .env(format!("STARS_BIN_{}", preset.id.to_uppercase()), &script)
                    .env(
                        format!("STARS_{}_LOG_DIR", preset.id.to_uppercase()),
                        root.join("unused"),
                    );
            }
            let output = child
                .env("STARS_BIN_AGY", root.join("missing"))
                .env("STARS_ENGINE_TEST_ROOT", &root)
                .env("STARS_DATA_DIR", root.join("state"))
                .args([
                    "--exact",
                    "engine::tests::workspace_roundtrip",
                    "--nocapture",
                ])
                .output()?;
            assert!(output.status.success(), "{output:?}");
            return Ok(());
        };
        let script = PathBuf::from(&test_root).join("echo-agent");
        let root = PathBuf::from(test_root).join("workspace");
        fs::create_dir(&root)?;
        fs::write(root.join("hello.rs"), "fn main() {}")?;
        let (tx, events) = start(Some(root.clone()));
        let until = |matches: &dyn Fn(&Update) -> bool| -> Result<Update> {
            let end = Instant::now() + Duration::from_secs(8);
            while Instant::now() < end {
                if let Ok(e) = events.try_recv() {
                    if let Update::Error(message) = e {
                        anyhow::bail!(message);
                    }
                    if matches(&e) {
                        return Ok(e);
                    }
                } else {
                    thread::sleep(Duration::from_millis(3));
                }
            }
            anyhow::bail!("timed out waiting for Stars engine");
        };
        until(&|e| matches!(e,Update::Project(p,true) if p.files==["hello.rs"]))?;
        tx.send(Command::Preview(root.clone(), "hello.rs".into(), false))?;
        until(&|e| matches!(e,Update::Preview(_,_,_,s) if s=="fn main() {}"))?;
        tx.send(Command::Configure("agy", Some(script.clone())))?;
        until(
            &|e| matches!(e, Update::Detected(found, paths) if found.contains(&"agy") && paths.get("agy")==Some(&script)),
        )?;
        let mut ids = vec![];
        for p in &pty::PRESETS[..10] {
            tx.send(Command::Start(
                root.clone(),
                p.id.into(),
                None,
                Link::default(),
            ))?;
            if let Update::Started(s) = until(&|e| matches!(e, Update::Started(_)))? {
                ids.push(s.id);
            }
        }
        // Neither of the tiled sessions owns keyboard focus. Resizing one
        // must not change its neighbour's terminal or restart either process.
        tx.send(Command::Select(None))?;
        tx.send(Command::Visible(vec![ids[0], ids[1]]))?;
        tx.send(Command::Size(ids[0], 84, 12))?;
        tx.send(Command::Size(ids[1], 96, 14))?;
        let mut dimensions = std::collections::BTreeSet::new();
        while dimensions.len() < 2 {
            if let Update::Frame(id, f) = until(
                &|e| matches!(e,Update::Frame(id,f) if (*id==ids[0] && f.rows.len()==12)|| (*id==ids[1] && f.rows.len()==14)),
            )? {
                dimensions.insert((id, f.rows.len()));
            }
        }
        tx.send(Command::Visible(vec![]))?;
        for &id in &ids {
            tx.send(Command::Select(Some(id)))?;
            until(
                &|e| matches!(e,Update::Frame(n,f) if *n==id && f.copy((0,0),(11,83)).contains("READY")),
            )?;
            tx.send(Command::Input(id, Input::Text(format!("世界-{id}\r"))))?;
            until(
                &|e| matches!(e,Update::Frame(n,f) if *n==id && f.copy((0,0),(11,83)).contains(&format!("received [世界-{id}]"))),
            )?;
        }
        // Changing view must never replace the PTY or the isolated child profile.
        tx.send(Command::AddProfile("work".into()))?;
        let Update::Profiles(_, profile) = until(&|e| matches!(e,Update::Profiles(_,n) if *n>0))?
        else {
            unreachable!()
        };
        let link = Link {
            profile,
            parent: Some(ids[0]),
            chat: true,
            kind: "review".into(),
        };
        tx.send(Command::Branch(
            root.clone(),
            "claude".into(),
            link.clone(),
            "审查草稿".into(),
        ))?;
        let Update::Started(child) = until(&|e| matches!(e,Update::Started(s) if s.link==link))?
        else {
            unreachable!()
        };
        let id = child.id;
        until(&|e| matches!(e,Update::Seed(n,t) if *n==id&&t=="审查草稿"))?;
        tx.send(Command::View(id, false))?;
        tx.send(Command::Select(Some(id)))?;
        until(
            &|e| matches!(e,Update::Frame(n,f) if *n==id&&f.copy((0,0),(11,83)).contains("READY")),
        )?;
        tx.send(Command::View(id, true))?;
        tx.send(Command::Deliver(id, "测试\n审查".into(), None))?;
        let mut ack = false;
        let mut echo = false;
        while !ack || !echo {
            match until(&|e| matches!(e,Update::Sent(n,_) |Update::Frame(n,_) if *n==id))? {
                Update::Sent(_, t) => {
                    assert_eq!(t, "测试\n审查");
                    ack = true;
                }
                Update::Frame(_, f) => {
                    echo |= f.copy((0, 0), (11, 83)).contains("received [测试 审查]")
                }
                _ => unreachable!(),
            }
        }
        tx.send(Command::Dashboard)?;
        until(
            &|e| matches!(e,Update::Buckets(rows) if rows.iter().any(|r|r.profile==profile&&r.agent=="claude")),
        )?;
        tx.send(Command::Configure("agy", None))?;
        until(
            &|e| matches!(e, Update::Detected(found, paths) if !found.contains(&"agy") && !paths.contains_key("agy")),
        )?;
        tx.send(Command::Check(None))?;
        until(&|e| matches!(e,Update::Guard(None,ports,false) if ports.is_empty()))?;
        tx.send(Command::Close(None))?;
        until(&|e| matches!(e, Update::Quit))?;
        let db = Store::open()?;
        assert_eq!(db.roots()?, vec![root]);
        let restored = db.sessions()?;
        assert_eq!(restored.len(), 11);
        assert_eq!(restored.last().unwrap().link, link);
        assert!(restored.iter().all(|s| s.pid.is_none()));
        Ok(())
    }
}
