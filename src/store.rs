//! The core owns the session ledger. Assistant services use independent
//! WAL connections for their own tables. Terminal output is never persisted.
pub(crate) mod location;
mod profiles;
mod sessions;
mod usage;
pub(crate) mod workspace;

use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

pub struct Store(pub(crate) Connection);

impl Store {
    pub fn directory() -> Result<PathBuf> {
        location::directory()
    }
    pub fn open() -> Result<Self> {
        Self::init(Connection::open(
            Self::directory()?.join("workspaces.sqlite3"),
        )?)
    }
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }
    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(include_str!("store/schema.sql"))?;
        // Previously grouped directories are independent projects now. Break
        // the old cascading relationship before removing any project can
        // delete another directory's sessions or its newly provisioned Bot.
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='project_parent')",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            let tx = db.unchecked_transaction()?;
            tx.execute("UPDATE project SET parent=NULL WHERE parent IS NOT NULL", [])?;
            tx.execute("DROP INDEX IF EXISTS project_parent", [])?;
            tx.commit()?;
        }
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
    pub fn preview_for(&self, root: &Path) -> Option<String> {
        self.0
            .query_row(
                "SELECT url FROM preview_target WHERE root=?1",
                [root.to_string_lossy()],
                |r| r.get(0),
            )
            .ok()
    }
}

#[cfg(test)]
mod tests;
