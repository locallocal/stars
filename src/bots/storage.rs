//! Scheduler ownership, restart recovery and read models.
use super::{Batch, Bot, Crew, Data, Desk, Plan, Record, memory, now};
use crate::{engine::Sender, store::Store};
use anyhow::{Context, Result};
use rusqlite::Connection;
use std::{
    fs::{File, OpenOptions},
    path::PathBuf,
    time::Duration,
};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS bot_config(
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 name TEXT UNIQUE COLLATE NOCASE NOT NULL,
 root TEXT NOT NULL, agent TEXT NOT NULL, profile INTEGER NOT NULL REFERENCES profile(id),
 enabled INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS bot_template(
 bot INTEGER PRIMARY KEY REFERENCES bot_config(id) ON DELETE CASCADE,
 handle TEXT NOT NULL, goal TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bot_crew(
 id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT UNIQUE COLLATE NOCASE NOT NULL);
CREATE TABLE IF NOT EXISTS bot_member(
 crew INTEGER REFERENCES bot_crew(id) ON DELETE CASCADE,
 bot INTEGER REFERENCES bot_config(id), PRIMARY KEY(crew,bot));
CREATE TABLE IF NOT EXISTS bot_batch(
 id INTEGER PRIMARY KEY AUTOINCREMENT, crew INTEGER REFERENCES bot_crew(id) ON DELETE SET NULL,
 goal TEXT NOT NULL, started INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS bot_plan(
 id INTEGER PRIMARY KEY AUTOINCREMENT, bot INTEGER NOT NULL REFERENCES bot_config(id),
 rule TEXT NOT NULL, goal TEXT NOT NULL, filter TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1,
 anchor INTEGER NOT NULL, next INTEGER, last INTEGER, note TEXT NOT NULL DEFAULT '', receipt BLOB,
 UNIQUE(bot, rule, goal, filter));
CREATE INDEX IF NOT EXISTS bot_due ON bot_plan(next) WHERE enabled=1;
CREATE TABLE IF NOT EXISTS bot_job(
 id INTEGER PRIMARY KEY AUTOINCREMENT, bot INTEGER NOT NULL REFERENCES bot_config(id),
 source TEXT NOT NULL, goal TEXT NOT NULL, started INTEGER NOT NULL, session INTEGER,
 state TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '', batch INTEGER REFERENCES bot_batch(id));
CREATE UNIQUE INDEX IF NOT EXISTS bot_active ON bot_job(bot) WHERE state IN ('launching','running','waiting','approval');
CREATE INDEX IF NOT EXISTS bot_results ON bot_job(batch);
CREATE TABLE IF NOT EXISTS bot_question(
 job INTEGER PRIMARY KEY REFERENCES bot_job(id) ON DELETE CASCADE, text TEXT NOT NULL);
";

impl Desk {
    pub(super) fn open(tx: Sender) -> Result<(Self, File)> {
        let base = Store::directory()?.join("bots");
        memory::private_dir(&base)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let lock = options.open(base.join("scheduler.lock"))?;
        lock.try_lock().context("无法锁定助手数据目录")?;
        let db = Store::open()?.0;
        Ok((Self::init(db, base, tx)?, lock))
    }

    pub(super) fn init(db: Connection, base: PathBuf, tx: Sender) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(SCHEMA)?;
        // The exclusive scheduler lock guarantees that these rows belong to a
        // previous app instance. Never resend a prompt after an unexpected exit.
        db.execute(
            "UPDATE bot_job SET state='interrupted', detail='上次运行已中断，未自动重发'
                    WHERE state IN ('launching','running','waiting','approval')",
            [],
        )?;
        db.execute("DELETE FROM bot_question", [])?;
        let desk = Self { db, base, tx };
        desk.advance(now(), true)?;
        Ok(desk)
    }

    pub(super) fn bots(&self) -> Result<Vec<Bot>> {
        let mut q = self.db.prepare(
            "SELECT b.id,b.name,b.root,b.agent,b.profile,b.enabled,
                    coalesce(t.handle,''),coalesce(t.goal,'')
             FROM bot_config b LEFT JOIN bot_template t ON t.bot=b.id
             WHERE b.archived=0 ORDER BY b.id",
        )?;
        Ok(q.query_map([], |r| {
            let id = r.get(0)?;
            Ok(Bot {
                id,
                name: r.get(1)?,
                root: PathBuf::from(r.get::<_, String>(2)?),
                agent: r.get(3)?,
                profile: r.get(4)?,
                enabled: r.get(5)?,
                home: memory::directory(&self.base, id),
                template: r.get(6)?,
                goal: r.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?)
    }
    pub(super) fn bot(&self, id: i64) -> Result<Bot> {
        self.bots()?
            .into_iter()
            .find(|b| b.id == id)
            .context("未找到该助手")
    }
    pub(super) fn crews(&self) -> Result<Vec<Crew>> {
        let mut q = self
            .db
            .prepare("SELECT id,name FROM bot_crew ORDER BY id")?;
        let mut members = self
            .db
            .prepare("SELECT bot FROM bot_member WHERE crew=?1 ORDER BY bot")?;
        Ok(q.query_map([], |row| {
            let id = row.get(0)?;
            let members = members
                .query_map([id], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            Ok(Crew {
                id,
                name: row.get(1)?,
                members,
            })
        })?
        .collect::<Result<_, _>>()?)
    }
    pub(super) fn plans(&self) -> Result<Vec<Plan>> {
        let mut q = self.db.prepare(
            "SELECT id,bot,rule,goal,filter,enabled,next,last,note,anchor FROM bot_plan ORDER BY id DESC",
        )?;
        Ok(q.query_map([], |r| {
            Ok(Plan {
                id: r.get(0)?,
                bot: r.get(1)?,
                rule: r.get(2)?,
                goal: r.get(3)?,
                filter: r.get(4)?,
                enabled: r.get(5)?,
                next: r.get(6)?,
                last: r.get(7)?,
                note: r.get(8)?,
                anchor: r.get(9)?,
            })
        })?
        .collect::<Result<_, _>>()?)
    }
    pub(super) fn plan(&self, id: i64) -> Result<Plan> {
        self.plans()?
            .into_iter()
            .find(|p| p.id == id)
            .context("未找到该自动化")
    }
    pub(super) fn jobs(&self, batch: Option<i64>) -> Result<Vec<Record>> {
        let mut q = self.db.prepare(
            "SELECT j.id,j.bot,b.name,j.session,j.state,j.source,j.goal,j.detail,j.started,j.batch
            FROM bot_job j JOIN bot_config b ON b.id=j.bot
            WHERE (j.batch=?1 OR (?1 IS NULL AND (j.id > (SELECT coalesce(max(id),0)-80 FROM bot_job)
               OR j.state IN ('launching','running','waiting','approval')))) ORDER BY j.id DESC",
        )?;
        Ok(q.query_map([batch], |r| {
            Ok(Record {
                id: r.get(0)?,
                bot: r.get(1)?,
                name: r.get(2)?,
                session: r.get(3)?,
                state: r.get(4)?,
                source: r.get(5)?,
                goal: r.get(6)?,
                detail: r.get(7)?,
                started: r.get(8)?,
                batch: r.get(9)?,
            })
        })?
        .collect::<Result<_, _>>()?)
    }
    pub(super) fn batches(&self) -> Result<Vec<Batch>> {
        let mut q = self.db.prepare(
            "SELECT id,crew,goal,started FROM bot_batch WHERE crew IS NOT NULL ORDER BY id DESC LIMIT 40",
        )?;
        let mut items: Vec<Batch> = q
            .query_map([], |r| {
                Ok(Batch {
                    id: r.get(0)?,
                    crew: r.get(1)?,
                    goal: r.get(2)?,
                    started: r.get(3)?,
                    summary: String::new(),
                    pending: true,
                })
            })?
            .collect::<Result<_, _>>()?;
        for item in &mut items {
            let jobs = self.jobs(Some(item.id))?;
            let done = jobs.iter().filter(|j| j.state == "done").count();
            item.pending = jobs.iter().any(|j| j.active());
            let verdict = if item.pending {
                "协作中"
            } else if done == jobs.len() {
                "已收到全部结果"
            } else {
                "部分成员未完成，请核查"
            };
            let reports = jobs
                .iter()
                .map(|j| {
                    format!(
                        "@{} · {}",
                        j.name,
                        if j.detail.is_empty() {
                            j.label()
                        } else {
                            &j.detail
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            item.summary = format!("{} · {done}/{}\n{reports}", verdict, jobs.len());
        }
        Ok(items)
    }
    pub(super) fn snapshot(&self) -> Result<Data> {
        Ok(Data {
            bots: self.bots()?,
            crews: self.crews()?,
            plans: self.plans()?,
            jobs: self.jobs(None)?,
            batches: self.batches()?,
        })
    }
    pub(super) fn busy(&self, id: i64) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM bot_job WHERE bot=?1 AND state IN ('launching','running','waiting','approval'))",
            [id],
            |r| r.get(0),
        )?)
    }
}
