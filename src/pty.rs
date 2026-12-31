//! Direct PTYs for local CLIs and explicitly selected interactive transports.
use anyhow::{Context, Result, bail, ensure};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    collections::BTreeSet,
    env,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub color: u32,
}

impl Preset {
    const fn new(id: &'static str, name: &'static str, color: u32) -> Self {
        Self { id, name, color }
    }
}

pub const PRESETS: &[Preset] = &[
    Preset::new("agy", "Antigravity", 0x38bdf8),
    Preset::new("codex", "Codex", 0x34d399),
    Preset::new("claude", "Claude Code", 0xe87b4e),
    Preset::new("kimi", "Kimi Code", 0x818cf8),
    Preset::new("grok", "Grok", 0xe2e8f0),
    Preset::new("mcode", "MiniMax Code", 0xf43f5e),
    Preset::new("zcode", "ZCode", 0xa78bfa),
    Preset::new("qoder", "Qoder", 0x2dd4bf),
    Preset::new("traecli", "TRAE CLI", 0xfb923c),
    Preset::new("pi", "Pi", 0xfacc15),
    Preset::new("shell", "Shell", 0x94a3b8),
];

fn search_path() -> Vec<PathBuf> {
    // Finder launches generally inherit only the system PATH. Preserve the
    // user's order, adding common tool locations and excluding relative paths
    // that could otherwise select a program shipped inside a repository.
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect();
    #[cfg(unix)]
    {
        if let Some(home) = env::home_dir() {
            for bin in [
                ".local/bin",
                ".bun/bin",
                ".cargo/bin",
                ".volta/bin",
                ".npm-global/bin",
            ] {
                dirs.push(home.join(bin));
            }
        }
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    dirs
}

pub fn executable(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file()
}

fn resolve(id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    if !PRESETS.iter().any(|preset| preset.id == id) {
        return None;
    }
    if let Some(path) = env::var_os(format!("STARS_BIN_{}", id.to_ascii_uppercase())) {
        let path = PathBuf::from(path);
        return executable(&path).then_some(path);
    }
    if id == "shell" {
        #[cfg(unix)]
        let shell = CommandBuilder::new_default_prog().get_shell();
        #[cfg(windows)]
        let shell = env::var_os("COMSPEC").unwrap_or_else(|| r"C:\Windows\System32\cmd.exe".into());
        let path = PathBuf::from(shell);
        return executable(&path).then_some(path);
    }
    let aliases: &[&str] = match id {
        "qoder" => &["qodercli"],
        _ => &[],
    };
    for name in std::iter::once(id).chain(aliases.iter().copied()) {
        for dir in dirs {
            #[cfg(windows)]
            let candidates = ["exe", "cmd", "bat"].map(|ext| dir.join(name).with_extension(ext));
            #[cfg(unix)]
            let candidates = [dir.join(name)];
            if let Some(bin) = candidates.into_iter().find(|p| executable(p)) {
                return Some(bin);
            }
        }
    }
    None
}

pub fn available(id: &str) -> bool {
    resolve(id, &search_path()).is_some()
}

#[derive(Debug)]
pub enum Event {
    Output(Vec<u8>),
    Delivered(String),
    Exit(u32),
    Error(String),
}

struct InputPacket {
    bytes: Vec<u8>,
    confirmation: Option<String>,
}

// A queue slot is not a delivery receipt. Keep the original text attached to
// the same packet as its encoded bytes until every byte has reached the PTY.
fn write_input(
    mut writer: impl Write,
    rx: mpsc::Receiver<InputPacket>,
    stopped: &AtomicBool,
    emit: impl Fn(Event),
) {
    for packet in rx {
        if let Err(err) = writer.write_all(&packet.bytes).and_then(|_| writer.flush()) {
            if packet.confirmation.is_some() || !stopped.load(Ordering::Acquire) {
                emit(Event::Error(err.to_string()));
            }
            break;
        }
        if let Some(text) = packet.confirmation {
            emit(Event::Delivered(text));
        }
    }
}

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    input: SyncSender<InputPacket>,
    pid: u32,
    closing: bool,
    exited: Arc<AtomicBool>,
    container: Option<crate::hosts::Container>,
    #[cfg(windows)]
    killer: Box<dyn portable_pty::ChildKiller + Send + Sync>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.max(1),
        rows: rows.max(1),
        ..PtySize::default()
    }
}

