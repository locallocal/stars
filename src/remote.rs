//! Opt-in control plane. HTTP is loopback-only, behind the operator's TLS
//! terminator. SSH terminal attachment has a separate, private IPC protocol.
mod api;
mod git;
mod http;
mod push;
use crate::{
    engine::{self, Command, Sender, Update},
    redaction::redact,
    store::Store,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

pub const DEFAULT_ADDR: &str = "127.0.0.1:7827";
#[derive(Clone, Copy)]
pub enum Mode {
    Desktop,
    Daemon(Option<SocketAddr>),
}
impl Mode {
    pub fn headless(self) -> bool {
        matches!(self, Self::Daemon(_))
    }
}

pub fn daemon(args: &[String]) -> Result<String> {
    ensure!(
        std::env::var_os("STARS_SESSION_ID").is_none(),
        "请在独立终端启动 starsd"
    );
    let (mut root, mut address) = (None, None);
    for arg in args.chunks(2) {
        ensure!(
            arg.len() == 2,
            "stars daemon [--listen 127.0.0.1:7827] [--root PATH]"
        );
        match arg[0].as_str() {
            "--listen" if address.is_none() => address = Some(arg[1].parse()?),
            "--root" if root.is_none() => {
                let path = PathBuf::from(&arg[1]).canonicalize()?;
                ensure!(path.is_dir(), "项目目录无效");
                root = Some(path);
            }
            _ => bail!("无效或重复的参数"),
        }
    }
    let (_tx, events) = engine::start_as(root, Mode::Daemon(address));
    while let Ok(ev) = events.recv_blocking() {
        match ev {
            Update::Error(e) => eprintln!("starsd · {e}"),
            Update::Unavailable(e) => bail!("{e}"),
            Update::Quit => return Ok("starsd 已停止".into()),
            Update::Remote(s) => eprintln!(
                "starsd · {} · {} 台已配对",
                s.address.as_deref().unwrap_or("仅本地 IPC"),
                s.devices.len()
            ),
            _ => {}
        }
    }
    bail!("引擎已断开")
}

pub fn summary(s: &str) -> String {
    redact(s)
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(1000)
        .collect()
}
#[derive(Default, Clone, Debug)]
pub struct Status {
    pub address: Option<String>,
    pub code: Option<String>,
    pub devices: Vec<(i64, String)>,
}
#[derive(Clone)]
pub enum Request {
    Start(SocketAddr),
    Stop,
    Pair,
    Revoke(i64),
    Status,
}
impl Request {
    pub fn parse(args: &[String]) -> Result<Self> {
        let args = if args.first().is_some_and(|x| x == "daemon" || x == "remote") {
            &args[1..]
        } else {
            args
        };
        match args {
            [] => Ok(Self::Status),
            [s] if s == "devices" || s == "status" => Ok(Self::Status),
            [s] if s == "pair" => Ok(Self::Pair),
            [s] if s == "stop" => Ok(Self::Stop),
            [s] if s == "start" => Ok(Self::Start(DEFAULT_ADDR.parse()?)),
            [s, id] if s == "revoke" => Ok(Self::Revoke(id.parse()?)),
            [s, a] if s == "start" => Ok(Self::Start(a.parse()?)),
            _ => bail!("stars remote start|stop|status|pair|devices|revoke ID"),
        }
    }
}
pub struct Info {
    pub id: i64,
    pub status: String,
    pub summary: String,
    pub waiting: bool,
    pub approval: bool,
    pub run: i64,
}
pub enum Mobile {
    Snapshot(mpsc::Sender<Vec<Info>>),
    Action(Mutation, mpsc::Sender<Result<(), String>>),
}
pub enum Mutation {
    Reply(i64, String),
    Profile(i64),
    Decision(i64, bool, String),
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("系统随机源不可用"))?;
    Ok(bytes)
}
struct Pin {
    value: String,
    until: Instant,
    tries: u8,
}
#[derive(Default)]
struct Access {
    pin: Option<Pin>,
    active: bool,
    changed: bool,
}
impl Access {
    fn issue(&mut self) -> Result<String> {
        ensure!(self.active, "请先开启远程访问");
        let value = format!("{:08}", u64::from_le_bytes(random()?) % 100_000_000);
        self.pin = Some(Pin {
            value: value.clone(),
            until: Instant::now() + Duration::from_secs(180),
            tries: 5,
        });
        Ok(value)
    }
    fn exchange(&mut self, db: &Store, code: &str, name: &str) -> Result<String> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 48 && !name.contains(char::is_control),
            "设备名称无效"
        );
        let Some(mut pin) = self.pin.take() else {
            bail!("无有效配对码")
        };
        ensure!(self.active && pin.until > Instant::now(), "配对码过期");
        if !bool::from(pin.value.as_bytes().ct_eq(code.as_bytes())) {
            pin.tries -= 1;
            if pin.tries > 0 {
                self.pin = Some(pin)
            }
            self.changed = true;
            bail!("配对码无效")
        }
        self.changed = true;
        let token = random::<32>()?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        ensure!(db.0.execute("INSERT INTO paired_client(name,digest,created) SELECT ?1,?2,unixepoch() WHERE (SELECT count(*) FROM paired_client)<32",params![redact(name),digest(&token)])?==1,"请先移除不用的设备");
        Ok(token)
    }
    fn authorize(&self, db: &Store, token: &str) -> Result<i64> {
        ensure!(self.active && token.len() == 64, "需要配对");
        Ok(db.0.query_row(
            "SELECT id FROM paired_client WHERE digest=?1",
            [digest(token)],
            |r| r.get(0),
        )?)
    }
}
fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}
fn init(db: &Store) -> Result<()> {
    db.0.execute_batch("CREATE TABLE IF NOT EXISTS paired_client(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL,digest TEXT UNIQUE NOT NULL,created INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS web_push(device INTEGER PRIMARY KEY REFERENCES paired_client(id) ON DELETE CASCADE,subscription TEXT NOT NULL,pubkey TEXT NOT NULL)")?;
    Ok(())
}

