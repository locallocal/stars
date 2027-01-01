//! The desktop and shell share an executable. Local requests are bounded,
//! have one response and never open a network listener by default.
use crate::{
    engine::{Command, Sender},
    jobs::Cli,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::mpsc, time::Duration};

#[cfg(unix)]
pub mod attach;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(windows)]
use windows::request;
#[cfg(windows)]
pub use windows::{Server, listen};
const HELP: &str = r#"Stars · 原生工作台与本地自动化
  stars [项目路径]
  stars worktree create --name <slug> [--agent codex --prompt "..."]
  stars recipe show | trust <SHA-256> | revoke
  stars run dispatch --prompt "..." [--agent codex] [--json JSON]
  stars run status [--run ID] | pause | resume | retry | cancel
  stars run plan --run ID --json JSON
  stars run gate --run ID --task KEY --decision approve|reject|revise [--message "..."]
  stars worker done|heartbeat|question|approval [text]
  stars bot list | create | run | crew
  stars bot skill list | install NAME < SKILL.md   (仅当前助手会话)
  stars bot mcp list | add NAME (--url URL | -- COMMAND ...) | remove NAME
  stars bot mcp tools NAME | call NAME TOOL < arguments.json   (仅当前助手会话)
  stars schedule add --bot ID --cron "0 9 * * 1-5" --prompt "..."
  stars trigger webhook|github.pr|github.ci|linear.assigned|jira.assigned "..."
  stars preview open <localhost-url 或项目文件> [--screenshot]
  stars issues github|linear|jira|ci|"PR Review"
  stars daemon [--listen 127.0.0.1:7827] [--root PATH] | daemon status | daemon stop
  stars remote start [127.0.0.1:7827] | stop | status
  stars pair | devices | revoke ID
  stars attach ID | attach --new AGENT --cwd PATH [--name KEY]   (Ctrl+] 离开)
  stars status
命令连接当前用户下运行中的 Stars。stars worker 使用会话专属 IPC。"#;

pub fn entry() -> Option<Result<String>> {
    let mut args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().to_string())
        .collect();
    if std::env::args_os().next().is_some_and(|s| {
        std::path::Path::new(&s)
            .file_stem()
            .is_some_and(|v| v == "starsd")
    }) && args
        .first()
        .is_none_or(|s| s == "--listen" || s == "--root")
    {
        args.insert(0, "daemon".into());
    }
    match args.first()?.as_str() {
        "daemon"
            if !args
                .get(1)
                .is_some_and(|s| matches!(s.as_str(), "stop" | "status")) =>
        {
            Some(crate::remote::daemon(&args[1..]))
        }
        "daemon" | "remote" | "pair" | "devices" | "revoke" => Some(request(args)),
        #[cfg(unix)]
        "attach" => Some(attach::client(args)),
        #[cfg(windows)]
        "attach" => Some(Err(anyhow::anyhow!(
            "请在 Unix starsd 主机上使用 attach，或从运行环境页面连接"
        ))),
        "--help" | "-h" | "help" => Some(Ok(HELP.to_string())),
        "--version" | "-V" => Some(Ok(format!("stars {}", env!("CARGO_PKG_VERSION")))),
        "worker" => Some(worker(&args)),
        "bot" if matches!(args.get(1).map(String::as_str), Some("skill" | "mcp")) => {
            Some(crate::bots::tools::request(args, request))
        }
        "recipe" => Some((|| {
            ensure!(
                std::env::var_os("STARS_SESSION_ID").is_none()
                    || args.get(1).is_none_or(|s| s == "show"),
                "请从独立终端授权项目初始化配置"
            );
            crate::recipe::configure(&std::env::current_dir()?, &args[1..])
        })()),
        "run" | "bot" | "schedule" | "trigger" | "issues" | "worktree" | "preview" | "status" => {
            Some(request(args))
        }
        _ => None,
    }
}

fn worker(args: &[String]) -> Result<String> {
    let kind = match args.get(1).map(String::as_str) {
        Some("done" | "worker_done") => "worker_done",
        Some("question") => "question",
        Some("approval") => "waiting_user",
        Some("heartbeat") => "heartbeat",
        _ => bail!("stars worker done | heartbeat | question | approval [text]"),
    };
    let text = args[2..].join(" ");
    ensure!(
        !matches!(kind, "question" | "waiting_user") || !text.trim().is_empty(),
        "请输入问题"
    );
    let raw = serde_json::to_vec(&serde_json::json!({"type":kind,"text":text}))?;
    ensure!(raw.len() <= 32768, "事件太长");
    #[cfg(windows)]
    windows::send_worker(&raw)?;
    #[cfg(unix)]
    {
        let sock = std::os::unix::net::UnixDatagram::unbound()?;
        sock.set_write_timeout(Some(Duration::from_secs(2)))?;
        sock.send_to(
            &raw,
            std::env::var_os("STARS_EVENT_SOCKET").context("请在 Stars 会话内执行")?,
        )?;
    }
    Ok(format!("已发送 {kind}"))
}
#[derive(Serialize, Deserialize)]
struct Wire {
    args: Vec<String>,
    cwd: PathBuf,
    session: Option<i64>,
}