// Profiles are separate CLI environments. Do not copy credentials, provider
// configuration or an agent socket from the desktop login environment.
fn isolate(cmd: &mut CommandBuilder, home: &Path) -> Result<()> {
    cmd.env_clear();
    for key in [
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "SystemRoot",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
    ] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    for k in ["HOME", "USERPROFILE", "CFFIXED_USER_HOME"] {
        cmd.env(k, home);
    }
    for (key, name) in [
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_CACHE_HOME", ".cache"),
        ("XDG_STATE_HOME", ".local/state"),
        ("XDG_DATA_HOME", ".local/share"),
        ("CODEX_HOME", ".codex"),
        ("CLAUDE_CONFIG_DIR", ".claude"),
        ("KIMI_CODE_HOME", ".kimi-code"),
        ("PI_CODING_AGENT_DIR", ".pi/agent"),
        ("APPDATA", "AppData/Roaming"),
        ("LOCALAPPDATA", "AppData/Local"),
        ("TMPDIR", "tmp"),
        ("TEMP", "tmp"),
        ("TMP", "tmp"),
    ] {
        let dir = home.join(name);
        ensure!(!dir.is_symlink(), "配置目录不能是软链接");
        std::fs::create_dir_all(&dir)?;
        ensure!(
            dir.canonicalize()?.starts_with(home),
            "配置目录超出了账号范围"
        );
        cmd.env(key, dir);
    }
    Ok(())
}