pub struct Server {
    pub mode: Mode,
    tx: Sender,
    ui: async_channel::Sender<Update>,
    access: Arc<Mutex<Access>>,
    listener: Option<http::Listener>,
}
impl Server {
    pub fn new(
        mode: Mode,
        tx: Sender,
        ui: async_channel::Sender<Update>,
        db: &Store,
    ) -> Result<Self> {
        init(db)?;
        let mut s = Self {
            mode,
            tx,
            ui,
            access: Default::default(),
            listener: None,
        };
        let _ = s.run(
            match mode {
                Mode::Daemon(Some(addr)) => Request::Start(addr),
                _ => Request::Status,
            },
            db,
        )?;
        Ok(s)
    }
    pub fn tick(&self, db: &Store) -> Result<()> {
        let mut lock = self.access.lock().unwrap();
        if lock.pin.as_ref().is_some_and(|p| p.until <= Instant::now()) {
            lock.pin = None;
            lock.changed = true;
        }
        if lock.changed {
            drop(lock);
            self.publish(db)?;
        }
        Ok(())
    }
    fn publish(&self, db: &Store) -> Result<Status> {
        let mut lock = self.access.lock().unwrap();
        lock.changed = false;
        let code = lock.pin.as_ref().map(|p| p.value.clone());
        drop(lock);
        let devices =
            db.0.prepare("SELECT id,name FROM paired_client ORDER BY id DESC")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
        let status = Status {
            address: self.listener.as_ref().map(|l| l.address.to_string()),
            code,
            devices,
        };
        let _ = self.ui.send_blocking(Update::Remote(status.clone()));
        Ok(status)
    }
    pub fn run(&mut self, r: Request, db: &Store) -> Result<String> {
        let mut reply = None;
        match r {
            Request::Start(addr) => {
                ensure!(self.listener.is_none(), "远程访问已开启");
                self.access = Arc::new(Mutex::new(Access {
                    active: true,
                    ..Default::default()
                }));
                self.listener = Some(http::listen(addr, self.access.clone(), self.tx.clone())?);
                push::start(self.tx.clone(), self.access.clone());
            }
            Request::Stop => {
                *self.access.lock().unwrap() = Access::default();
                self.listener = None;
            }
            Request::Pair => {
                ensure!(self.listener.is_some(), "请先开启远程访问");
                reply = Some(self.access.lock().unwrap().issue()?);
            }
            Request::Revoke(id) => {
                ensure!(
                    db.0.execute("DELETE FROM paired_client WHERE id=?1", [id])? == 1,
                    "此设备已移除"
                );
            }
            Request::Status => {}
        }
        let state = self.publish(db)?;
        let mut out = state.address.unwrap_or_else(|| "远程访问已关闭".into());
        for (id, name) in state.devices {
            out.push_str(&format!("\n#{id}  {name}"));
        }
        Ok(reply.unwrap_or(out))
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(mut lock) = self.access.lock() {
            lock.active = false;
        }
    }
}
#[cfg(test)]
mod tests;
