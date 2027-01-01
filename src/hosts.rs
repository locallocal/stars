//! Explicitly selected interactive runtimes. A project can have several immutable
//! targets. Normal launchers and unattended jobs do not consult these bindings.
mod command;
mod probe;
pub(crate) use command::{Container, build};
#[cfg(test)]
mod tests;

use crate::{
    engine::{Sender, Update},
    redaction::{redact, sensitive},
    store::Store,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Ssh,
    Starsd,
    Docker,
    Cloud,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Ssh => "SSH",
            Self::Starsd => "Stars 远程服务器",
            Self::Docker => "Docker",
            Self::Cloud => "云沙箱",
        }
    }
    pub fn remote(self) -> bool {
        matches!(self, Self::Ssh | Self::Starsd)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub root: PathBuf,
    pub name: String,
    pub kind: Kind,
    /// SSH destination, local image reference or JSON argv for a trusted wrapper.
    pub target: String,
    pub directory: String,
    pub session: String,
    pub network: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub id: i64,
    pub name: String,
    pub root: PathBuf,
    pub kind: Kind,
    pub target: String,
    pub directory: String,
    pub session: String,
    pub network: bool,
    digest: Option<String>,
}

impl Config {
    fn prepare(draft: Draft) -> Result<Self> {
        let mut data = Self {
            id: 0,
            name: draft.name.trim().into(),
            kind: draft.kind,
            root: draft
                .root
                .canonicalize()
                .context("绑定的项目或工作树不可用")?,
            target: draft.target.trim().into(),
            directory: draft.directory.trim().into(),
            session: draft.session.trim().into(),
            network: draft.network,
            digest: None,
        };
        data.validate()?;
        if data.kind == Kind::Cloud {
            data.digest = Some(command::fingerprint(&data)?);
        }
        Ok(data)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.root.is_absolute() && self.root.is_dir() && self.root.canonicalize()? == self.root,
            "绑定目录已变动，请重新添加环境"
        );
        let root = self.root.to_str().context("工作目录需要 UTF-8 路径")?;
        ensure!(!root.contains(char::is_control), "工作目录包含控制字符");
        ensure!(
            (1..=40).contains(&self.name.chars().count()),
            "请输入 1–40 个字的名称"
        );
        ensure!(
            !self.target.is_empty() && self.target.len() <= 8192,
            "请填写有效的环境配置"
        );
        for value in [&self.name, &self.target, &self.directory, &self.session] {
            ensure!(!unsafe_text(value), "配置含凭据、控制字符或方向控制符");
        }
        ensure!(
            self.kind == Kind::Docker || !self.network,
            "此配置不支持网络开关"
        );
        ensure!(
            self.kind == Kind::Starsd || self.session.is_empty(),
            "只有 starsd 支持恢复会话"
        );
        if self.kind.remote() {
            command::validate_ssh(self)?;
        } else {
            ensure!(self.directory.is_empty(), "非 SSH 环境不接受远端目录");
            if self.kind == Kind::Docker {
                command::validate_image(&self.target)?;
                ensure!(
                    !root.contains([',', '"']),
                    "Docker 挂载路径不能含逗号或双引号"
                );
            } else {
                command::recipe(self)?;
            }
        }
        Ok(())
    }
    pub fn draft(&self) -> Draft {
        Draft {
            root: self.root.clone(),
            name: self.name.clone(),
            kind: self.kind,
            target: self.target.clone(),
            directory: self.directory.clone(),
            session: self.session.clone(),
            network: self.network,
        }
    }
}