impl Pty {
    /// Remote login prompts stay in the real terminal. In particular, this
    /// path cannot inherit a local profile, worker IPC, or an initial prompt.
    pub fn spawn_host(
        config: &crate::hosts::Config,
        agent: &str,
        dimensions: (u16, u16),
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self> {
        let (cmd, container) = crate::hosts::build(config, agent)?;
        let mut session = Self::start(cmd, size(dimensions.0, dimensions.1), emit)?;
        session.container = container;
        Ok(session)
    }

    pub fn spawn(
        id: &str,
        cwd: &Path,
        configured: Option<&Path>,
        profile_home: Option<&Path>,
        hook: Option<(&Path, i64, &Path)>,
        dimensions: (u16, u16),
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self> {
        let dirs = search_path();
        let program = if let Some(path) = configured {
            ensure!(
                executable(path),
                "配置的程序不可用，请重新选择 {id} 的可执行文件"
            );
            path.to_owned()
        } else {
            resolve(id, &dirs).with_context(|| {
                format!(
                    "未找到 {id}，请安装或配置 STARS_BIN_{}",
                    id.to_ascii_uppercase()
                )
            })?
        };
        ensure!(cwd.is_dir(), "工作目录不存在");
        #[cfg(windows)]
        let mut cmd = {
            // CreateProcessW needs the OS command interpreter for npm's
            // .cmd launchers. Only an absolute, checked executable path
            // reaches it. Never interpolate terminal or repository input.
            let extension = program.extension().unwrap_or_default().to_string_lossy();
            if matches!(extension.to_ascii_lowercase().as_str(), "cmd" | "bat") {
                ensure!(
                    !program
                        .to_string_lossy()
                        .contains(['&', '|', '<', '>', '%', '^', '"', '\r', '\n']),
                    "启动器路径含有命令解释符，请配置独立可执行文件"
                );
                let mut script =
                    CommandBuilder::new(CommandBuilder::new_default_prog().get_shell());
                script.args(["/d", "/v:off", "/c"]);
                script.arg(&program);
                script
            } else {
                CommandBuilder::new(&program)
            }
        };
        #[cfg(unix)]
        let mut cmd = CommandBuilder::new(&program);
        #[cfg(unix)]
        if id == "shell"
            && matches!(
                program.file_name().and_then(|s| s.to_str()),
                Some("zsh" | "bash" | "fish")
            )
        {
            cmd.arg("-l");
        }
        if let Some(home) = profile_home {
            isolate(&mut cmd, home)?;
        }
        cmd.cwd(cwd);
        cmd.env("PWD", cwd);
        let mut dirs = dirs;
        if let Ok(exe) = env::current_exe() {
            if let Some(parent) = exe.parent() {
                dirs.insert(0, parent.to_path_buf());
            }
            cmd.env("STARS_CLI", exe);
        }
        cmd.env("PATH", env::join_paths(dirs)?);
        for key in crate::integrations::PRIVATE {
            cmd.env_remove(key);
        }
        if let Some(port) = crate::recipe::port(cwd) {
            cmd.env("PORT", port.to_string());
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "Stars");
        cmd.env_remove("STARS_EVENT_SOCKET");
        cmd.env_remove("STARS_SESSION_ID");
        cmd.env_remove("STARS_CONTROL_SOCKET");
        if let Some((path, session, socket)) = hook {
            cmd.env("STARS_SESSION_ID", session.to_string());
            cmd.env("STARS_CONTROL_SOCKET", socket);
            cmd.env("STARS_EVENT_SOCKET", path);
        }
        cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        Self::start(cmd, size(dimensions.0, dimensions.1), emit)
    }

    fn start(
        cmd: CommandBuilder,
        dimensions: PtySize,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self> {
        let pair = native_pty_system().openpty(dimensions)?;
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let mut child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let Some(pid) = child.process_id().filter(|&p| p > 1) else {
            let _ = child.kill();
            let _ = child.wait();
            bail!("无法获取 PTY 进程编号");
        };

        // Blocking stdin must never stall other sessions (e.g. on Ctrl-S or
        // a large paste). Bound the backlog and report pressure to the caller.
        let (input, rx) = mpsc::sync_channel(256);
        let (drained_tx, drained) = mpsc::channel();
        let exited = Arc::new(AtomicBool::new(false));
        let session = Self {
            master: pair.master,
            input,
            pid,
            closing: false,
            exited: exited.clone(),
            container: None,
            #[cfg(windows)]
            killer: child.clone_killer(),
        };

        let emit = Arc::new(emit);
        let write_event = emit.clone();
        let stopped = exited.clone();
        thread::spawn(move || write_input(writer, rx, &stopped, |ev| write_event(ev)));
        let read_event = emit.clone();
        thread::spawn(move || {
            let mut buf = [0; 16 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => read_event(Event::Output(buf[..n].to_vec())),
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(err) => {
                        read_event(Event::Error(err.to_string()));
                        break;
                    }
                }
            }
            let _ = drained_tx.send(());
        });
        // Reap immediately, even when a descendant still holds the slave.
        // Normal exits deliver final bytes before Exit without polling.
        thread::spawn(move || {
            let result = child.wait();
            exited.store(true, Ordering::Release);
            let _ = drained.recv_timeout(Duration::from_millis(500));
            match result {
                Ok(status) => emit(Event::Exit(status.exit_code())),
                Err(err) => {
                    emit(Event::Error(err.to_string()));
                    emit(Event::Exit(1));
                }
            }
        });
        Ok(session)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        self.enqueue(InputPacket {
            bytes: bytes.to_vec(),
            confirmation: None,
        })
    }

    // Cooked mode buffers a single line. A long paste can fill the line
    // discipline and discard Enter before a TUI has switched to raw mode.
    pub fn line_too_long(&self, n: usize) -> bool {
        #[cfg(unix)]
        {
            n >= if cfg!(target_os = "macos") {
                1024
            } else {
                4096
            } && self
                .master
                .get_termios()
                .is_some_and(|t| t.local_flags.bits() & libc::ICANON != 0)
        }
        #[cfg(not(unix))]
        {
            let _ = n;
            false
        }
    }
    pub fn deliver(&self, bytes: Vec<u8>, text: String) -> Result<()> {
        ensure!(
            !self.line_too_long(bytes.len()),
            "终端尚未切换到交互模式，长提示可能被截断。请完成 CLI 初始化后重试"
        );
        self.enqueue(InputPacket {
            bytes,
            confirmation: Some(text),
        })
    }

    fn enqueue(&self, packet: InputPacket) -> Result<()> {
        ensure!(!self.exited.load(Ordering::Acquire), "会话已退出");
        self.input.try_send(packet).map_err(|err| match err {
            mpsc::TrySendError::Full(_) => anyhow::anyhow!("终端输入队列已满"),
            mpsc::TrySendError::Disconnected(_) => anyhow::anyhow!("终端输入已关闭"),
        })
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        self.master.resize(size(cols, rows))
    }

    pub fn ports(&self) -> Result<Vec<u16>> {
        if self.exited.load(Ordering::Acquire) {
            return Ok(Vec::new());
        }
        listening_ports(self.pid())
    }

    pub fn kill(&mut self) -> Result<()> {
        if self.closing || self.exited.load(Ordering::Acquire) {
            return Ok(());
        }
        #[cfg(unix)]
        {
            let mut pids = descendants(self.pid).unwrap_or_else(|_| vec![self.pid]);
            if let Some(group) = self
                .master
                .process_group_leader()
                .filter(|&pg| pg > 1 && !pids.contains(&(pg as u32)))
            {
                pids.push(group as u32);
            }
            // portable-pty creates a fresh session. Recheck ownership after
            // the process snapshot so a recycled PID cannot target another TTY.
            for pid in pids.into_iter().rev() {
                if self.exited.load(Ordering::Acquire) {
                    break;
                }
                let target = pid as libc::pid_t;
                // SAFETY: getsid/kill take plain, positive process IDs.
                unsafe {
                    if libc::getsid(target) == self.pid as libc::pid_t
                        && libc::kill(target, libc::SIGKILL) == -1
                    {
                        let err = io::Error::last_os_error();
                        if err.raw_os_error() != Some(libc::ESRCH) {
                            return Err(err.into());
                        }
                    }
                }
            }
        }
        #[cfg(windows)]
        {
            let status = system_tool("taskkill.exe")
                .args(["/F", "/T", "/PID", &self.pid.to_string()])
                .output();
            if !status.is_ok_and(|out| out.status.success()) && !self.exited.load(Ordering::Acquire)
            {
                self.killer.kill()?;
            }
        }
        self.closing = true;
        Ok(())
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.kill();
    }
}

#[cfg(unix)]
fn descendants(root: u32) -> Result<Vec<u32>> {
    use std::collections::HashMap;
    let result = Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()?;
    ensure!(result.status.success(), "无法检查进程树");
    let mut children = HashMap::<u32, Vec<u32>>::new();
    for row in String::from_utf8_lossy(&result.stdout).lines() {
        let mut fields = row.split_whitespace().filter_map(|s| s.parse::<u32>().ok());
        if let (Some(pid), Some(parent)) = (fields.next(), fields.next()) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut pids = vec![root];
    let mut index = 0;
    while index < pids.len() {
        if let Some(mut next) = children.remove(&pids[index]) {
            pids.append(&mut next);
        }
        index += 1;
    }
    Ok(pids)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn listening_ports(pid: u32) -> Result<Vec<u16>> {
    let pids = descendants(pid)?
        .into_iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let out = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &pids, "-iTCP", "-sTCP:LISTEN", "-Fn"])
        .output()?;
    // lsof uses status 1 and no diagnostics when there are no matches.
    ensure!(
        out.status.success() || (out.status.code() == Some(1) && out.stderr.is_empty()),
        "无法读取进程监听端口"
    );
    let mut ports = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(address) = line.strip_prefix('n') {
            let port = address.rsplit_once(':').context("无法识别监听地址")?.1;
            ports.insert(port.parse::<u16>()?);
        }
    }
    Ok(ports.into_iter().collect())
}

#[cfg(target_os = "linux")]
fn listening_ports(pid: u32) -> Result<Vec<u16>> {
    use std::fs;
    let mut sockets = BTreeSet::new();
    for p in descendants(pid)? {
        let descriptors = match fs::read_dir(format!("/proc/{p}/fd")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            other => other?,
        };
        for fd in descriptors {
            let link = match fs::read_link(fd?.path()) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                other => other?,
            };
            if let Some(inode) = link
                .to_str()
                .and_then(|s| s.strip_prefix("socket:["))
                .and_then(|s| s.strip_suffix(']'))
            {
                sockets.insert(inode.to_owned());
            }
        }
    }
    let mut ports = BTreeSet::new();
    for name in ["tcp", "tcp6"] {
        let table = match fs::read_to_string(format!("/proc/net/{name}")) {
            Err(e) if name == "tcp6" && e.kind() == io::ErrorKind::NotFound => continue,
            other => other?,
        };
        for line in table.lines().skip(1) {
            let cols: Vec<_> = line.split_ascii_whitespace().collect();
            if cols.len() >= 10 && cols[3] == "0A" && sockets.contains(cols[9]) {
                let hex = cols[1].rsplit_once(':').context("无法识别监听地址")?.1;
                ports.insert(u16::from_str_radix(hex, 16)?);
            }
        }
    }
    Ok(ports.into_iter().collect())
}

