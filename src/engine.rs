//! A single writer owns session lifetimes, Ghostty and the SQLite connection.
//! Git operations run on a serial worker so a large diff cannot stall keystrokes.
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
use anyhow::{Result, ensure};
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
    Position([f64; 4]),
    HideBrowser,
    Symbols(Arc<Snapshot>, String, i64),
    Files(PathBuf, i64, Vec<PathBuf>),
    Select(Option<i64>),
    Input(i64, Input),
    Size(u16, u16),
    Check(Option<i64>),
    Close(Option<i64>),
    Stream(i64, u64, pty::Event),
    Inspected(Arc<Snapshot>, bool),
    Failed(String),
    Shutdown,
}

pub enum Update {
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
    Symbols(i64, String, Vec<String>),
    Frame(i64, Arc<Frame>),
    Metrics(i64, Metrics),
    Exited(i64, u32),
    Guard(Option<i64>, Vec<u16>, bool),
    Health(f32, f64),
    Error(String),
    Quit,
}

pub type Sender = SyncSender<Command>;
type Ui = async_channel::Sender<Update>;

struct Live {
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
    let (ui, events) = async_channel::bounded(64);
    let (tx, rx) = mpsc::sync_channel(1024);
    let sender = tx.clone();
    thread::spawn(move || {
        let result = (|| -> Result<()> {
            let db = Store::open().or_else(|e| {
                ui.send_blocking(Update::Error(redact(&format!(
                    "无法写入本地索引，使用临时会话 · {e}"
                ))))
                .ok();
                Store::memory()
            })?;
            let mut core = Core {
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
                let due = if core.dirty { draw.min(tick) } else { tick };
                match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Ok(cmd) => match core.handle(cmd) {
                        Ok(true) => break,
                        Ok(false) => (),
                        Err(e) => core.error(format!("{e:#}")),
                    },
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                }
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
            let _ = ui.send_blocking(Update::Error(redact(&format!("后台初始化失败 · {e:#}"))));
        }
    });
    (tx, events)
}

struct Core {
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
        let mut changed = false;
        for (&id, l) in &mut self.live {
            changed |= Self::sample(&self.db, &self.ui, id, l, None)?;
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
        if let Some(id) = self.active
            && let Some(l) = self.live.get_mut(&id)
        {
            let f = l.vt.frame()?;
            self.send(Update::Frame(id, Arc::new(f)));
        }
        Ok(())
    }
    fn resize(&mut self) -> Result<()> {
        if let Some(l) = self.active.and_then(|id| self.live.get_mut(&id)) {
            let (cols, rows) = self.size;
            let reply = l.vt.resize(cols, rows)?;
            l.pty.resize(cols, rows)?;
            if !reply.is_empty() {
                l.pty.write(&reply)?;
            }
            self.dirty = true;
        }
        Ok(())
    }
    fn launch(
        &mut self,
        root: PathBuf,
        agent: String,
        existing: Option<i64>,
        mut link: Link,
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
                self.resize()?;
                return Ok(id);
            }
        }
        if let Some(parent) = link.parent {
            ensure!(
                self.db
                    .sessions()?
                    .iter()
                    .any(|s| s.id == parent && s.root == root),
                "父会话不可用"
            );
        }
        if agent == "shell" {
            link = Link::default();
        }
        let home = self.db.profile_home(link.profile, &agent)?;
        let (cols, rows) = self.size;
        let vt = Vt::new(cols, rows)?;
        let stats = if home.is_none() {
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
        let inbox = if agent != "shell" {
            Inbox::open(move |msg| {
                let _ = hook.send(Command::Hook(id, generation, msg));
            })
            .ok()
        } else {
            None
        };
        let pty = match Pty::spawn(
            &agent,
            &root,
            paths.get(&agent).map(|p| p.as_path()),
            home.as_deref(),
            inbox.as_ref().map(Inbox::path).as_deref(),
            (cols, rows),
            move |e| {
                let _ = tx.send(Command::Stream(id, generation, e));
            },
        ) {
            Ok(p) => p,
            Err(e) => {
                if existing.is_none() {
                    self.db.delete(id)?;
                }
                self.detect()?;
                return Err(e);
            }
        };
        self.db.set_link(id, &link)?;
        let run = self.db.begin_run(id)?;
        let pid = pty.pid();
        let metrics = Metrics::default();
        self.db.metrics(id, &metrics)?;
        self.live.insert(
            id,
            Live {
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
        self.active = Some(id);
        self.dirty = true;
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
                if self.active == Some(id) {
                    self.dirty = true;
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
                l.outbox = None;
                self.error(e)
            }
            pty::Event::Exit(code) => {
                let mut l = self.live.remove(&id).unwrap();
                if self.active == Some(id) {
                    self.refresh = Some(l.root.clone());
                    self.send(Update::Frame(id, Arc::new(l.vt.frame()?)));
                }
                Self::sample(&self.db, &self.ui, id, &mut l, Some(code as i64))?;
                self.send(Update::Exited(id, code));
                self.send(Update::Limits(self.db.limits()?));
            }
        }
        Ok(())
    }
    fn handle(&mut self, cmd: Command) -> Result<bool> {
        use Command::*;
        match cmd {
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
                self.launch(root, agent, existing, link)?;
            }
            Branch(root, agent, link, text) => {
                ensure!(link.parent.is_some() && agent != "shell", "请选择 Agent");
                let id = self.launch(root, agent, None, link)?;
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
                    self.send(Update::Hook(id, m));
                }
            }
            Deliver(id, text, notes) => {
                let l = self
                    .live
                    .get_mut(&id)
                    .ok_or_else(|| anyhow::anyhow!("会话未运行，草稿已保留"))?;
                ensure!(l.agent != "shell", "不能将反馈发送到 Shell");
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
                l.outbox = Some(notes);
            }
            Notes(root, request) => {
                ensure!(request.root() == root, "批注不属于当前项目");
                self.send(Update::Notes(
                    root,
                    crate::notes::handle(&self.db.0, request)?,
                ));
            }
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
                self.resize()?;
            }
            Size(cols, rows) => {
                let size = (cols.clamp(10, 600), rows.clamp(2, 300));
                if self.size != size {
                    self.size = size;
                    self.resize()?;
                }
            }
            Stream(id, g, e) => self.stream(id, g, e)?,
            Input(id, input) => {
                if let Some(l) = self.live.get_mut(&id) {
                    let bytes = l.vt.input(input)?;
                    if !bytes.is_empty() {
                        l.pty.write(&bytes)?;
                    }
                    self.dirty = true;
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
        tx.send(Command::Size(84, 12))?;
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