fn unsafe_text(value: &str) -> bool {
    sensitive(value)
        || value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS host_config(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
  name TEXT NOT NULL COLLATE NOCASE,
  spec TEXT NOT NULL,
  UNIQUE(root,name));
CREATE TABLE IF NOT EXISTS host_session(
  session INTEGER PRIMARY KEY REFERENCES session(id) ON DELETE CASCADE,
  host INTEGER REFERENCES host_config(id) ON DELETE SET NULL);
";
fn init(store: &Store) -> Result<()> {
    store.0.execute_batch(SCHEMA)?;
    Ok(())
}
fn add(store: &Store, draft: Draft) -> Result<i64> {
    let data = Config::prepare(draft)?;
    let root = data.root.to_str().context("请使用 UTF-8 路径")?;
    let spec = serde_json::to_string(&data)?;
    store
        .0
        .execute(
            "INSERT INTO host_config(root,name,spec) VALUES(?1,?2,?3)",
            params![root, data.name, spec],
        )
        .context("未保存，请确认项目仍在工作台且同项目中名称不重复")?;
    Ok(store.0.last_insert_rowid())
}
fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Config> {
    let raw: String = row.get(1)?;
    let mut cfg: Config = serde_json::from_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    cfg.id = row.get(0)?;
    cfg.root = PathBuf::from(row.get::<_, String>(2)?);
    cfg.name = row.get(3)?;
    Ok(cfg)
}
pub fn load(store: &Store, id: i64) -> Result<Config> {
    init(store)?;
    let cfg = store
        .0
        .query_row(
            "SELECT id,spec,root,name FROM host_config WHERE id=?1",
            [id],
            read_row,
        )
        .context("运行环境不可用，请重新选择环境")?;
    cfg.validate()?;
    Ok(cfg)
}
pub fn remember(store: &Store, session: i64, host: i64) -> Result<()> {
    init(store)?;
    ensure!(
        store.0.execute(
            "INSERT INTO host_session(session,host)
        SELECT s.id,h.id FROM session s JOIN host_config h ON s.root=h.root
        WHERE s.id=?1 AND h.id=?2",
            params![session, host]
        )? == 1,
        "会话和运行环境绑定的项目不一致"
    );
    Ok(())
}
pub fn for_session(store: &Store, session: i64) -> Result<Option<Config>> {
    init(store)?;
    // A tombstone prevents an old SSH session from ever reopening locally.
    let host: Option<Option<i64>> = store
        .0
        .query_row(
            "SELECT host FROM host_session WHERE session=?1",
            [session],
            |r| r.get(0),
        )
        .optional()?;
    match host {
        None => Ok(None),
        Some(None) => bail!("此会话原先的运行环境已移除，请重新选择环境"),
        Some(Some(id)) => load(store, id).map(Some),
    }
}

#[derive(Debug, Default)]
pub struct Fleet {
    pub configs: Vec<Config>,
    pub sessions: HashMap<i64, Option<i64>>,
}
fn snapshot(store: &Store) -> Result<Fleet> {
    let mut q = store
        .0
        .prepare("SELECT id,spec,root,name FROM host_config ORDER BY id DESC")?;
    let configs = q.query_map([], read_row)?.collect::<Result<_, _>>()?;
    let mut q = store.0.prepare("SELECT session,host FROM host_session")?;
    let sessions = q
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(Fleet { configs, sessions })
}

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub cpu: f32,
    pub memory_gb: f64,
    pub time: i64,
}

#[derive(Debug)]
pub enum Request {
    Refresh,
    Add(Draft),
    Remove(i64),
    Watch(i64, bool),
}
#[derive(Debug)]
pub enum Event {
    Snapshot(Fleet),
    Added(i64),
    Watching(i64, bool),
    Sample(i64, Result<Sample, String>),
    Error(String),
}

type Ui = async_channel::Sender<Update>;
fn publish(ui: &Ui, event: Event) {
    let _ = ui.send_blocking(Update::Hosts(event));
}

fn serve(store: &Store, requests: mpsc::Receiver<Request>, ui: &Ui) -> Result<()> {
    init(store)?;
    publish(ui, Event::Snapshot(snapshot(store)?));
    let mut watchers = HashMap::<i64, mpsc::Sender<()>>::new();
    while let Ok(request) = requests.recv() {
        if ui.is_closed() {
            break;
        }
        let result = (|| -> Result<()> {
            match request {
                Request::Refresh => (),
                Request::Add(draft) => {
                    let id = add(store, draft)?;
                    publish(ui, Event::Added(id));
                }
                Request::Remove(id) => {
                    watchers.remove(&id);
                    ensure!(
                        store
                            .0
                            .execute("DELETE FROM host_config WHERE id=?1", [id])?
                            == 1,
                        "环境已移除"
                    );
                    publish(ui, Event::Watching(id, false));
                }
                Request::Watch(id, enabled) => {
                    if enabled && !watchers.contains_key(&id) {
                        ensure!(watchers.len() < 6, "同时监控的运行环境不能超过 6 个");
                        let config = load(store, id)?;
                        ensure!(
                            config.kind != Kind::Cloud,
                            "自定义云沙箱请在服务商控制台查看资源"
                        );
                        let (stop, cancel) = mpsc::channel();
                        watchers.insert(id, stop);
                        let out = ui.clone();
                        thread::spawn(move || {
                            loop {
                                if out.is_closed()
                                    || cancel.try_recv() != Err(mpsc::TryRecvError::Empty)
                                {
                                    break;
                                }
                                let result =
                                    probe::sample(&config).map_err(|e| redact(&format!("{e}")));
                                if cancel.try_recv() != Err(mpsc::TryRecvError::Empty) {
                                    break;
                                }
                                publish(&out, Event::Sample(id, result));
                                if !matches!(
                                    cancel.recv_timeout(Duration::from_secs(15)),
                                    Err(mpsc::RecvTimeoutError::Timeout)
                                ) {
                                    break;
                                }
                            }
                        });
                    } else if !enabled {
                        watchers.remove(&id);
                    }
                    publish(ui, Event::Watching(id, enabled));
                    return Ok(());
                }
            }
            let fleet = snapshot(store)?;
            watchers.retain(|id, _| fleet.configs.iter().any(|c| c.id == *id));
            publish(ui, Event::Snapshot(fleet));
            Ok(())
        })();
        if let Err(error) = result {
            publish(ui, Event::Error(redact(&format!("{error}"))));
        }
    }
    Ok(())
}
pub fn start(_tx: Sender, ui: Ui) -> mpsc::Sender<Request> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        if let Err(e) = Store::open().and_then(|db| serve(&db, rx, &ui)) {
            publish(&ui, Event::Error(redact(&format!("运行环境不可用 · {e}"))));
        }
    });
    tx
}
