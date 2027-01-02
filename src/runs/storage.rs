//! Atomic run snapshots and durable ownership of each launch attempt.
use super::{Run, Scheduler, Stage};
use crate::{engine::Sender, store::Store};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use std::time::Duration;

impl Scheduler {
    pub(super) fn open(db: Store, tx: Sender) -> Result<Self> {
        db.0.busy_timeout(Duration::from_secs(5))?;
        db.0.execute_batch("CREATE TABLE IF NOT EXISTS rc_runs(
          id INTEGER PRIMARY KEY AUTOINCREMENT, root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
          closed INTEGER NOT NULL, plan TEXT NOT NULL);
          CREATE INDEX IF NOT EXISTS rc_by_project ON rc_runs(root,closed,id DESC);
          CREATE TABLE IF NOT EXISTS rc_attempt(
          id INTEGER PRIMARY KEY AUTOINCREMENT, flow INTEGER NOT NULL REFERENCES rc_runs(id) ON DELETE CASCADE, task TEXT NOT NULL);")?;
        let scheduler = Self { db, tx };
        for mut run in scheduler.list(true)? {
            run.recover();
            scheduler.save(&run)?;
        }
        Ok(scheduler)
    }
    pub(super) fn list(&self, open: bool) -> Result<Vec<Run>> {
        let mut stmt = self.db.0.prepare(if open {
            "SELECT plan FROM rc_runs WHERE closed=0 ORDER BY id DESC"
        } else {
            "SELECT r.plan FROM current_project p JOIN rc_runs r ON r.root=p.root
             WHERE r.closed=0 OR r.id IN (SELECT k.id FROM rc_runs k
             WHERE k.root=p.root AND k.closed=1 ORDER BY k.id DESC LIMIT 32) ORDER BY r.id DESC"
        })?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|v| Ok(serde_json::from_str(&v?)?)).collect()
    }
    pub(super) fn get(&self, id: i64) -> Result<Run> {
        let body: String = self
            .db
            .0
            .query_row("SELECT plan FROM rc_runs WHERE id=?1", [id], |r| r.get(0))
            .context("找不到编排")?;
        Ok(serde_json::from_str(&body)?)
    }
    fn store(c: &Connection, run: &Run) -> Result<()> {
        let count = c.execute(
            "UPDATE rc_runs SET closed=?2,plan=?3 WHERE id=?1",
            params![run.id, run.terminal(), serde_json::to_string(run)?],
        )?;
        ensure!(count == 1, "编排不存在");
        Ok(())
    }
    pub(super) fn save(&self, run: &Run) -> Result<()> {
        Self::store(&self.db.0, run)
    }
    pub(super) fn insert(&self, mut run: Run) -> Result<i64> {
        let tx = self.db.0.unchecked_transaction()?;
        // A CLI dispatch can be the first use of a repository.
        if !self.db.contains_project(&run.root)? {
            self.db.visit(&run.root)?;
            ensure!(self.db.contains_project(&run.root)?, "项目不在此工作区");
        }
        tx.execute(
            "INSERT INTO rc_runs(root,closed,plan) VALUES(?1,0,'')",
            [run.root.to_string_lossy()],
        )?;
        // Git preparation may have taken long enough for an account change.
        ensure!(self.db.has_profile(run.profile)?, "账号不存在");
        let id = tx.last_insert_rowid();
        run.id = id;
        Self::store(&tx, &run)?;
        tx.commit()?;
        Ok(id)
    }

    pub(super) fn attempt(&self, owner: i64) -> Result<(i64, String)> {
        Ok(self.db.0.query_row(
            "SELECT flow,task FROM rc_attempt WHERE id=?1",
            [owner],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    // An immutable attempt number is also the engine's callback owner. A retry
    // gets a new owner so a delayed exit cannot finish its replacement.
    pub(super) fn begin_attempt(&self, run: &mut Run, i: usize) -> Result<i64> {
        let tx = self.db.0.unchecked_transaction()?;
        let task = &mut run.tasks[i];
        tx.execute(
            "INSERT INTO rc_attempt(flow,task) VALUES(?1,?2)",
            params![run.id, task.spec.id],
        )?;
        let owner = tx.last_insert_rowid();
        task.job = Some(owner);
        task.stage = Stage::Starting;
        task.session = None;
        run.record(i, "starting", "准备工作树");
        Self::store(&tx, run)?;
        tx.commit()?;
        Ok(owner)
    }
}
