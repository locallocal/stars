//! Durable, body-free metadata. A single launch can cross days and models.
//! Only differences between cumulative usage samples enter the minute ledger.
use crate::{
    store::Store,
    telemetry::{Metrics, Quota},
};
use anyhow::{Context, Result, ensure};
use chrono::Local;
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub profile: i64,
    pub parent: Option<i64>,
    pub kind: String,
    pub chat: bool,
}
#[derive(Clone, Debug)]
pub struct Profile {
    pub id: i64,
    pub label: String,
    pub short: u64,
    pub long: u64,
}
#[derive(Default, Debug, Clone)]
pub struct Limits {
    pub profile: i64,
    pub agent: String,
    pub five: Option<Quota>,
    pub week: Option<Quota>,
    pub local: [bool; 2],
    pub spent: [u64; 2],
}
#[derive(Clone, Debug, Default)]
pub struct Bucket {
    pub run: i64,
    pub day: String,
    pub profile: i64,
    pub root: String,
    pub agent: String,
    pub model: String,
    pub start: i64,
    pub stop: i64,
    pub exit: Option<i64>,
    pub response: Option<u64>,
    pub input: u64,
    pub output: u64,
    pub read: u64,
    pub write: u64,
    pub cost: Option<f64>,
}
impl Bucket {
    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.read + self.write
    }
}