#[cfg(windows)]
fn system_tool(tool: &str) -> Command {
    use std::ffi::OsString;
    use std::os::windows::process::CommandExt;
    let root = env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
    let mut cmd = Command::new(PathBuf::from(root).join("System32").join(tool));
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    cmd
}

#[cfg(windows)]
fn listening_ports(pid: u32) -> Result<Vec<u16>> {
    let script = format!(
        r#"
        $ErrorActionPreference='Stop'
        $ids=@({pid})
        $tree=Get-CimInstance Win32_Process
        for($i=0; $i -lt $ids.Count; $i++) {{
            $ids+=@($tree | Where-Object {{ $_.ParentProcessId -eq $ids[$i] -and $_.ProcessId -notin $ids }} | ForEach-Object ProcessId)
        }}
        Get-NetTCPConnection -State Listen | Where-Object OwningProcess -in $ids | ForEach-Object LocalPort
    "#
    );
    let out = system_tool(r"WindowsPowerShell\v1.0\powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()?;
    ensure!(out.status.success(), "无法读取进程监听端口");
    let ports: BTreeSet<u16> = String::from_utf8(out.stdout)?
        .split_ascii_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    Ok(ports.into_iter().collect())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{net::TcpListener, sync::mpsc::Receiver, time::Instant};

    const WAIT: Duration = Duration::from_secs(10);

    fn test_session(script: &str, cwd: &Path) -> Result<(Pty, Receiver<Event>)> {
        let (tx, rx) = mpsc::channel();
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.cwd(cwd);
        cmd.arg("-c");
        cmd.arg(script);
        cmd.arg("sh");
        cmd.arg(env::current_exe()?);
        cmd.arg(test_name(
            "port_guard_tracks_descendant_and_not_unrelated_listeners",
        ));
        let pty = Pty::start(cmd, size(80, 24), move |ev| {
            let _ = tx.send(ev);
        })?;
        Ok((pty, rx))
    }

    fn test_name(name: &str) -> String {
        format!("{}::{name}", module_path!().split_once("::").unwrap().1)
    }

    fn read_until(rx: &Receiver<Event>, needle: &[u8]) -> Result<Vec<u8>> {
        let deadline = Instant::now() + WAIT;
        let mut data = Vec::new();
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))? {
                Event::Output(bytes) => data.extend_from_slice(&bytes),
                event => bail!("unexpected event {event:?}"),
            }
            if data.windows(needle.len()).any(|w| w == needle) {
                return Ok(data);
            }
        }
    }

    #[test]
    fn only_acknowledge_complete_flushed_chat_packets() -> Result<()> {
        #[derive(Default)]
        struct Sink(Vec<u8>);
        impl Write for Sink {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                let n = buf.len().min(2);
                self.0.extend_from_slice(&buf[..n]);
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                if self.0.ends_with(b"stop") {
                    return Err(io::Error::other("flush failed"));
                }
                Ok(())
            }
        }
        let (tx, rx) = mpsc::channel();
        for (bytes, confirmation) in [
            ("key", None),
            ("encoded", Some("原始消息")),
            ("stop", Some("未送达")),
        ] {
            tx.send(InputPacket {
                bytes: bytes.as_bytes().to_vec(),
                confirmation: confirmation.map(str::to_owned),
            })
            .unwrap();
        }
        drop(tx);
        let (events, output) = mpsc::channel();
        let mut sink = Sink::default();
        write_input(&mut sink, rx, &AtomicBool::new(false), |e| {
            events.send(e).unwrap()
        });
        assert_eq!(sink.0, b"keyencodedstop");
        assert!(matches!(output.try_recv()?,Event::Delivered(t) if t=="原始消息"));
        assert!(matches!(output.try_recv()?,Event::Error(e) if e=="flush failed"));
        assert!(output.try_recv().is_err());
        Ok(())
    }

    #[test]
    fn delivery_receipt_uses_original_text_on_real_pty() -> Result<()> {
        let (pty, rx) = test_session(
            "stty -echo; echo READY; read value; echo got:$value; read end",
            &env::temp_dir(),
        )?;
        read_until(&rx, b"READY")?;
        pty.deliver(b"sent value\r".to_vec(), "sent\nvalue".into())?;
        let mut delivered = false;
        let mut output = Vec::new();
        while !delivered || !String::from_utf8_lossy(&output).contains("got:sent value") {
            match rx.recv_timeout(WAIT)? {
                Event::Output(b) => output.extend(b),
                Event::Delivered(text) => {
                    assert_eq!(text, "sent\nvalue");
                    delivered = true;
                }
                other => bail!("unexpected event {other:?}"),
            }
        }
        pty.write(b"end\r")?;
        assert!(matches!(rx.recv_timeout(WAIT)?, Event::Exit(0)));
        Ok(())
    }

    #[test]
    fn launchers_are_ordered_and_reject_unknown_programs() {
        assert_eq!(
            PRESETS.iter().map(|p| p.id).collect::<Vec<_>>(),
            [
                "agy", "codex", "claude", "kimi", "grok", "mcode", "zcode", "qoder", "traecli",
                "pi", "shell"
            ]
        );
        assert!(!available("/bin/sh"));
        assert!(!available("shell; echo bad"));
        assert!(!executable(Path::new("codex")));
    }

    #[test]
    #[ignore = "Opt in to running the installed Codex CLI with --version only"]
    fn local_codex_version_in_terminal() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = resolve("codex", &search_path()).context("Codex is not installed")?;
        let mut cmd = CommandBuilder::new(path);
        cmd.cwd(temp.path());
        cmd.env("CODEX_HOME", temp.path());
        cmd.env("TERM", "xterm-256color");
        cmd.arg("--version");
        let mut vt = crate::vt::Vt::new(100, 12)?;
        let (tx, rx) = mpsc::channel();
        let pty = Pty::start(cmd, size(100, 12), move |event| {
            let _ = tx.send(event);
        })?;
        let deadline = Instant::now() + WAIT;
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))? {
                Event::Output(bytes) => {
                    let reply = vt.feed(&bytes);
                    if !reply.is_empty() {
                        pty.write(&reply)?;
                    }
                }
                Event::Exit(0) => break,
                other => bail!("Codex version query failed: {other:?}"),
            }
        }
        let rendered = vt.frame()?.copy((0, 0), (11, 99));
        let version = rendered
            .lines()
            .find(|line| line.starts_with("codex-cli "))
            .context("Codex version was not rendered in the viewport")?;
        println!("{version}");
        Ok(())
    }

    #[test]
    fn five_live_ptys_preserve_bytes_dimensions_cwd_and_exit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut sessions = Vec::new();
        for i in 0..5 {
            let cwd = dir.path().join(format!("project {i}"));
            std::fs::create_dir(&cwd)?;
            let session = test_session(
                r#"stty -echo; echo READY; read value; printf '\377%s\n' "$value"; pwd; stty size; exit "$value""#,
                &cwd,
            )?;
            read_until(&session.1, b"READY")?;
            sessions.push(session);
        }
        assert_eq!(
            sessions
                .iter()
                .map(|s| s.0.pid())
                .collect::<BTreeSet<_>>()
                .len(),
            5
        );
        for (i, (pty, _)) in sessions.iter().enumerate() {
            pty.resize(105 + i as u16, 31)?;
            pty.write(format!("{i}\r").as_bytes())?;
        }
        for (i, (_, rx)) in sessions.into_iter().enumerate() {
            let out = read_until(&rx, format!("31 {}", 105 + i).as_bytes())?;
            assert!(out.windows(2).any(|w| w == [255, b'0' + i as u8]));
            assert!(String::from_utf8_lossy(&out).contains(&format!("project {i}")));
            assert!(matches!(rx.recv_timeout(WAIT)?, Event::Exit(code) if code == i as u32));
        }
        Ok(())
    }

    #[test]
    fn force_close_is_idempotent_and_reaps_child() -> Result<()> {
        let (mut pty, rx) = test_session("echo READY; read value", &env::temp_dir())?;
        read_until(&rx, b"READY")?;
        pty.kill()?;
        while !matches!(rx.recv_timeout(WAIT)?, Event::Exit(_)) {}
        pty.kill()?;
        // SAFETY: check only our own test child, without sending a signal.
        assert_eq!(
            unsafe { libc::waitpid(pty.pid() as _, std::ptr::null_mut(), libc::WNOHANG) },
            -1
        );
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(libc::ECHILD)
        );
        Ok(())
    }

    #[test]
    fn isolated_profiles_have_distinct_homes_and_no_inherited_keys() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for n in ["work", "personal"] {
            let home = temp.path().canonicalize()?.join(n);
            std::fs::create_dir(&home)?;
            let mut cmd = CommandBuilder::new("/bin/sh");
            cmd.env("OPENAI_API_KEY", "test-marker");
            cmd.env("SSH_AUTH_SOCK", "test-agent");
            isolate(&mut cmd, &home)?;
            assert_eq!(cmd.get_env("HOME"), Some(home.as_os_str()));
            assert_eq!(
                cmd.get_env("CODEX_HOME"),
                Some(home.join(".codex").as_os_str())
            );
            assert!(cmd.get_env("OPENAI_API_KEY").is_none());
            assert!(cmd.get_env("SSH_AUTH_SOCK").is_none());
        }
        Ok(())
    }

    #[test]
    fn all_ten_launchers_forward_the_selected_working_directory() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let agents = &PRESETS[..10];
        // Resolve and run only local fixtures. Isolate PATH from the other tests
        // and the user's real CLIs without mutating the process environment.
        if let Some(root) = env::var_os("STARS_PTY_PRESET_PROBE") {
            let root = PathBuf::from(root);
            for preset in agents {
                let id = preset.id;
                let fixture = root.join(id);
                assert_eq!(resolve(id, &search_path()).as_ref(), Some(&fixture));
                let (tx, rx) = mpsc::channel();
                let _pty = Pty::spawn(id, &root, None, None, None, (80, 24), move |ev| {
                    let _ = tx.send(ev);
                })?;
                let output = read_until(&rx, b"!")?;
                let expected =
                    format!("{};0;xterm-256color;{}!", fixture.display(), root.display());
                assert!(String::from_utf8_lossy(&output).contains(&expected));
                while !matches!(rx.recv_timeout(WAIT)?, Event::Exit(0)) {}
            }
        } else {
            let dir = tempfile::tempdir()?;
            let root = dir.path().canonicalize()?.join("test project");
            std::fs::create_dir(&root)?;
            let mut cmd = Command::new(env::current_exe()?);
            for preset in agents {
                let path = root.join(preset.id);
                std::fs::write(
                    &path,
                    "#!/bin/sh\nprintf '%s;%s;%s;%s!\\n' \"$0\" \"$#\" \"$TERM\" \"$PWD\"\n",
                )?;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
                cmd.env_remove(format!("STARS_BIN_{}", preset.id.to_ascii_uppercase()));
            }
            let output = cmd
                .env("STARS_PTY_PRESET_PROBE", &root)
                .env("PATH", &root)
                .args([
                    "--exact",
                    &test_name("all_ten_launchers_forward_the_selected_working_directory"),
                ])
                .output()?;
            assert!(output.status.success(), "{output:?}");
        }
        Ok(())
    }

    #[test]
    fn port_guard_tracks_descendant_and_not_unrelated_listeners() -> Result<()> {
        // Use a nested test process as the listener, not an external runtime.
        if env::var_os("STARS_PTY_LOOPBACK_PROBE").is_some() {
            let server = TcpListener::bind("127.0.0.1:0")?;
            println!("PORT={}!", server.local_addr()?.port());
            io::stdout().flush()?;
            io::stdin().read_line(&mut String::new())?;
            return Ok(());
        }
        let _unrelated = TcpListener::bind("127.0.0.1:0")?;
        let (mut pty, rx) = test_session(
            r#"STARS_PTY_LOOPBACK_PROBE=1 "$1" --exact "$2" --nocapture; read value"#,
            &env::temp_dir(),
        )?;
        let output = read_until(&rx, b"!")?;
        let output = String::from_utf8_lossy(&output);
        let port: u16 = output
            .split_once("PORT=")
            .context("test listener did not start")?
            .1
            .split_once('!')
            .context("test listener did not report port")?
            .0
            .parse()?;
        assert_eq!(pty.ports()?, vec![port]);
        pty.kill()?;
        while !matches!(rx.recv_timeout(WAIT)?, Event::Exit(_)) {}
        assert!(pty.ports()?.is_empty());
        // Waitpid only waits for the shell. Its child can still be releasing
        // the socket when macOS reports the exit of the session leader.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match TcpListener::bind(("127.0.0.1", port)) {
                Ok(_) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::AddrInUse && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e).context("listener still bound after closing its PTY"),
            }
        }
    }
}
