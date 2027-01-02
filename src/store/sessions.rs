//! A session and its relationship to a parent or profile are written together.
use super::Store;
use crate::session::{Link, Metrics, Session};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

impl Store {
    /// Only the project coordinator has a persistent conversation. Its
    /// newest binding is authoritative, even if older settings are restored.
    pub(crate) fn project_chat(&self, bot: i64) -> Result<Option<(i64, bool)>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .0
            .query_row(
                "SELECT s.id, s.agent=b.agent AND d.profile=b.profile
             FROM session_bot sb JOIN bot_config b ON b.id=sb.bot
             JOIN session s ON sb.session=s.id AND b.root=s.root
             JOIN session_detail d ON s.id=d.session AND d.kind='bot'
             WHERE sb.bot=?1 AND b.root IS NOT NULL AND b.archived=0 ORDER BY sb.session DESC LIMIT 1",
                [bot],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub(crate) fn job_bot_id(
        &self,
        job: i64,
        root: &Path,
        agent: &str,
        profile: i64,
    ) -> Result<i64> {
        self.0
            .query_row(
                "SELECT b.id FROM bot_job j JOIN bot_config b ON b.id=j.bot
                 WHERE j.id=?1 AND j.state='launching' AND j.session IS NULL
                   AND j.root=?2 AND (b.root IS NULL OR b.root=j.root)
                   AND b.workspace=(SELECT workspace FROM project WHERE root=j.root)
                   AND b.agent=?3 AND b.profile=?4 AND b.archived=0",
                params![job, root.to_string_lossy(), agent, profile],
                |row| row.get(0),
            )
            .context("助手任务与当前项目、Agent 或账号不匹配")
    }

    pub(crate) fn session_bot_id(&self, session: i64) -> Result<i64> {
        self.0
            .query_row(
                "SELECT b.id FROM session s JOIN project p ON p.root=s.root
             JOIN session_detail d ON d.session=s.id
             JOIN session_bot sb ON sb.session=s.id
             JOIN bot_config b ON b.id=sb.bot AND b.workspace=p.workspace
             WHERE s.id=?1 AND d.kind='bot' AND b.archived=0
               AND (b.root IS NULL OR b.root=p.root)
               AND b.agent=s.agent AND b.profile=d.profile",
                [session],
                |row| row.get(0),
            )
            .context("无法验证此会话所属的助手")
    }

    pub fn create(&self, root: &Path, agent: &str, link: &Link) -> Result<i64> {
        self.insert_session(root, agent, link, None)
    }

    pub(crate) fn create_bot_session(
        &self,
        root: &Path,
        agent: &str,
        link: &Link,
        bot: i64,
    ) -> Result<i64> {
        self.insert_session(root, agent, link, Some(bot))
    }

    fn insert_session(
        &self,
        root: &Path,
        agent: &str,
        link: &Link,
        bot: Option<i64>,
    ) -> Result<i64> {
        ensure!(
            (link.kind == "bot") == bot.is_some(),
            "无法验证此会话所属的助手"
        );
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO session(root,agent) VALUES(?1,?2)",
            params![root.to_string_lossy(), agent],
        )?;
        let id = tx.last_insert_rowid();
        ensure!(self.has_profile(link.profile)?, "找不到此账号");
        tx.execute(
            "INSERT INTO session_detail(session,profile,parent,kind,chat)
             VALUES(?1,?2,?3,?4,?5)",
            params![id, link.profile, link.parent, link.kind, link.chat],
        )?;
        if let Some(bot) = bot {
            tx.execute(
                "INSERT INTO session_bot(session,bot) VALUES(?1,?2)",
                [id, bot],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn set_view(&self, id: i64, chat: bool) -> Result<()> {
        self.0.execute(
            "UPDATE session_detail SET chat=?2 WHERE session=?1",
            params![id, chat],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM session WHERE id=?1", [id])?;
        Ok(())
    }

    // Keep historical records when a preset is retired, but never offer
    // those sessions as launch targets on the desktop or companion.
    pub fn launchable_sessions(&self) -> Result<Vec<Session>> {
        let mut sessions = self.read_sessions(true)?;
        sessions.retain(|s| crate::agents::is_program(&s.agent));
        Ok(sessions)
    }

    pub fn sessions(&self) -> Result<Vec<Session>> {
        self.read_sessions(false)
    }

    fn read_sessions(&self, scoped: bool) -> Result<Vec<Session>> {
        let mut stmt = self.0.prepare(
            "SELECT id,root,agent,model,tokens,input,output,cache_read,cache_write,cost,
                    transcript_path,d.profile,d.parent,d.kind,d.chat,sb.bot
             FROM session JOIN session_detail d ON d.session=session.id
             LEFT JOIN session_bot sb ON sb.session=session.id
             WHERE NOT ?1 OR root IN (SELECT root FROM current_project) ORDER BY id",
        )?;
        Ok(stmt
            .query_map([scoped], |r| {
                Ok(Session {
                    id: r.get(0)?,
                    bot_id: r.get(15)?,
                    link: Link {
                        profile: r.get(11)?,
                        parent: r.get(12)?,
                        kind: r.get(13)?,
                        chat: r.get(14)?,
                    },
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
pub(super) fn write_metrics(db: &Connection, id: i64, m: &Metrics) -> Result<()> {
    db.execute(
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
