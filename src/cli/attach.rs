//! Private IPC only. The terminal client can disconnect without owning the PTY.
//! Writes to a slow viewer never block the engine. Input carries its generation.
use super::*;
use std::{io, net::Shutdown, sync::Arc, thread};

pub enum Target {
    Id(i64),
    New {
        agent: String,
        root: PathBuf,
        alias: Option<String>,
    },
}
pub struct Connection {
    pub id: i64,
    pub generation: u64,
    pub screen: Vec<u8>,
    pub stream: async_channel::Receiver<Arc<[u8]>>,
}
pub enum Request {
    Join(Target, mpsc::Sender<Result<Connection, String>>),
    Input(i64, u64, Vec<u8>),
    Size(i64, u64, u16, u16),
}
fn parse(args: &[String]) -> Result<Target> {
    if let [id] = args {
        let n = id.parse::<i64>().context("请输入会话编号")?;
        ensure!(n > 0, "请输入正整数");
        return Ok(Target::Id(n));
    }
    ensure!(
        args.len() == 4 || args.len() == 6,
        "请使用 stars attach --new AGENT --cwd PATH [--name KEY]"
    );
    let mut fields = std::collections::HashMap::new();
    for pair in args.chunks(2) {
        ensure!(
            matches!(pair[0].as_str(), "--new" | "--cwd" | "--name")
                && fields.insert(pair[0].as_str(), pair[1].clone()).is_none(),
            "参数错误"
        );
    }
    let agent = fields.remove("--new").context("需提供 --new")?;
    ensure!(
        crate::pty::PRESETS.iter().any(|p| p.id == agent),
        "未知 Agent"
    );
    let root = PathBuf::from(fields.remove("--cwd").context("需提供 --cwd")?);
    ensure!(root.is_absolute() && root.is_dir(), "请指定项目绝对路径");
    let alias = fields.remove("--name");
    if let Some(k) = &alias {
        ensure!(
            (1..=64).contains(&k.len())
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
            "无效会话名"
        );
    }
    Ok(Target::New {
        agent,
        root: root.canonicalize()?,
        alias,
    })
}
pub(super) fn serve(mut socket: UnixStream, tx: Sender, args: &[String]) -> Result<()> {
    let (reply, rx) = mpsc::channel();
    tx.try_send(Command::Attach(Request::Join(parse(args)?, reply)))
        .map_err(|_| anyhow::anyhow!("引擎繁忙"))?;
    let Connection {
        id,
        generation,
        screen,
        stream,
    } = rx
        .recv_timeout(Duration::from_secs(15))?
        .map_err(anyhow::Error::msg)?;
    socket.set_read_timeout(None)?;
    let mut reader = socket.try_clone()?;
    serde_json::to_writer(&mut socket, &Ok::<_, String>(format!("#{id}")))?;
    socket.write_all(b"\n")?;
    let detach = stream.clone();
    thread::spawn(move || {
        if socket.write_all(&screen).is_ok() {
            while let Ok(chunk) = stream.recv_blocking() {
                if socket.write_all(&chunk).is_err() {
                    break;
                }
            }
        }
        let _ = socket.shutdown(Shutdown::Both);
    });
    thread::spawn(move || {
        let mut header = [0u8; 2];
        while reader.read_exact(&mut header).is_ok() {
            let n = u16::from_be_bytes(header) as usize;
            let req = if n == 0 {
                let mut b = [0; 4];
                if reader.read_exact(&mut b).is_err() {
                    break;
                }
                Request::Size(
                    id,
                    generation,
                    u16::from_be_bytes([b[0], b[1]]),
                    u16::from_be_bytes([b[2], b[3]]),
                )
            } else {
                if n > 8192 {
                    break;
                }
                let mut b = vec![0; n];
                if reader.read_exact(&mut b).is_err() {
                    break;
                }
                Request::Input(id, generation, b)
            };
            if tx.send(Command::Attach(req)).is_err() {
                break;
            }
        }
        detach.close();
        let _ = reader.shutdown(Shutdown::Both);
    });
    Ok(())
}
struct Raw(libc::termios);
impl Drop for Raw {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(0, libc::TCSANOW, &self.0);
        }
    }
}
fn raw() -> Option<Raw> {
    // SAFETY: tcgetattr fills the entire platform termios on success. Restore it
    // even if transport setup or stdout fails after switching to raw mode.
    unsafe {
        let mut term = std::mem::zeroed();
        if libc::tcgetattr(0, &mut term) != 0 {
            return None;
        }
        let old = Raw(term);
        libc::cfmakeraw(&mut term);
        (libc::tcsetattr(0, libc::TCSANOW, &term) == 0).then_some(old)
    }
}
fn dims() -> Option<(u16, u16)> {
    unsafe {
        let mut win: libc::winsize = std::mem::zeroed();
        (libc::ioctl(0, libc::TIOCGWINSZ, &mut win) == 0 && win.ws_col > 0 && win.ws_row > 0)
            .then_some((win.ws_col, win.ws_row))
    }
}
pub(super) fn client(args: Vec<String>) -> Result<String> {
    use std::os::fd::AsRawFd;
    let mut socket = open(args)?;
    // Do not let the handshake consume the beginning of the terminal stream.
    let mut line = Vec::new();
    loop {
        let mut b = [0];
        socket.read_exact(&mut b)?;
        if b[0] == b'\n' {
            break;
        }
        ensure!(line.len() < 8192, "无效响应");
        line.push(b[0]);
    }
    let id =
        serde_json::from_slice::<Result<String, String>>(&line)?.map_err(anyhow::Error::msg)?;
    socket.set_read_timeout(None)?;
    eprintln!("starsd · {id} · Ctrl+] 分离");
    let _guard = raw();
    let mut last = None;
    let mut buf = [0; 8192];
    let mut output = io::stdout().lock();
    let mut input = io::stdin().lock();
    loop {
        if let Some((cols, rows)) = dims()
            && last != Some((cols, rows))
        {
            last = Some((cols, rows));
            for word in [0, cols, rows] {
                socket.write_all(&word.to_be_bytes())?;
            }
        }
        let mut fds = [0, socket.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY: the two descriptors remain alive throughout poll.
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, 350) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e.into());
        }
        if fds[1].revents != 0 {
            let n = socket.read(&mut buf)?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n])?;
            output.flush()?;
        }
        if fds[0].revents != 0 {
            let n = input.read(&mut buf)?;
            let end = buf[..n].iter().position(|b| *b == 0x1d).unwrap_or(n);
            if end > 0 {
                socket.write_all(&(end as u16).to_be_bytes())?;
                socket.write_all(&buf[..end])?;
            }
            if n == 0 || end < n {
                break;
            }
        }
    }
    if _guard.is_some() {
        output.write_all(b"\x1b[0m\x1b[?25h\x1b[?1049l\x1b[?2004l\x1b[?1000l\x1b[?1006l\r\n")?;
    }
    Ok(format!("starsd · {id} 已分离"))
}
