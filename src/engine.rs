//! A single writer owns session lifetimes, Ghostty and the SQLite connection.
//! Git operations run on a serial worker so a large diff cannot stall keystrokes.
use crate::{
    projects::{self, Snapshot},
    pty::{self, Pty},
    store::{Session, Store},
    telemetry::{Metrics, Telemetry, redact},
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
    Start(PathBuf, String, Option<i64>),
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
    last: Metrics,
    generation: u64,
    root: PathBuf,
}

enum Scan {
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
            };
            let roots = core.db.roots()?;
            core.library()?;
            core.detect()?;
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
    fn poll(&mut self) -> Result<()> {
        for (&id, l) in &mut self.live {
            l.stats.poll();
            let m = l.stats.snapshot();
            if l.last != m {
                self.db.metrics(id, &m)?;
                l.last = m.clone();
                let _ = self.ui.send_blocking(Update::Metrics(id, m));
            }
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
    fn launch(&mut self, root: PathBuf, agent: String, existing: Option<i64>) -> Result<()> {
        if let Some(id) = existing {
            ensure!(
                self.db
                    .sessions()?
                    .iter()
                    .any(|s| s.id == id && s.root == root && s.agent == agent),
                "会话已移除"
            );
            if self.live.contains_key(&id) {
                self.active = Some(id);
                return self.resize();
            }
        }
        let (cols, rows) = self.size;
        let vt = Vt::new(cols, rows)?;
        let stats = Telemetry::new(&agent, &root);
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
        let pty = match Pty::spawn(
            &agent,
            &root,
            paths.get(&agent).map(|p| p.as_path()),
            cols,
            rows,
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
                generation,
                root: root.clone(),
            },
        );
        self.active = Some(id);
        self.dirty = true;
        self.send(Update::Started(Session {
            id,
            root,
            agent,
            metrics,
            pid: Some(pid),
            exit: None,
        }));
        Ok(())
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
            pty::Event::Error(e) => self.error(e),
            pty::Event::Exit(code) => {
                let mut l = self.live.remove(&id).unwrap();
                if self.active == Some(id) {
                    self.refresh = Some(l.root.clone());
                    self.send(Update::Frame(id, Arc::new(l.vt.frame()?)));
                }
                l.stats.poll();
                let m = l.stats.snapshot();
                self.send(Update::Metrics(id, m.clone()));
                self.send(Update::Exited(id, code));
                self.db.metrics(id, &m)?;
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
                self.send(Update::Project(s, select));
            }
            Forget(root) => {
                ensure!(
                    !self.live.values().any(|l| l.root == root),
                    "请先关闭该项目所有运行中的会话"
                );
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
            Start(root, agent, existing) => self.launch(root, agent, existing)?,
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
                    self.db.metrics(id, &l.stats.snapshot())?;
                    l.pty.kill()?;
                }
                self.live.clear();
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
            tx.send(Command::Start(root.clone(), p.id.into(), None))?;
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
        assert_eq!(restored.len(), 10);
        assert!(restored.iter().all(|s| s.pid.is_none()));
        Ok(())
    }
}
