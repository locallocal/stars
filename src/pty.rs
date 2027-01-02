//! Direct PTYs for interactive CLIs, and a stdio client for DeepSeek Harness.
mod acp;
mod managed;
mod process;
#[cfg(all(test, unix))]
mod tests;
use crate::{agents::SearchPath, terminal_settings::CellSize};
use anyhow::{Context, Result, bail, ensure};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
#[cfg(unix)]
use process::descendants;
use process::listening_ports;
#[cfg(windows)]
use process::system_tool;
use std::{
    env,
    io::{self, Read, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::Duration,
};

#[derive(Debug)]
pub enum Event {
    Output(Vec<u8>),
    Record(serde_json::Value),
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

enum Transport {
    Terminal(Box<dyn MasterPty + Send>, SyncSender<InputPacket>),
    Harness(SyncSender<acp::Packet>),
    Managed,
}

pub struct Pty {
    transport: Transport,
    pid: u32,
    closing: bool,
    exited: Arc<AtomicBool>,
    container: Option<crate::hosts::Container>,
    #[cfg(windows)]
    killer: Box<dyn portable_pty::ChildKiller + Send + Sync>,
}

pub(crate) struct Launcher<'a> {
    pub id: &'a str,
    pub configured: Option<&'a Path>,
    pub args: &'a [String],
    pub bot: Option<&'a crate::bots::tools::Runtime>,
}

pub(crate) fn size((cols, rows): (u16, u16), cell: CellSize) -> PtySize {
    let (cols, rows) = (cols.max(1), rows.max(1));
    PtySize {
        cols,
        rows,
        pixel_width: cols.saturating_mul(cell.width),
        pixel_height: rows.saturating_mul(cell.height),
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
        ("DSH_HOME", ".dsh"),
        ("APPDATA", "AppData/Roaming"),
        ("LOCALAPPDATA", "AppData/Local"),
        ("TMPDIR", "tmp"),
        ("TEMP", "tmp"),
        ("TMP", "tmp"),
    ] {
        let mut dir = home.to_owned();
        for part in name.split('/') {
            dir.push(part);
            ensure!(!dir.is_symlink(), "配置目录不能是软链接");
            if !dir.try_exists()? {
                std::fs::create_dir(&dir)?;
            }
            ensure!(
                dir.is_dir() && dir.canonicalize()? == dir,
                "配置目录超出了账号范围"
            );
        }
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
        dimensions: PtySize,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self> {
        let (cmd, container) = crate::hosts::build(config, agent)?;
        use crate::hosts::Kind;
        let mut session = match (agent, config.kind) {
            ("dsh", Kind::Ssh) => acp::start(cmd, &config.directory, vec![], emit)?,
            ("dsh", Kind::Docker) => acp::start(cmd, "/workspace", vec![], emit)?,
            _ => Self::start(cmd, dimensions, emit)?,
        };
        session.container = container;
        Ok(session)
    }

    pub fn spawn(
        Launcher {
            id,
            configured,
            args,
            bot,
        }: Launcher<'_>,
        cwd: &Path,
        profile_home: Option<&Path>,
        hook: Option<(&Path, i64, &Path)>,
        dimensions: PtySize,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self> {
        let search = SearchPath::new();
        let program = search.resolve(id, configured).with_context(|| {
            if configured.is_some() {
                format!("配置的程序不可用，请重新选择 {id} 的可执行文件")
            } else {
                format!("未找到 {id}，请安装或配置 {}", crate::agents::bin_var(id))
            }
        })?;
        ensure!(cwd.is_dir(), "工作目录不存在");
        #[cfg(windows)]
        let batch = program
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));
        #[cfg(unix)]
        let batch = false;
        #[cfg(windows)]
        let mut cmd = {
            // CreateProcessW needs the OS command interpreter for npm's
            // .cmd launchers. Only an absolute, checked executable path
            // reaches it. Never interpolate terminal or repository input.
            if batch {
                ensure!(
                    args.is_empty(),
                    "批处理启动器不支持自定义参数，请选择独立可执行文件"
                );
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
        // No shell expansion. Windows batch wrappers above reject custom
        // arguments because cmd.exe would re-interpret them.
        if id == "dsh" {
            cmd.args(["--profile", "acp"]);
        }
        cmd.args(args);
        cmd.env_remove("STARS_BOT_ACCESS");
        cmd.env_remove("STARS_BOT_HOME");
        cmd.env_remove("STARS_PROJECT_BOT");
        if let Some(scope) = bot {
            isolate(&mut cmd, &scope.home)?;
            if !batch && let Some(file) = &scope.mcp {
                match id {
                    "claude" => {
                        cmd.arg("--mcp-config");
                        cmd.arg(file);
                    }
                    "kimi" => {
                        cmd.arg("--mcp-config-file");
                        cmd.arg(file);
                    }
                    _ => (),
                }
            }
            cmd.env("STARS_BOT_ACCESS", &scope.access);
            cmd.env("STARS_BOT_HOME", &scope.home);
            if scope.coordinator {
                cmd.env("STARS_PROJECT_BOT", "1");
            }
        } else if let Some(home) = profile_home {
            isolate(&mut cmd, home)?;
        }
        cmd.cwd(cwd);
        cmd.env("PWD", cwd);
        let mut dirs = search.into_dirs();
        if let Ok(exe) = env::current_exe() {
            if let Some(parent) = exe.parent() {
                dirs.insert(0, parent.to_path_buf());
            }
            cmd.env("STARS_CLI", exe);
        }
        cmd.env("PATH", env::join_paths(dirs)?);
        for key in crate::redaction::PRIVATE {
            cmd.env_remove(key);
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
        if id == "dsh" {
            return acp::start(
                cmd,
                cwd.to_str()
                    .context("ACP requires a UTF-8 workspace path")?,
                match bot {
                    Some(scope) => scope.acp_servers()?,
                    None => vec![],
                },
                emit,
            );
        }
        Self::start(cmd, dimensions, emit)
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
            transport: Transport::Terminal(pair.master, input),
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

    pub(crate) fn has_exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    fn master(&self) -> Option<&dyn MasterPty> {
        match &self.transport {
            Transport::Terminal(master, _) => Some(master.as_ref()),
            Transport::Harness(_) | Transport::Managed => None,
        }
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
                .master()
                .and_then(|master| master.get_termios())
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
        ensure!(!self.has_exited(), "会话已退出");
        fn send<T>(tx: &SyncSender<T>, packet: T) -> Result<()> {
            tx.try_send(packet).map_err(|err| match err {
                mpsc::TrySendError::Full(_) => anyhow::anyhow!("终端输入队列已满"),
                mpsc::TrySendError::Disconnected(_) => anyhow::anyhow!("终端输入已关闭"),
            })
        }
        match &self.transport {
            Transport::Terminal(_, tx) => send(tx, packet),
            Transport::Harness(tx) => send(tx, acp::Packet::Input(packet)),
            Transport::Managed => bail!("自动运行的远程任务不接受手动输入"),
        }
    }

    pub fn resize(&self, dimensions: PtySize) -> Result<()> {
        if let Some(master) = self.master() {
            master.resize(dimensions)?;
        }
        Ok(())
    }

    pub fn ports(&self) -> Result<Vec<u16>> {
        if self.has_exited() {
            return Ok(Vec::new());
        }
        listening_ports(self.pid())
    }

    pub fn kill(&mut self) -> Result<()> {
        if self.closing || self.has_exited() {
            return Ok(());
        }
        #[cfg(unix)]
        {
            let mut pids = descendants(self.pid).unwrap_or_else(|_| vec![self.pid]);
            if let Some(group) = self
                .master()
                .and_then(|master| master.process_group_leader())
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
