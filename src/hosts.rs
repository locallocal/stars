//! Workspace-owned connections. Remote paths and resume targets are resolved
//! for the requested checkout, never from a global “last connected” project.
mod command;
mod probe;
pub(crate) use command::{Container, build, build_job};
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
    #[serde(default, skip_serializing)]
    pub root: PathBuf,
    pub kind: Kind,
    pub target: String,
    #[serde(default, skip_serializing)]
    pub directory: String,
    #[serde(default, skip_serializing)]
    pub session: String,
    pub network: bool,
    digest: Option<String>,
    /// Not serialized into the connection. Each checkout has its own remote target.
    #[serde(skip)]
    pub mappings: std::collections::BTreeMap<PathBuf, (String, String)>,
}

impl Config {
    fn prepare(draft: Draft) -> Result<Self> {
        let mut data = Self {
            id: 0,
            name: draft.name.trim().into(),
            kind: draft.kind,
            root: if draft.root.as_os_str().is_empty() {
                PathBuf::new()
            } else {
                draft.root.canonicalize().context("绑定的项目不可用")?
            },
            target: draft.target.trim().into(),
            directory: draft.directory.trim().into(),
            session: draft.session.trim().into(),
            network: draft.network,
            digest: None,
            mappings: Default::default(),
        };
        data.validate()?;
        if data.kind == Kind::Cloud {
            data.digest = Some(command::fingerprint(&data)?);
        }
        Ok(data)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.root.as_os_str().is_empty()
                || (self.root.is_absolute()
                    && self.root.is_dir()
                    && self.root.canonicalize()? == self.root),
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
    pub fn managed(&self) -> bool {
        matches!(self.kind, Kind::Ssh | Kind::Docker)
    }
    #[cfg(feature = "desktop")]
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

pub fn managed_agent(agent: &str) -> bool {
    matches!(agent, "codex" | "claude")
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
  workspace INTEGER NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
  name TEXT NOT NULL COLLATE NOCASE,
  spec TEXT NOT NULL,
  UNIQUE(workspace,name));
CREATE TABLE IF NOT EXISTS host_project(
  host INTEGER NOT NULL REFERENCES host_config(id) ON DELETE CASCADE,
  root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
  directory TEXT NOT NULL,
  session TEXT NOT NULL,
  PRIMARY KEY(host,root));
CREATE TABLE IF NOT EXISTS host_session(
  session INTEGER PRIMARY KEY REFERENCES session(id) ON DELETE CASCADE,
  host INTEGER REFERENCES host_config(id) ON DELETE SET NULL);
";
fn init(store: &Store) -> Result<()> {
    store.0.execute_batch(SCHEMA)?;
    Ok(())
}
fn insert_mapping(db: &rusqlite::Connection, id: i64, data: &Config) -> Result<()> {
    ensure!(
        db.execute(
            "INSERT INTO host_project(host,root,directory,session)
             SELECT h.id,p.root,?3,?4 FROM host_config h
             JOIN project p ON p.workspace=h.workspace
             WHERE h.id=?1 AND p.root=?2 AND h.workspace=(SELECT id FROM active_workspace)
             ON CONFLICT(host,root) DO UPDATE SET directory=excluded.directory,session=excluded.session",
            params![id,data.root.to_str().context("请使用 UTF-8 路径")?,data.directory,data.session],
        )? == 1,
        "当前工作区中没有此项目"
    );
    Ok(())
}

fn add(store: &Store, workspace: i64, draft: Draft) -> Result<i64> {
    let data = Config::prepare(draft)?;
    let tx = store.0.unchecked_transaction()?;
    ensure!(
        store.current_workspace()? == workspace,
        "工作区已切换，请重试"
    );
    tx.execute(
        "INSERT INTO host_config(workspace,name,spec)
        VALUES((SELECT id FROM active_workspace),?1,?2)",
        params![data.name, serde_json::to_string(&data)?],
    )
    .context("未保存，请确认工作区中的环境名称不重复")?;
    let id = tx.last_insert_rowid();
    if data.kind.remote() && !data.root.as_os_str().is_empty() {
        insert_mapping(&tx, id, &data)?;
    }
    tx.commit()?;
    Ok(id)
}

fn bind(store: &Store, id: i64, draft: Draft) -> Result<()> {
    let mut cfg = load(store, id)?;
    ensure!(cfg.kind.remote(), "此配置不支持目录映射");
    cfg.root = draft.root.canonicalize()?;
    cfg.directory = draft.directory;
    cfg.session = draft.session;
    cfg.validate()?;
    insert_mapping(&store.0, id, &cfg)
}

fn remove(store: &Store, id: i64) -> Result<()> {
    // Serialize with the scheduler's runtime validation. A Bot cannot claim
    // this environment between the last reference check and the deletion.
    let tx =
        rusqlite::Transaction::new_unchecked(&store.0, rusqlite::TransactionBehavior::Immediate)?;
    let has_bots = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='bot_config')",
        [],
        |r| r.get::<_, bool>(0),
    )?;
    if has_bots {
        ensure!(
            !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM bot_config WHERE archived=0 AND host=?1)",
                [id],
                |r| r.get::<_, bool>(0),
            )?,
            "请先调整使用此环境的助手"
        );
    }
    ensure!(
        tx.execute(
            "DELETE FROM host_config WHERE id=?1 AND workspace=(SELECT id FROM active_workspace)",
            [id],
        )? == 1,
        "环境已移除"
    );
    Ok(tx.commit()?)
}

fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Config> {
    let raw: String = row.get(1)?;
    let mut cfg: Config = serde_json::from_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    cfg.id = row.get(0)?;
    cfg.name = row.get(2)?;
    Ok(cfg)
}
fn load(store: &Store, id: i64) -> Result<Config> {
    let cfg = store.0.query_row(
            "SELECT id,spec,name FROM host_config WHERE id=?1 AND workspace=(SELECT id FROM active_workspace)",
            [id], read_row,
        ).context("运行环境不可用，请重新选择环境")?;
    cfg.validate()?;
    Ok(cfg)
}

/// A background job may still own a project outside the visible workspace.
/// Authorize by the persisted project membership in that case.
pub(crate) fn for_project(store: &Store, id: i64, root: &Path, background: bool) -> Result<Config> {
    let (mut cfg, dir, session) = store
        .0
        .query_row(
            "SELECT h.id,h.spec,h.name,m.directory,m.session FROM host_config h
         JOIN project p ON h.workspace=p.workspace
         LEFT JOIN host_project m ON m.host=h.id AND m.root=p.root
         WHERE h.id=?1 AND p.root=?2 AND (?3 OR h.workspace=(SELECT id FROM active_workspace))",
            params![id, root.to_string_lossy(), background],
            |row| {
                Ok((
                    read_row(row)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .context("项目与运行环境不在同一工作区")?;
    cfg.root = root.to_owned();
    if cfg.kind.remote() {
        cfg.directory = dir.context("请先在运行环境中设置项目目录映射")?;
        cfg.session = session.unwrap_or_default();
    }
    cfg.validate()?;
    Ok(cfg)
}

pub fn remember(store: &Store, session: i64, host: i64) -> Result<()> {
    ensure!(
        store.0.execute(
            "INSERT INTO host_session(session,host)
             SELECT s.id,h.id FROM session s JOIN project p ON p.root=s.root
             JOIN host_config h ON p.workspace=h.workspace WHERE s.id=?1 AND h.id=?2",
            params![session, host]
        )? == 1,
        "项目与运行环境不在同一工作区"
    );
    Ok(())
}
fn session_binding(store: &Store, session: i64) -> Result<Option<(Option<i64>, String)>> {
    init(store)?;
    Ok(store.0.query_row(
            "SELECT hs.host,s.root FROM host_session hs JOIN session s ON s.id=hs.session WHERE hs.session=?1",
            [session], |r| Ok((r.get::<_,Option<i64>>(0)?,r.get::<_,String>(1)?)),
        ).optional()?)
}

// A background coordinator may belong to a different workspace. Compare
// its persisted binding without using the desktop's current selection.
pub(crate) fn session_matches(store: &Store, session: i64, host: Option<i64>) -> Result<bool> {
    Ok(match session_binding(store, session)? {
        None => host.is_none(),
        Some((None, _)) => false,
        Some((Some(id), _)) => host == Some(id),
    })
}

pub fn for_session(store: &Store, session: i64) -> Result<Option<Config>> {
    // A tombstone prevents an old SSH session from ever reopening locally.
    match session_binding(store, session)? {
        None => Ok(None),
        Some((None, _)) => bail!("此会话原先的运行环境已移除，请重新选择环境"),
        Some((Some(id), root)) => for_project(store, id, Path::new(&root), false).map(Some),
    }
}

#[derive(Debug, Default)]
pub struct Fleet {
    pub workspace: i64,
    pub configs: Vec<Config>,
    pub sessions: HashMap<i64, Option<i64>>,
}
fn snapshot(store: &Store) -> Result<Fleet> {
    let tx = store.0.unchecked_transaction()?;
    let mut fleet = Fleet {
        workspace: store.current_workspace()?,
        ..Default::default()
    };
    {
        let mut q = tx.prepare(
            "SELECT h.id,h.spec,h.name,m.root,m.directory,m.session FROM host_config h
             LEFT JOIN host_project m ON h.id=m.host WHERE h.workspace=(SELECT id FROM active_workspace)
             ORDER BY h.id DESC,m.root")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            if fleet.configs.last().is_none_or(|c| c.id != id) {
                fleet.configs.push(read_row(row)?);
            }
            if let Some(root) = row.get::<_, Option<String>>(3)?
                && let Some(cfg) = fleet.configs.last_mut()
            {
                cfg.mappings.insert(root.into(), (row.get(4)?, row.get(5)?));
            }
        }
        let mut q = tx.prepare(
            "SELECT hs.session,hs.host FROM host_session hs JOIN session s ON hs.session=s.id
            JOIN project p ON p.root=s.root WHERE p.workspace=(SELECT id FROM active_workspace)",
        )?;
        fleet.sessions = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
    }
    tx.commit()?;
    Ok(fleet)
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
    Add(i64, Draft),
    Bind(i64, Draft),
    Remove(i64),
    Watch(i64, bool),
    Detect(i64),
}
#[derive(Debug)]
pub enum Event {
    Snapshot(Fleet),
    Added(i64, i64),
    Watching(i64, bool),
    Detected(i64, Result<Vec<&'static str>, String>),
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
                Request::Add(workspace, draft) => {
                    let id = add(store, workspace, draft)?;
                    publish(ui, Event::Added(workspace, id));
                }
                Request::Bind(id, draft) => {
                    let workspace = store.current_workspace()?;
                    bind(store, id, draft)?;
                    publish(ui, Event::Added(workspace, id));
                }
                Request::Remove(id) => {
                    remove(store, id)?;
                    watchers.remove(&id);
                    publish(ui, Event::Watching(id, false));
                }
                Request::Detect(id) => {
                    let config = load(store, id);
                    let out = ui.clone();
                    thread::spawn(move || {
                        let result = config
                            .and_then(|cfg| probe::discover(&cfg))
                            .map_err(|e| redact(&e.to_string()));
                        publish(&out, Event::Detected(id, result));
                    });
                    return Ok(());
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
