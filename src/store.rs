//! The only SQLite writer is the core thread. There is deliberately no column
//! for terminal output, command lines, or transcript content.
use crate::telemetry::Metrics;
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Session {
    pub id: i64,
    pub root: PathBuf,
    pub agent: String,
    pub metrics: Metrics,
    pub pid: Option<u32>,
    pub exit: Option<u32>,
}

pub struct Store(Connection);

impl Store {
    pub fn open() -> Result<Self> {
        let dir = std::env::var_os("STARS_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                directories::ProjectDirs::from("dev", "Stars", "Stars")
                    .map(|d| d.data_local_dir().to_owned())
            })
            .context("无法定位应用数据目录")?;
        std::fs::create_dir_all(&dir)?;
        Self::init(Connection::open(dir.join("stars.sqlite3"))?)
    }
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }
    fn init(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
        PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS launcher(agent TEXT PRIMARY KEY, path TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS project(root TEXT PRIMARY KEY, seen INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS session(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
            agent TEXT NOT NULL, model TEXT, tokens INTEGER DEFAULT 0,
            input INTEGER DEFAULT 0, output INTEGER DEFAULT 0,
            cache_read INTEGER DEFAULT 0, cache_write INTEGER DEFAULT 0,
            cost REAL, transcript_path TEXT
        );",
        )?;
        Ok(Self(db))
    }
    pub fn launchers(&self) -> Result<std::collections::HashMap<String, PathBuf>> {
        let mut stmt = self.0.prepare("SELECT agent,path FROM launcher")?;
        Ok(stmt
            .query_map([], |r| {
                Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))
            })?
            .collect::<Result<_, _>>()?)
    }
    pub fn set_launcher(&self, agent: &str, path: Option<&Path>) -> Result<()> {
        if let Some(path) = path {
            let path = path.to_str().context("可执行文件路径必须为 UTF-8")?;
            self.0.execute("INSERT INTO launcher VALUES(?1,?2) ON CONFLICT(agent) DO UPDATE SET path=excluded.path",params![agent,path])?;
        } else {
            self.0
                .execute("DELETE FROM launcher WHERE agent=?1", [agent])?;
        }
        Ok(())
    }
    pub fn visit(&self, root: &Path) -> Result<()> {
        self.0.execute(
            "INSERT INTO project VALUES(?1,1+(SELECT coalesce(max(seen),0) FROM project))
            ON CONFLICT(root) DO UPDATE SET seen=excluded.seen",
            [root.to_string_lossy()],
        )?;
        Ok(())
    }
    pub fn roots(&self) -> Result<Vec<PathBuf>> {
        let mut stmt = self
            .0
            .prepare("SELECT root FROM project ORDER BY seen DESC")?;
        Ok(stmt
            .query_map([], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?
            .collect::<Result<_, _>>()?)
    }
    pub fn remove_project(&self, root: &Path) -> Result<()> {
        self.0.execute(
            "DELETE FROM project WHERE root=?1",
            [root.to_string_lossy()],
        )?;
        Ok(())
    }
    pub fn create(&self, root: &Path, agent: &str) -> Result<i64> {
        self.0.execute(
            "INSERT INTO session(root,agent) VALUES(?1,?2)",
            params![root.to_string_lossy(), agent],
        )?;
        Ok(self.0.last_insert_rowid())
    }
    pub fn metrics(&self, id: i64, m: &Metrics) -> Result<()> {
        self.0.execute(
            "UPDATE session SET model=?2,tokens=?3,input=?4,output=?5,cache_read=?6,
            cache_write=?7,cost=?8,transcript_path=?9 WHERE id=?1",
            params![
                id,
                m.model,
                m.tokens,
                m.input,
                m.output,
                m.cache_read,
                m.cache_write,
                m.cost_usd,
                m.transcript.as_ref().map(|p| p.to_string_lossy())
            ],
        )?;
        Ok(())
    }
    pub fn delete(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM session WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn sessions(&self) -> Result<Vec<Session>> {
        let mut stmt=self.0.prepare("SELECT id,root,agent,model,tokens,input,output,cache_read,cache_write,cost,transcript_path FROM session ORDER BY id")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Session {
                    id: r.get(0)?,
                    root: PathBuf::from(r.get::<_, String>(1)?),
                    agent: r.get(2)?,
                    pid: None,
                    exit: None,
                    metrics: Metrics {
                        model: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        tokens: r.get(4)?,
                        input: r.get(5)?,
                        output: r.get(6)?,
                        cache_read: r.get(7)?,
                        cache_write: r.get(8)?,
                        cost_usd: r.get(9)?,
                        transcript: r.get::<_, Option<String>>(10)?.map(PathBuf::from),
                        ..Default::default()
                    },
                })
            })?
            .collect::<Result<_, _>>()?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_overrides_survive_reopen_and_reset_independently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("state.sqlite3");
        let open = || Store::init(Connection::open(&file)?);
        let codex = dir.path().join("CLI 目录/codex");
        let claude = dir.path().join("claude");
        {
            let db = open()?;
            db.set_launcher("codex", Some(Path::new("/old/codex")))?;
            db.set_launcher("codex", Some(&codex))?;
            db.set_launcher("claude", Some(&claude))?;
        }
        {
            let db = open()?;
            assert_eq!(db.launchers()?["codex"], codex);
            db.set_launcher("codex", None)?;
        }
        let paths = open()?.launchers()?;
        assert_eq!(paths.len(), 1);
        assert_eq!(paths["claude"], claude);
        Ok(())
    }

    #[test]
    fn restores_metadata_without_starting_children() -> Result<()> {
        let db = Store::memory()?;
        let root = Path::new("/project");
        db.visit(root)?;
        for i in 0..100 {
            let id = db.create(root, "codex")?;
            db.metrics(
                id,
                &Metrics {
                    tokens: i,
                    ..Default::default()
                },
            )?;
        }
        let history = db.sessions()?;
        assert!(history.iter().all(|s| s.pid.is_none()));
        assert_eq!(history[99].metrics.tokens, 99);
        db.remove_project(root)?;
        assert!(db.sessions()?.is_empty());
        Ok(())
    }
}
