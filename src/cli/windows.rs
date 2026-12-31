//! Local Windows transport for the same Wire and hook messages as Unix.
//! Private pipe per instance/session, no loopback listener, impersonation,
//! unbounded reads, or caller-controlled file/device paths.
use super::{Sender, Wire};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{self, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE,
        HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_TIMEOUT,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
        PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientSessionId,
            GetNamedPipeServerProcessId, GetNamedPipeServerSessionId, PIPE_REJECT_REMOTE_CLIENTS,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{
            CreateEventW, GetCurrentProcess, OpenProcess, OpenProcessToken,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

const MAX_REQUEST: usize = 256 * 1024;
const MAX_REPLY: usize = 4 * 1024 * 1024;
const MAX_EVENT: usize = 32768;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
fn checked(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn owned(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: callers transfer handles returned by Create*/Open* once.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}
fn sid(process: HANDLE) -> Result<String> {
    // SAFETY: the token remains open for both queries. The token buffer is
    // pointer-aligned, sized by Win32, and retained until the SID is copied.
    unsafe {
        let mut token = null_mut();
        checked(OpenProcessToken(process, TOKEN_QUERY, &mut token))?;
        let token = owned(token)?;
        let mut bytes = 0;
        GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut bytes);
        ensure!(
            (size_of::<TOKEN_USER>()..=65536).contains(&(bytes as usize)),
            "无法读取当前用户"
        );
        let mut data = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        checked(GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            data.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        ))?;
        let user = &*data.as_ptr().cast::<TOKEN_USER>();
        let mut raw = null_mut();
        checked(ConvertSidToStringSidW(user.User.Sid, &mut raw))?;
        let mut n = 0;
        while *raw.add(n) != 0 {
            n += 1;
        }
        let value = String::from_utf16(std::slice::from_raw_parts(raw, n));
        LocalFree(raw.cast());
        Ok(value?)
    }
}
fn session() -> Result<u32> {
    let mut n = 0;
    // SAFETY: process ID belongs to this client and the output is writable.
    checked(unsafe { ProcessIdToSessionId(std::process::id(), &mut n) })?;
    Ok(n)
}
fn create(name: &str, first: bool, count: u32) -> Result<OwnedHandle> {
    // SAFETY: the SDDL contains only the process token's numeric SID.
    // CreateNamedPipe copies the descriptor before returning.
    unsafe {
        let acl = wide(&format!("D:P(A;;GA;;;{})", sid(GetCurrentProcess())?));
        let mut descriptor = null_mut();
        checked(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ))?;
        let attr = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let flags = PIPE_ACCESS_DUPLEX
            | FILE_FLAG_OVERLAPPED
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        let handle = owned(CreateNamedPipeW(
            wide(name).as_ptr(),
            flags,
            PIPE_REJECT_REMOTE_CLIENTS,
            count,
            32768,
            32768,
            1000,
            &attr,
        ));
        LocalFree(descriptor);
        Ok(handle?)
    }
}

