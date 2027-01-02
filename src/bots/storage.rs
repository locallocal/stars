//! Scheduler ownership, restart recovery and read models.
use super::{Batch, Bot, Crew, Data, Desk, Plan, Record, memory, now};
use crate::{engine::Sender, store::Store};
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use std::{
    fs::{File, OpenOptions},
    path::PathBuf,
    time::Duration,
};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS bot_config(
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 name TEXT COLLATE NOCASE NOT NULL,
 workspace INTEGER NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
 root TEXT UNIQUE REFERENCES project(root) ON DELETE CASCADE,
 host INTEGER, agent TEXT NOT NULL, profile INTEGER NOT NULL REFERENCES profile(id),
 enabled INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0,
 UNIQUE(workspace,name));
CREATE TABLE IF NOT EXISTS bot_resume(
 bot INTEGER PRIMARY KEY REFERENCES bot_config(id) ON DELETE CASCADE,
 session INTEGER NOT NULL UNIQUE REFERENCES session(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS bot_template(
 bot INTEGER PRIMARY KEY REFERENCES bot_config(id) ON DELETE CASCADE,
 handle TEXT NOT NULL, goal TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bot_avatar(
 bot INTEGER PRIMARY KEY REFERENCES bot_config(id) ON DELETE CASCADE,
 builtin INTEGER, png BLOB,
 CHECK((builtin IS NOT NULL AND png IS NULL) OR (builtin IS NULL AND png IS NOT NULL)));
CREATE TABLE IF NOT EXISTS bot_crew(
 id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT COLLATE NOCASE NOT NULL,
 workspace INTEGER NOT NULL REFERENCES workspace(id) ON DELETE CASCADE, UNIQUE(workspace,name));
CREATE TABLE IF NOT EXISTS bot_member(
 crew INTEGER REFERENCES bot_crew(id) ON DELETE CASCADE,
 bot INTEGER REFERENCES bot_config(id) ON DELETE CASCADE, PRIMARY KEY(crew,bot));
CREATE TABLE IF NOT EXISTS bot_batch(
 id INTEGER PRIMARY KEY AUTOINCREMENT, root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE, crew INTEGER REFERENCES bot_crew(id) ON DELETE SET NULL,
 goal TEXT NOT NULL, started INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS bot_plan(
 id INTEGER PRIMARY KEY AUTOINCREMENT, root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
 bot INTEGER NOT NULL REFERENCES bot_config(id) ON DELETE CASCADE,
 rule TEXT NOT NULL, goal TEXT NOT NULL, filter TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1,
 anchor INTEGER NOT NULL, next INTEGER, last INTEGER, note TEXT NOT NULL DEFAULT '', receipt BLOB,
 UNIQUE(root, bot, rule, goal, filter));
CREATE INDEX IF NOT EXISTS bot_due ON bot_plan(next) WHERE enabled=1;
CREATE TABLE IF NOT EXISTS bot_job(
 id INTEGER PRIMARY KEY AUTOINCREMENT, bot INTEGER REFERENCES bot_config(id) ON DELETE CASCADE,
 root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
 parent INTEGER REFERENCES bot_job(id) ON DELETE CASCADE, ticket INTEGER NOT NULL DEFAULT 0,
 cancelled INTEGER NOT NULL DEFAULT 0,
 previous INTEGER UNIQUE,
 source TEXT NOT NULL, goal TEXT NOT NULL, started INTEGER NOT NULL, session INTEGER,
 state TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '', batch INTEGER REFERENCES bot_batch(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS bot_dependency(
 job INTEGER NOT NULL REFERENCES bot_job(id) ON DELETE CASCADE,
 predecessor INTEGER NOT NULL REFERENCES bot_job(id) ON DELETE CASCADE, PRIMARY KEY(job,predecessor));
CREATE INDEX IF NOT EXISTS bot_reverse ON bot_dependency(predecessor);
CREATE INDEX IF NOT EXISTS bot_children ON bot_job(parent);
CREATE INDEX IF NOT EXISTS bot_recent ON bot_job(root,id DESC);
CREATE INDEX IF NOT EXISTS bot_tickets ON bot_job(ticket);
CREATE INDEX IF NOT EXISTS bot_queued ON bot_job(bot,ticket,id) WHERE state='queued';
CREATE INDEX IF NOT EXISTS bot_progress ON bot_job(state,root);
CREATE VIEW IF NOT EXISTS visible_bot_job AS SELECT j.* FROM bot_job j
 JOIN project p ON p.root=j.root JOIN active_workspace a ON p.workspace=a.id;
-- A plan aggregating children no longer owns a process. The coordinator
-- can answer follow-up questions while retaining the plan's progress.
DROP INDEX IF EXISTS bot_active;
CREATE UNIQUE INDEX IF NOT EXISTS bot_execution_slot ON bot_job(bot) WHERE state IN ('launching','running','waiting','approval');
CREATE INDEX IF NOT EXISTS bot_results ON bot_job(batch);
CREATE TABLE IF NOT EXISTS bot_question(
 job INTEGER PRIMARY KEY REFERENCES bot_job(id) ON DELETE CASCADE, text TEXT NOT NULL);
";

impl Desk {
    pub(super) fn open(tx: Sender) -> Result<(Self, File)> {
        let base = Store::directory()?.join("workspaces");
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
        let schema = db.unchecked_transaction()?;
        schema.execute_batch(SCHEMA)?;
        schema.commit()?;
        // The exclusive scheduler lock guarantees that these rows belong to a
        // previous app instance. Never resend a prompt after an unexpected exit.
        db.execute(
            "UPDATE bot_job SET state='interrupted', detail='上次运行已中断，未自动重发'
                    WHERE state IN ('launching','running','waiting','approval')",
            [],
        )?;
        db.execute("DELETE FROM bot_question", [])?;
        db.execute("DELETE FROM bot_resume", [])?;
        // One-time retirement of the former checkout policy. Keep history but
        // never silently redirect a pending write or delegated task to the project.
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='bot_writer')",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            let tx = db.unchecked_transaction()?;
            tx.execute(
                "UPDATE bot_job SET state='interrupted',detail='任务执行方式已调整，请确认后重新分配'
                 WHERE state IN ('queued','blocked','unassigned')
                 AND (delegate IS NOT NULL OR tree IS NOT NULL OR isolate IS NOT NULL OR write_files=1)",
                [],
            )?;
            tx.execute("DROP INDEX bot_writer", [])?;
            tx.commit()?;
        }
        let desk = Self {
            db,
            base,
            tx,
            events: Default::default(),
            avatars: Default::default(),
        };
        desk.ensure_projects()?;
        desk.advance(now(), true)?;
        desk.pump()?;
        Ok(desk)
    }

    pub(super) fn workspace(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT id FROM active_workspace", [], |row| row.get(0))?)
    }

    pub(super) fn bots(&self) -> Result<Vec<Bot>> {
        self.visible_bots(None)
    }

    fn visible_bots(&self, selected: Option<i64>) -> Result<Vec<Bot>> {
        let workspace = self.workspace()?;
        let mut bots = self.list_bots(Some(workspace), selected)?;
        self.avatars
            .borrow_mut()
            .populate(&self.db, workspace, &mut bots)?;
        Ok(bots)
    }

    // Planner and worker lookups can target other workspaces. They never
    // need to load images or evict the active desktop's thumbnail cache.
    pub(super) fn list_bots(
        &self,
        workspace: Option<i64>,
        selected: Option<i64>,
    ) -> Result<Vec<Bot>> {
        let mut q = self.db.prepare_cached(
            "SELECT b.id,b.name,coalesce(b.root,''),b.agent,b.profile,b.enabled,
                    coalesce(t.handle,''),coalesce(t.goal,''),b.workspace,b.host,p.id
             FROM bot_config b LEFT JOIN bot_template t ON t.bot=b.id
             LEFT JOIN project p ON p.root=b.root
             WHERE b.archived=0 AND (?1 IS NULL OR b.workspace=?1)
               AND (?2 IS NULL OR b.id=?2) ORDER BY b.id",
        )?;
        Ok(q.query_map(params![workspace, selected], |r| {
            let id = r.get(0)?;
            let workspace = r.get(8)?;
            let base = memory::scope(&self.base, workspace, r.get(10)?);
            Ok(Bot {
                id,
                workspace,
                host: r.get(9)?,
                name: r.get(1)?,
                avatar: Default::default(),
                root: PathBuf::from(r.get::<_, String>(2)?),
                agent: r.get(3)?,
                profile: r.get(4)?,
                enabled: r.get(5)?,
                home: memory::directory(&base, id),
                template: r.get(6)?,
                goal: r.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?)
    }

    // UI requests are scoped to the selected workspace. Existing workers may
    // continue making authenticated tool calls after the user switches away.
    pub(super) fn bot(&self, id: i64) -> Result<Bot> {
        self.visible_bots(Some(id))?.pop().context("未找到该助手")
    }
    pub(super) fn worker(&self, id: i64) -> Result<Bot> {
        self.list_bots(None, Some(id))?
            .pop()
            .context("未找到该助手")
    }

    pub(super) fn crews(&self) -> Result<Vec<Crew>> {
        let mut q = self
            .db
            .prepare("SELECT id,name FROM bot_crew WHERE workspace=(SELECT id FROM active_workspace) ORDER BY id")?;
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
        self.read_plans(Some(self.workspace()?))
    }
    pub(super) fn read_plans(&self, workspace: Option<i64>) -> Result<Vec<Plan>> {
        let mut q = self.db.prepare(
            "SELECT id,bot,rule,goal,filter,enabled,next,last,note,anchor,root FROM bot_plan WHERE ?1 IS NULL OR bot IN (SELECT id FROM bot_config WHERE workspace=?1) ORDER BY id DESC",
        )?;
        Ok(q.query_map([workspace], |r| {
            Ok(Plan {
                root: PathBuf::from(r.get::<_, String>(10)?),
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
    pub(super) fn jobs(&self) -> Result<Vec<Record>> {
        let mut q = self.db.prepare_cached(
            "WITH current AS (
                SELECT id FROM visible_bot_job WHERE state IN
                    ('launching','running','waiting','approval','queued','blocked','unassigned','planning')
                UNION SELECT j.id FROM current_project p CROSS JOIN bot_job j
                WHERE j.id IN (SELECT k.id FROM bot_job k WHERE k.root=p.root ORDER BY k.id DESC LIMIT 80)
            ), position AS (
                SELECT id,row_number() OVER(PARTITION BY bot ORDER BY ticket,id) pos
                FROM visible_bot_job WHERE state='queued'
            )
            SELECT j.id,coalesce(j.bot,0),coalesce(b.name,''),j.session,j.state,j.source,j.goal,j.detail,j.started,j.batch,
                   j.root,j.parent,coalesce(position.pos,0),
                   (SELECT group_concat(predecessor) FROM bot_dependency d WHERE d.job=j.id)
            FROM bot_job j LEFT JOIN bot_config b ON b.id=j.bot
            LEFT JOIN position ON position.id=j.id
            WHERE j.id IN (
                SELECT id FROM current UNION SELECT j.parent FROM bot_job j JOIN current c ON c.id=j.id
                UNION SELECT j.id FROM bot_job j JOIN visible_bot_job p ON j.parent=p.id WHERE p.state='planning'
            ) ORDER BY j.id DESC",
        )?;
        Ok(q.query_map([], |r| {
            Ok(Record {
                parent: r.get(11)?,
                root: PathBuf::from(r.get::<_, String>(10)?),
                position: r.get(12)?,
                dependencies: r
                    .get::<_, Option<String>>(13)?
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|s| s.parse().ok())
                    .collect(),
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
            "SELECT id,crew,goal,started FROM bot_batch WHERE crew IN (SELECT id FROM bot_crew WHERE workspace=(SELECT id FROM active_workspace)) ORDER BY id DESC LIMIT 40",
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
        let mut summaries=self.db.prepare_cached(
            "SELECT j.state,b.name,j.detail FROM bot_job j JOIN bot_config b ON b.id=j.bot WHERE j.batch=?1 ORDER BY j.id DESC"
        )?;
        for item in &mut items {
            let jobs = summaries
                .query_map([item.id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let done = jobs.iter().filter(|(state, _, _)| state == "done").count();
            item.pending = jobs
                .iter()
                .any(|(state, _, _)| Record::pending_state(state));
            let verdict = if item.pending {
                "协作中"
            } else if done == jobs.len() {
                "已收到全部结果"
            } else {
                "部分成员未完成，请核查"
            };
            let reports = jobs
                .iter()
                .map(|(state, name, detail)| {
                    format!(
                        "@{name} · {}",
                        if detail.is_empty() {
                            Record::state_label(state)
                        } else {
                            detail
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
        // All sections must describe the same workspace even if another
        // connection commits a switch in the middle of this snapshot.
        let tx = self.db.unchecked_transaction()?;
        let data = Data {
            bots: self.bots()?,
            crews: self.crews()?,
            plans: self.plans()?,
            jobs: self.jobs()?,
            batches: self.batches()?,
        };
        tx.commit()?;
        Ok(data)
    }
    pub(super) fn busy(&self, id: i64) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM bot_resume WHERE bot=?1) OR EXISTS(SELECT 1 FROM bot_job WHERE bot=?1 AND state IN ('launching','running','waiting','approval','planning','queued','blocked','unassigned'))",
            [id],
            |r| r.get(0),
        )?)
    }
}