pub fn init(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS profile(id INTEGER PRIMARY KEY AUTOINCREMENT,label TEXT UNIQUE COLLATE NOCASE NOT NULL,short INTEGER DEFAULT 0, long INTEGER DEFAULT 0);
    INSERT OR IGNORE INTO profile(id,label) VALUES(0,'默认');
    CREATE TABLE IF NOT EXISTS session_detail(session INTEGER PRIMARY KEY REFERENCES session(id) ON DELETE CASCADE,
      profile INTEGER NOT NULL DEFAULT 0 REFERENCES profile(id),parent INTEGER REFERENCES session(id) ON DELETE SET NULL,kind TEXT NOT NULL DEFAULT '',chat INTEGER NOT NULL DEFAULT 0);
    CREATE TABLE IF NOT EXISTS launches(id INTEGER PRIMARY KEY AUTOINCREMENT,session INTEGER NOT NULL,
      profile INTEGER NOT NULL,agent TEXT NOT NULL,root TEXT NOT NULL,started INTEGER NOT NULL,last_seen INTEGER NOT NULL,exit INTEGER,response INTEGER);
    CREATE TABLE IF NOT EXISTS usage_minute(run INTEGER REFERENCES launches(id) ON DELETE CASCADE,
      stamp INTEGER NOT NULL,model TEXT NOT NULL,i INTEGER,o INTEGER,r INTEGER,w INTEGER,usd REAL,PRIMARY KEY(run,stamp,model));
    CREATE INDEX IF NOT EXISTS recent ON usage_minute(stamp);
    CREATE TABLE IF NOT EXISTS account_limits(profile INTEGER,agent TEXT,hours INTEGER,used REAL,reset INTEGER,PRIMARY KEY(profile,agent,hours));
    CREATE TABLE IF NOT EXISTS preferences(key TEXT PRIMARY KEY,value TEXT);
    CREATE TABLE IF NOT EXISTS preview_target(root TEXT PRIMARY KEY REFERENCES project(root) ON DELETE CASCADE,url TEXT);")?;
    Ok(())
}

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
                && !crate::telemetry::sensitive(name),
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
            self.profiles()?.iter().any(|p| p.id == id)
                && crate::pty::PRESETS[..10].iter().any(|p| p.id == agent),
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
    pub fn set_link(&self, id: i64, link: &Link) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO session_detail(session,profile,parent,kind,chat) VALUES(?1,?2,?3,?4,?5)",params![id,link.profile,link.parent,link.kind,link.chat])?;
        Ok(())
    }
    pub fn set_view(&self, id: i64, chat: bool) -> Result<()> {
        self.0.execute("INSERT INTO session_detail(session,chat) VALUES(?1,?2) ON CONFLICT(session) DO UPDATE SET chat=excluded.chat",params![id,chat])?;
        Ok(())
    }
    pub fn begin_run(&self, session: i64) -> Result<i64> {
        let t = Local::now().timestamp();
        self.0.execute("INSERT INTO launches(session,profile,agent,root,started,last_seen)
        SELECT s.id,coalesce(d.profile,0),agent,root,?2,?2 FROM session s LEFT JOIN session_detail d ON s.id=d.session WHERE s.id=?1",params![session,t])?;
        let run = self.0.last_insert_rowid();
        self.0.execute(
            "INSERT INTO usage_minute VALUES(?1,?2,'',0,0,0,0,NULL)",
            params![run, t / 60 * 60],
        )?;
        Ok(run)
    }
    pub fn record(
        &self,
        run: i64,
        last: &mut Metrics,
        m: &Metrics,
        exit: Option<i64>,
    ) -> Result<()> {
        let now = Local::now().timestamp();
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "UPDATE launches SET last_seen=?2,exit=?3,response=coalesce(?4,response) WHERE id=?1",
            params![run, now, exit, m.response_ms],
        )?;
        let delta = [
            m.input.saturating_sub(last.input),
            m.output.saturating_sub(last.output),
            m.cache_read.saturating_sub(last.cache_read),
            m.cache_write.saturating_sub(last.cache_write),
        ];
        let usd = m
            .cost_usd
            .map(|v| (v - last.cost_usd.unwrap_or_default()).max(0.));
        if delta.iter().any(|&d| d > 0)
            || usd.is_some_and(|v| v > 0.)
            || (last.cost_usd.is_none() && usd.is_some())
        {
            tx.execute("INSERT INTO usage_minute VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
            ON CONFLICT(run,stamp,model) DO UPDATE SET i=i+excluded.i,o=o+excluded.o,r=r+excluded.r,w=w+excluded.w,
            usd=CASE WHEN usd IS NULL AND excluded.usd IS NULL THEN NULL ELSE coalesce(usd,0)+coalesce(excluded.usd,0) END",
            params![run,now/60*60,m.model,delta[0],delta[1],delta[2],delta[3],usd])?;
        }
        for (h, quota, previous) in [
            (5, m.five_hour, last.five_hour),
            (168, m.seven_day, last.seven_day),
        ] {
            if quota != previous
                && let Some(q) = quota
            {
                tx.execute("INSERT OR REPLACE INTO account_limits SELECT profile,agent,?2,?3,?4 FROM launches WHERE id=?1",params![run,h,q.used_pct,q.resets_at])?;
            }
        }
        tx.commit()?;
        // Keep the high water mark across log rotation or temporary read failures.
        let mut next = m.clone();
        next.input = last.input.max(m.input);
        next.output = last.output.max(m.output);
        next.cache_read = last.cache_read.max(m.cache_read);
        next.cache_write = last.cache_write.max(m.cache_write);
        next.cost_usd = match (last.cost_usd, m.cost_usd) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        *last = next;
        Ok(())
    }
    pub fn limits(&self) -> Result<Vec<Limits>> {
        let now = Local::now().timestamp();
        let profiles = self.profiles()?;
        let mut stmt=self.0.prepare("SELECT DISTINCT profile,agent FROM launches WHERE agent!='shell' UNION SELECT profile,agent FROM account_limits ORDER BY 1,2")?;
        let mut limits = Vec::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (profile, agent) = row?;
            let Some(p) = profiles.iter().find(|p| p.id == profile) else {
                continue;
            };
            let mut l = Limits {
                profile,
                agent,
                ..Default::default()
            };
            for (k, h, cap) in [(0, 5, p.short), (1, 168, p.long)] {
                let (used,first):(u64,Option<i64>)=self.0.query_row("SELECT coalesce(sum(i+o+r+w),0),min(stamp) FROM usage_minute u JOIN launches l ON u.run=l.id WHERE l.profile=?1 AND agent=?2 AND stamp>?3 AND (i+o+r+w)>0",params![profile,l.agent,now-h*3600],|r|Ok((r.get(0)?,r.get(1)?)))?;
                l.spent[k] = used;
                let mut quota=self.0.query_row("SELECT used,reset FROM account_limits WHERE profile=?1 AND agent=?2 AND hours=?3 AND (reset>?4 OR reset=0)",params![profile,l.agent,h,now],|r|Ok(Quota{used_pct:r.get(0)?,resets_at:r.get(1)?})).ok();
                if quota.is_none() && cap > 0 {
                    l.local[k] = true;
                    quota = Some(Quota {
                        used_pct: 100. * used as f64 / cap as f64,
                        resets_at: first.map_or(0, |t| t + h * 3600),
                    });
                }
                if k == 0 {
                    l.five = quota
                } else {
                    l.week = quota
                }
            }
            limits.push(l);
        }
        Ok(limits)
    }
    pub fn buckets(&self) -> Result<Vec<Bucket>> {
        let mut stmt=self.0.prepare("SELECT run,date(stamp,'unixepoch','localtime') AS day,profile,root,agent,model,started,last_seen,exit,response,sum(i),sum(o),sum(r),sum(w),sum(usd)
        FROM usage_minute u JOIN launches l ON l.id=u.run GROUP BY run,day,model ORDER BY day,run")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Bucket {
                    run: r.get(0)?,
                    day: r.get(1)?,
                    profile: r.get(2)?,
                    root: r.get(3)?,
                    agent: r.get(4)?,
                    model: r.get(5)?,
                    start: r.get(6)?,
                    stop: r.get(7)?,
                    exit: r.get(8)?,
                    response: r.get(9)?,
                    input: r.get(10)?,
                    output: r.get(11)?,
                    read: r.get(12)?,
                    write: r.get(13)?,
                    cost: r.get(14)?,
                })
            })?
            .collect::<Result<_, _>>()?)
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
mod tests {
    use super::*;
    #[test]
    fn cumulative_samples_do_not_double_count_or_erase_closed_runs() -> Result<()> {
        let db = Store::memory()?;
        let root = Path::new("/a");
        db.visit(root)?;
        let p = db.add_profile("Work")?;
        db.select_profile(p)?;
        db.budget(p, "100 500")?;
        let parent = db.create(root, "codex")?;
        db.set_link(
            parent,
            &Link {
                profile: p,
                ..Default::default()
            },
        )?;
        let run = db.begin_run(parent)?;
        let mut old = Metrics::default();
        let mut sample = Metrics {
            model: "demo".into(),
            input: 50,
            output: 20,
            cost_usd: Some(0.7),
            ..Default::default()
        };
        for _ in 0..2 {
            db.record(run, &mut old, &sample, None)?
        }
        sample.output = 45;
        sample.cost_usd = Some(0.9);
        sample.seven_day = Some(Quota {
            used_pct: 33.,
            resets_at: Local::now().timestamp() + 1000,
        });
        db.record(run, &mut old, &sample, Some(0))?;
        let b = db.buckets()?;
        assert_eq!(b.iter().map(Bucket::tokens).sum::<u64>(), 95);
        assert!((b.iter().filter_map(|b| b.cost).sum::<f64>() - 0.9).abs() < 0.0001);
        let l = db.limits()?.remove(0);
        assert_eq!(l.five.unwrap().used_pct, 95.);
        assert_eq!(l.week.unwrap().used_pct, 33.);
        assert_eq!(l.local, [true, false]);
        assert_eq!(db.selected_profile(), p);
        let child = db.create(root, "claude")?;
        db.set_link(
            child,
            &Link {
                profile: p,
                parent: Some(parent),
                kind: "review".into(),
                chat: true,
            },
        )?;
        db.set_view(child, false)?;
        assert_eq!(db.sessions()?[1].link.parent, Some(parent));
        db.delete(parent)?;
        assert_eq!(db.sessions()?[0].link.parent, None);
        assert!(!db.buckets()?.is_empty());
        db.remove_project(root)?;
        assert!(db.buckets()?.is_empty());
        Ok(())
    }
}
