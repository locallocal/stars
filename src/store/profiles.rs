//! Account selection, budget settings and per-agent profile directories.
use super::Store;
use crate::ledger::Profile;
use anyhow::{Context, Result, ensure};
use rusqlite::params;
use std::path::PathBuf;

impl Store {
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut q = self
            .0
            .prepare("SELECT id,label,short,long FROM profile ORDER BY id")?;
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
        ensure!(self.profiles()?.iter().any(|p| p.id == id), "找不到此账号");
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
    pub fn budget(&self, id: i64, values: &str) -> Result<()> {
        let values: Vec<_> = values
            .split_whitespace()
            .map(str::parse::<u64>)
            .collect::<Result<_, _>>()
            .context("请输入两项整数，例如 50000 400000")?;
        ensure!(
            values.len() == 2 && values.iter().all(|n| *n <= 1_000_000_000_000),
            "依次输入 5h 和 7d 的 Token 上限，空格分隔，0 为关闭"
        );
        self.0.execute(
            "UPDATE profile SET short=?1,long=?2 WHERE id=?3",
            params![values[0], values[1], id],
        )?;
        Ok(())
    }
    pub fn profile_home(&self, id: i64, agent: &str) -> Result<Option<PathBuf>> {
        if id == 0 {
            return Ok(None);
        }
        ensure!(
            self.profiles()?.iter().any(|p| p.id == id) && crate::agents::is_agent(agent),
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