// All overlapped operations complete (or are cancelled and drained) before
// dropping the event, the OVERLAPPED, or any buffer supplied by the caller.
fn perform(
    pipe: HANDLE,
    deadline: Instant,
    accepting: Option<&AtomicBool>,
    begin: impl FnOnce(*mut OVERLAPPED) -> i32,
) -> io::Result<usize> {
    // SAFETY: each invocation owns a fresh event and a single outstanding
    // operation. The borrowed pipe remains open throughout this function.
    unsafe {
        let event = owned(CreateEventW(null(), 1, 0, null()))?;
        let mut op = OVERLAPPED {
            hEvent: event.as_raw_handle(),
            ..Default::default()
        };
        let mut bytes = 0;
        if begin(&mut op) == 0 {
            let error = io::Error::last_os_error();
            match error.raw_os_error().map(|n| n as u32) {
                Some(ERROR_PIPE_CONNECTED) if accepting.is_some() => return Ok(0),
                Some(ERROR_IO_PENDING) => (),
                _ => return Err(error),
            }
        }
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let timeout = if accepting.is_some() {
                500
            } else {
                left.as_millis().min(155000) as u32
            };
            if GetOverlappedResultEx(pipe, &op, &mut bytes, timeout, 0) != 0 {
                return Ok(bytes as usize);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(WAIT_TIMEOUT as i32)
                && accepting.is_some_and(|stop| !stop.load(Ordering::Acquire))
            {
                continue;
            }
            CancelIoEx(pipe, &op);
            GetOverlappedResult(pipe, &op, &mut bytes, 1);
            return Err(error);
        }
    }
}
fn receive(pipe: HANDLE, mut buf: &mut [u8], until: Instant) -> Result<()> {
    while !buf.is_empty() {
        ensure!(Instant::now() < until, "接收超时");
        let n = perform(pipe, until, None, |op| {
            // SAFETY: perform holds this slice exclusively until completion.
            unsafe { ReadFile(pipe, buf.as_mut_ptr(), buf.len() as u32, null_mut(), op) }
        })?;
        ensure!(n > 0 && n <= buf.len(), "管道已关闭");
        buf = &mut buf[n..];
    }
    Ok(())
}
fn send(pipe: HANDLE, mut buf: &[u8]) -> Result<()> {
    let until = Instant::now() + IO_TIMEOUT;
    while !buf.is_empty() {
        ensure!(Instant::now() < until, "发送超时");
        let n = perform(pipe, until, None, |op| {
            // SAFETY: all callers bound frame sizes well below u32::MAX.
            unsafe { WriteFile(pipe, buf.as_ptr(), buf.len() as u32, null_mut(), op) }
        })?;
        ensure!(n > 0 && n <= buf.len(), "管道已关闭");
        buf = &buf[n..];
    }
    Ok(())
}
fn read_frame(pipe: HANDLE, limit: usize, timeout: Duration) -> Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut header = [0; 4];
    receive(pipe, &mut header, deadline)?;
    let size = u32::from_le_bytes(header) as usize;
    ensure!((1..=limit).contains(&size), "管道消息长度无效");
    let mut body = vec![0; size];
    receive(pipe, &mut body, deadline)?;
    Ok(body)
}
fn send_frame(pipe: HANDLE, body: &[u8]) -> Result<()> {
    ensure!((1..=MAX_REPLY).contains(&body.len()), "管道消息长度无效");
    send(pipe, &(body.len() as u32).to_le_bytes())?;
    send(pipe, body)
}

type Handler = Box<dyn Fn(&[u8]) -> Result<String> + Send>;
fn serve(pipe: HANDLE, stop: &AtomicBool, limit: usize, handle: &Handler) -> Result<()> {
    perform(pipe, Instant::now(), Some(stop), |op| {
        // SAFETY: the instance is exclusively used by this worker.
        unsafe { ConnectNamedPipe(pipe, op) }
    })?;
    let mut peer = 0;
    // SAFETY: connected server endpoint, valid output pointer.
    checked(unsafe { GetNamedPipeClientSessionId(pipe, &mut peer) })?;
    ensure!(peer == session()?, "本地会话不匹配");
    let body = read_frame(pipe, limit, IO_TIMEOUT)?;
    ensure!(!stop.load(Ordering::Acquire), "会话已关闭");
    let response = handle(&body).map_err(|e| crate::redaction::redact(&format!("{e:#}")));
    let bytes = serde_json::to_vec(&response)?;
    send_frame(pipe, &bytes)?;
    // DisconnectNamedPipe discards unconsumed bytes. Wait for a bounded
    // acknowledgement instead of blocking forever in FlushFileBuffers.
    receive(pipe, &mut [0], Instant::now() + IO_TIMEOUT)
}

pub(crate) struct Listener {
    pub(crate) path: PathBuf,
    stop: Arc<AtomicBool>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
fn listener(
    kind: &str,
    count: u32,
    limit: usize,
    mut handler: impl FnMut() -> Handler,
) -> Result<Listener> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("系统随机源不可用"))?;
    let path = format!(
        r"\\.\pipe\stars.{kind}.{}.{:032x}",
        std::process::id(),
        u128::from_be_bytes(random)
    );
    let listener = Listener {
        path: PathBuf::from(&path),
        stop: Arc::new(AtomicBool::new(false)),
    };
    for slot in 0..count {
        let owned = create(&path, slot == 0, count)?;
        let stop = listener.stop.clone();
        let handler = handler();
        thread::Builder::new()
            .name(format!("stars-{kind}-{slot}"))
            .spawn(move || {
                let pipe = owned.as_raw_handle();
                while !stop.load(Ordering::Acquire) {
                    let _ = serve(pipe, &stop, limit, &handler);
                    // SAFETY: all outstanding I/O above has completed.
                    unsafe {
                        DisconnectNamedPipe(pipe);
                    }
                }
            })?;
    }
    Ok(listener)
}
pub(crate) fn inbox(
    handler: impl Fn(&[u8]) -> Result<String> + Send + 'static,
) -> Result<Listener> {
    let mut first = Some(handler);
    listener("events", 1, MAX_EVENT, || {
        Box::new(first.take().expect("one event pipe"))
    })
}
pub struct Server {
    pub path: PathBuf,
    _listener: Listener,
    _lock: fs::File,
}
pub fn listen(tx: Sender) -> Result<Server> {
    let root = crate::store::Store::directory()?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .open(root.join("control.lock"))
        .context("该数据目录已有 Stars 实例在运行，或目录不可写")?;
    let listener = listener("control", 4, MAX_REQUEST, || {
        let tx = tx.clone();
        Box::new(move |body| super::dispatch(serde_json::from_slice(body)?, tx.clone()))
    })?;
    let mut tmp = tempfile::NamedTempFile::new_in(&root)?;
    write!(tmp, "{}", listener.path.display())?;
    tmp.persist(root.join("control.path"))?;
    Ok(Server {
        path: listener.path.clone(),
        _listener: listener,
        _lock: lock,
    })
}

