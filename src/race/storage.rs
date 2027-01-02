//! Durable race records and revision-bound scores. Command logs stay in memory.
use super::{Entry, Score, Summary};
use crate::{jobs, redaction::redact};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::PathBuf, time::Duration};

pub(super) fn schema(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS race(
        id INTEGER PRIMARY KEY AUTOINCREMENT, root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE, branch TEXT NOT NULL,
        base TEXT NOT NULL, winner INTEGER, outcome TEXT NOT NULL DEFAULT ''
    );
    CREATE INDEX IF NOT EXISTS races_by_project ON race(root,id DESC);
    CREATE TABLE IF NOT EXISTS race_entry(
        id INTEGER PRIMARY KEY AUTOINCREMENT, race INTEGER NOT NULL REFERENCES race(id) ON DELETE CASCADE,
        agent TEXT NOT NULL, path TEXT NOT NULL DEFAULT '', branch TEXT NOT NULL DEFAULT '',
        session INTEGER, state TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 0,
        removed INTEGER NOT NULL DEFAULT 0, revision TEXT, passed INTEGER, total INTEGER, ok INTEGER,
        UNIQUE (race,agent)
    );
    UPDATE race_entry SET active=0,state='已停止'
    WHERE active=1 AND session IS NOT NULL
        AND EXISTS (SELECT 1 FROM launches WHERE session=race_entry.session AND exit IS NOT NULL)
        AND NOT EXISTS (SELECT 1 FROM launches WHERE session=race_entry.session AND exit IS NULL);")?;
    Ok(())
}

fn summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        id: row.get(0)?,
        root: PathBuf::from(row.get::<_, String>(1)?),
        branch: row.get(2)?,
        base: row.get(3)?,
        winner: row.get(4)?,
        outcome: row.get(5)?,
    })
}
pub(super) fn get(db: &Connection, id: i64) -> Result<Summary> {
    Ok(db.query_row(
        "SELECT id,root,branch,base,winner,outcome FROM race WHERE id=?1",
        [id],
        summary,
    )?)
}
pub(super) fn entries(db: &Connection, race: i64) -> Result<Vec<Entry>> {
    let mut st = db.prepare(
        "SELECT id,agent,path,branch,session,state,active,removed
        FROM race_entry WHERE race=?1 ORDER BY id",
    )?;
    Ok(st
        .query_map([race], |r| {
            Ok(Entry {
                id: r.get(0)?,
                agent: r.get(1)?,
                path: PathBuf::from(r.get::<_, String>(2)?),
                branch: r.get(3)?,
                session: r.get(4)?,
                state: r.get(5)?,
                active: r.get(6)?,
                removed: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}
pub(super) fn recent(db: &Connection) -> Result<Vec<Summary>> {
    let mut st = db
        .prepare("SELECT r.id,r.root,r.branch,r.base,r.winner,r.outcome FROM current_project p JOIN race r ON r.root=p.root
        WHERE r.id IN (SELECT k.id FROM race k WHERE k.root=p.root ORDER BY k.id DESC LIMIT 64) ORDER BY r.id DESC")?;
    let rows = st
        .query_map([], summary)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(super) fn score_for(
    db: &Connection,
    entry: i64,
    revision: &str,
    detail: Option<&String>,
) -> Result<Option<Score>> {
    Ok(db
        .query_row(
            "SELECT passed,total,ok FROM race_entry WHERE id=?1 AND revision=?2",
            params![entry, revision],
            |row| {
                Ok(Score {
                    passed: row.get(0)?,
                    total: row.get(1)?,
                    ok: row.get(2)?,
                    detail: detail.cloned().unwrap_or_default(),
                })
            },
        )
        .optional()?)
}

pub(super) fn save_score(db: &Connection, entry: i64, revision: &str, score: &Score) -> Result<()> {
    db.execute(
        "UPDATE race_entry SET passed=?2,total=?3,ok=?4,revision=?5 WHERE id=?1",
        params![entry, score.passed, score.total, score.ok, revision],
    )?;
    Ok(())
}

pub(super) fn job(db: &Connection, id: i64, event: jobs::Event) -> Result<Option<i64>> {
    let (session, state, active) = match event {
        jobs::Event::ReplyRejected(_) => return Ok(None),
        jobs::Event::Started(session) => (Some(session), "运行中".to_owned(), Some(true)),
        jobs::Event::Failed(e) => (None, redact(&format!("失败 · {e}")), None),
        jobs::Event::Exited(code) => (None, format!("已退出 · {code}"), Some(false)),
        jobs::Event::Message(m) => match m.title.as_str() {
            "worker_done" => (None, "已交付".into(), None),
            "question" => (None, "等待答复".into(), None),
            _ => return Ok(None),
        },
    };
    db.execute(
        "UPDATE race_entry SET session=coalesce(?2,session),
        state=CASE WHEN state LIKE '失败%' AND ?4=0 THEN state ELSE ?3 END,
        active=coalesce(?4,session IS NOT NULL AND active) WHERE id=?1 AND removed=0",
        params![id, session, state, active],
    )?;
    Ok(Some(db.query_row(
        "SELECT race FROM race_entry WHERE id=?1",
        [id],
        |r| r.get(0),
    )?))
}
