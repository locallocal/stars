//! Account selection, budget settings and per-agent profile directories.
use super::Store;
use crate::ledger::{MAX_TOKEN_BUDGET, Profile};
use anyhow::{Context, Result, ensure};
use rusqlite::{Transaction, TransactionBehavior, params};
use std::path::PathBuf;

impl Store {
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut q = self
            .0
            .prepare("SELECT id,label,short,long FROM active_profile ORDER BY id")?;
        Ok(q.query_map([], |r| {
            Ok(Profile {
                id: r.get(0)?,
                label: r.get(1)?,
                short: r.get(2)?,
                long: r.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?)
    }
    pub(crate) fn has_profile(&self, id: i64) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM active_profile WHERE id=?1)",
            [id],
            |row| row.get(0),
        )?)
    }
    pub fn add_profile(&self, name: &str) -> Result<i64> {
        let name = name.trim();
        ensure!(
            (1..=24).contains(&name.chars().count())
                && !name.contains(char::is_control)
                && !crate::redaction::sensitive(name),
            "请输入 1–24 字的账号别名，请勿填写凭据"
        );
        self.0
            .execute("INSERT INTO profile(label) VALUES(?1)", [name])
            .context("无法创建，请检查账号别名是否重复")?;
        Ok(self.0.last_insert_rowid())
    }
    pub fn select_profile(&self, id: i64) -> Result<()> {
        ensure!(self.has_profile(id)?, "找不到此账号");
        self.0.execute(
            "INSERT OR REPLACE INTO preferences VALUES('profile',?1)",
            [id],
        )?;
        Ok(())
    }
    pub fn selected_profile(&self) -> i64 {
        self.0
            .query_row(
                "SELECT cast(value AS INTEGER) FROM preferences WHERE key='profile'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_default()
    }
    pub fn delete_profile(&self, id: i64) -> Result<()> {
        ensure!(id != 0, "默认账号不能删除");
        // Bot and run creation use separate connections. Reserve the writer
        // before checking their bindings, including paused and recovery runs.
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        ensure!(id > 0 && self.has_profile(id)?, "找不到此账号");
        let table_exists = |name: &str| {
            tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
                [name],
                |r| r.get::<_, bool>(0),
            )
        };
        if table_exists("bot_config")? {
            ensure!(
                !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM bot_config WHERE profile=?1 AND archived=0)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )?,
                "请先归档使用此账号的任务助手"
            );
        }
        if table_exists("rc_runs")? {
            ensure!(
                !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM rc_runs WHERE closed=0 AND json_extract(plan,'$.profile')=?1)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )?,
                "请先结束使用此账号的任务编排"
            );
        }
        tx.execute("INSERT INTO retired_profile(id) VALUES(?1)", [id])?;
        // A control character cannot occur in user aliases. Free the old
        // alias without recycling its ID or touching any login directories.
        tx.execute(
            "UPDATE profile SET label=char(1)||id,short=0,long=0 WHERE id=?1",
            [id],
        )?;
        tx.execute("DELETE FROM account_limits WHERE profile=?1", [id])?;
        tx.execute(
            "UPDATE preferences SET value='0' WHERE key='profile' AND value=?1",
            [id],
        )?;
        Ok(tx.commit()?)
    }
    pub fn budget(&self, id: i64, short: u64, long: u64) -> Result<()> {
        ensure!(
            short <= MAX_TOKEN_BUDGET && long <= MAX_TOKEN_BUDGET,
            "Token 预算不能超过 1,000,000,000,000"
        );
        let updated = self.0.execute(
            "UPDATE profile SET short=?1,long=?2 WHERE id=?3 AND id NOT IN (SELECT id FROM retired_profile)",
            params![short, long, id],
        )?;
        ensure!(updated == 1, "找不到此账号");
        Ok(())
    }
    pub fn profile_home(&self, id: i64, agent: &str) -> Result<Option<PathBuf>> {
        if id == 0 {
            return Ok(None);
        }
        ensure!(
            self.has_profile(id)? && crate::agents::is_agent(agent),
            "账号或 Agent 无效"
        );
        let mut path = Self::directory()?;
        for name in ["profiles", &id.to_string(), agent] {
            path.push(name);
            ensure!(!path.is_symlink(), "账号目录不能是符号链接");
            let mut b = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(0o700);
            }
            if !path.exists() {
                b.create(&path)?;
            }
            ensure!(path.is_dir() && !path.is_symlink(), "无效的账号目录");
        }
        Ok(Some(path))
    }
}