fn parse_name(path: &str, kind: &str) -> Result<u32> {
    let (pid, nonce) = path
        .strip_prefix(&format!(r"\\.\pipe\stars.{kind}."))
        .and_then(|s| s.split_once('.'))
        .context("无效的 Stars 管道")?;
    ensure!(
        nonce.len() == 32
            && nonce.bytes().all(|b| b.is_ascii_hexdigit())
            && pid.bytes().all(|b| b.is_ascii_digit()),
        "无效的 Stars 管道"
    );
    Ok(pid.parse()?)
}
fn connect(path: &Path, kind: &str) -> Result<OwnedHandle> {
    let name = path.to_str().context("管道名称无效")?;
    let pid = parse_name(name, kind)?;
    let wide = wide(name);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        // SAFETY: the validated path designates only a local Stars named pipe.
        // SECURITY_IDENTIFICATION does not allow the peer to impersonate us.
        let result = owned(unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                null_mut(),
            )
        });
        match result {
            Ok(pipe) => {
                let mut peer = 0;
                let mut owner = 0;
                // SAFETY: query the OS-provided peer, never a client assertion.
                unsafe {
                    checked(GetNamedPipeServerSessionId(pipe.as_raw_handle(), &mut peer))?;
                    checked(GetNamedPipeServerProcessId(
                        pipe.as_raw_handle(),
                        &mut owner,
                    ))?;
                    ensure!(peer == session()? && owner == pid, "管道身份不符");
                    let process = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, owner))?;
                    ensure!(
                        sid(process.as_raw_handle())? == sid(GetCurrentProcess())?,
                        "管道用户不匹配"
                    );
                }
                return Ok(pipe);
            }
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(25))
            }
            Err(e) => return Err(e).context("无法连接，请先启动 Stars"),
        }
    }
}
fn transact(path: &Path, kind: &str, body: &[u8], timeout: Duration) -> Result<String> {
    let client = connect(path, kind)?;
    let pipe = client.as_raw_handle();
    send_frame(pipe, body)?;
    let raw = read_frame(pipe, MAX_REPLY, timeout)?;
    let _ = send(pipe, &[1]);
    let result: Result<String, String> = serde_json::from_slice(&raw)?;
    result.map_err(anyhow::Error::msg)
}
pub(super) fn request(args: Vec<String>) -> Result<String> {
    let path = match std::env::var_os("STARS_CONTROL_SOCKET") {
        Some(value) => PathBuf::from(value),
        None => {
            let file = crate::store::Store::directory()?.join("control.path");
            ensure!(
                file.metadata().is_ok_and(|m| m.len() <= 256),
                "请先启动 Stars"
            );
            PathBuf::from(fs::read_to_string(file)?)
        }
    };
    let session = std::env::var("STARS_SESSION_ID")
        .ok()
        .map(|s| s.parse())
        .transpose()?;
    let body = serde_json::to_vec(&Wire {
        args,
        cwd: std::env::current_dir()?,
        session,
    })?;
    if body.len() > MAX_REQUEST {
        bail!("请求超过 256 KiB")
    }
    transact(&path, "control", &body, Duration::from_secs(155))
}
pub(super) fn send_worker(body: &[u8]) -> Result<()> {
    ensure!(body.len() <= MAX_EVENT, "事件太长");
    let path = std::env::var_os("STARS_EVENT_SOCKET").context("请在 Stars 会话内执行")?;
    transact(Path::new(&path), "events", body, IO_TIMEOUT)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_private_pipe_round_trip_and_scope() -> Result<()> {
        let events = inbox(|body| Ok(String::from_utf8(body.to_owned())?))?;
        let path = &events.path;
        assert!(parse_name(path.to_str().unwrap(), "control").is_err());
        assert!(parse_name(r"\\remote\pipe\stars.events.12.foo", "events").is_err());
        assert!(parse_name(r"C:\file", "control").is_err());
        for payload in ["问题", "确认", "完成"] {
            assert_eq!(
                transact(path, "events", payload.as_bytes(), IO_TIMEOUT)?,
                payload
            );
        }
        Ok(())
    }
}
