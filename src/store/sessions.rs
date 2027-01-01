//! A session and its relationship to a parent or profile are written together.
use super::Store;
use crate::session::{Link, Metrics, Session};
use anyhow::Result;
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

impl Store {
    pub fn create(&self, root: &Path, agent: &str, link: &Link) -> Result<i64> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO session(root,agent) VALUES(?1,?2)",
            params![root.to_string_lossy(), agent],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO session_detail(session,profile,parent,kind,chat)
             VALUES(?1,?2,?3,?4,?5)",
            params![id, link.profile, link.parent, link.kind, link.chat],
        )?;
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
        let mut sessions = self.sessions()?;
        sessions.retain(|s| crate::agents::is_program(&s.agent));
        Ok(sessions)
    }

    pub fn sessions(&self) -> Result<Vec<Session>> {
        let mut stmt = self.0.prepare(
            "SELECT id,root,agent,model,tokens,input,output,cache_read,cache_write,cost,
                    transcript_path,d.profile,d.parent,d.kind,d.chat
             FROM session JOIN session_detail d ON d.session=session.id
             ORDER BY id",
        )?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Session {
                    id: r.get(0)?,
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