#[cfg(unix)]
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
};
#[cfg(unix)]
fn read_line(stream: &UnixStream, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    BufReader::new(stream.take(limit)).read_until(b'\n', &mut data)?;
    ensure!(data.pop() == Some(b'\n'), "消息过长或连接中断");
    Ok(data)
}
#[cfg(unix)]
fn open(args: Vec<String>) -> Result<UnixStream> {
    let path = if let Some(path) = std::env::var_os("STARS_CONTROL_SOCKET") {
        PathBuf::from(path)
    } else {
        PathBuf::from(
            fs::read_to_string(crate::store::Store::directory()?.join("control.path"))
                .context("请先启动 Stars 桌面端")?,
        )
    };
    let mut s = UnixStream::connect(path).context("无法连接，请先启动 Stars 桌面端")?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    s.set_read_timeout(Some(Duration::from_secs(155)))?;
    let session = std::env::var("STARS_SESSION_ID")
        .ok()
        .map(|s| s.parse())
        .transpose()?;
    let body = serde_json::to_vec(&Wire {
        args,
        cwd: std::env::current_dir()?,
        session,
    })?;
    ensure!(body.len() < 262144, "请求超过 256 KiB");
    s.write_all(&body)?;
    s.write_all(b"\n")?;
    Ok(s)
}
#[cfg(unix)]
fn request(args: Vec<String>) -> Result<String> {
    let s = open(args)?;
    let result: Result<String, String> = serde_json::from_slice(&read_line(&s, 4 << 20)?)?;
    result.map_err(anyhow::Error::msg)
}
#[cfg(unix)]
fn process(s: &UnixStream, tx: Sender) -> Result<Option<String>> {
    let Wire { args, cwd, session } = serde_json::from_slice(&read_line(s, 262144)?)?;
    if args.first().is_some_and(|s| s == "attach") {
        ensure!(session.is_none(), "不能从 Agent 内部接管其他会话");
        attach::serve(s.try_clone()?, tx, &args[1..])?;
        return Ok(None);
    }
    dispatch(Wire { args, cwd, session }, tx).map(Some)
}
fn dispatch(Wire { args, cwd, session }: Wire, tx: Sender) -> Result<String> {
    let (reply, rx) = mpsc::channel();
    ensure!(cwd.is_absolute() && cwd.is_dir(), "项目路径不可用");
    tx.try_send(Command::Cli(Cli {
        args,
        cwd: cwd.canonicalize()?,
        session,
        reply,
    }))
    .map_err(|_| anyhow::anyhow!("桌面端繁忙"))?;
    rx.recv_timeout(Duration::from_secs(150))
        .context("命令未完成，请在工作台检查状态")?
        .map_err(anyhow::Error::msg)
}
#[cfg(unix)]
pub struct Server {
    _temp: tempfile::TempDir,
    _lock: fs::File,
    pub path: PathBuf,
    stopped: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
#[cfg(unix)]
impl Drop for Server {
    fn drop(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Release);
        let _ = UnixStream::connect(&self.path);
    }
}
// Startup migration and the running scheduler must exclude each other.
pub(crate) fn lock_data(root: &std::path::Path) -> Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW).mode(0o600);
    }
    let lock = options
        .open(root.join("control.lock"))
        .context("该数据目录已有 Stars 实例在运行，或目录不可写")?;
    #[cfg(unix)]
    lock.try_lock().context("该数据目录已有 Stars 实例在运行")?;
    Ok(lock)
}

#[cfg(unix)]
pub fn listen(tx: Sender) -> Result<Server> {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let root = crate::store::Store::directory()?;
    let lock = lock_data(&root)?;
    let dir = tempfile::Builder::new()
        .prefix("stars-ipc-")
        .tempdir_in("/tmp")?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    let path = dir.path().join("control");
    let listener = UnixListener::bind(&path)?;
    let mut f = tempfile::NamedTempFile::new_in(&root)?;
    write!(f, "{}", path.display())?;
    f.persist(root.join("control.path"))?;
    let stopped = Arc::new(AtomicBool::new(false));
    let stop = stopped.clone();
    std::thread::spawn(move || {
        let (push, pull) = async_channel::bounded::<UnixStream>(16);
        for _ in 0..4 {
            let rx = pull.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                while let Ok(mut stream) = rx.recv_blocking() {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    let Some(result) = process(&stream, tx.clone()).transpose() else {
                        continue;
                    };
                    let result = result.map_err(|e| crate::redaction::redact(&format!("{e:#}")));
                    let _ = serde_json::to_writer(&mut stream, &result);
                    let _ = stream.write_all(b"\n");
                }
            });
        }
        for conn in listener.incoming().flatten() {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let _ = push.try_send(conn);
        }
    });
    Ok(Server {
        _temp: dir,
        _lock: lock,
        path,
        stopped,
    })
}

#[cfg(all(test, unix))]
mod tests;
