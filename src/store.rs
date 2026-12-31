//! The core owns the session ledger. Orchestration services use independent
//! WAL connections for their own tables. Terminal output is never persisted.
mod profiles;
mod sessions;
mod usage;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};

pub struct Store(pub(crate) Connection);

impl Store {
    pub fn directory() -> Result<PathBuf> {
        let dir = std::env::var_os("STARS_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                directories::ProjectDirs::from("dev", "Stars", "Stars")
                    .map(|d| d.data_local_dir().to_owned())
            })
            .context("无法定位应用数据目录")?;
        std::fs::create_dir_all(&dir)?;
        Ok(dir.canonicalize()?)
    }
    pub fn open() -> Result<Self> {
        Self::init(Connection::open(Self::directory()?.join("stars.sqlite3"))?)
    }
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }
    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(include_str!("store/schema.sql"))?;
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
    // Background launches also update project.seen. Remember the desktop
    // selection separately so those launches do not redirect the next window.
    pub fn select_project(&self, root: &Path) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.visit(root)?;
        tx.execute(
            "INSERT OR REPLACE INTO preferences VALUES('desktop_project',?1)",
            [root.to_string_lossy()],
        )?;
        Ok(tx.commit()?)
    }
    pub fn selected_project(&self) -> Result<Option<PathBuf>> {
        let root = self
            .0
            .query_row(
                "SELECT value FROM preferences WHERE key='desktop_project'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(root.map(PathBuf::from))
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
        let tx = self.0.unchecked_transaction()?;
        let root = root.to_string_lossy();
        tx.execute(
            "DELETE FROM preferences WHERE key='desktop_project' AND value=?1",
            [root.as_ref()],
        )?;
        tx.execute("DELETE FROM launches WHERE root=?1", [root.as_ref()])?;
        tx.execute("DELETE FROM project WHERE root=?1", [root.as_ref()])?;
        Ok(tx.commit()?)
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
