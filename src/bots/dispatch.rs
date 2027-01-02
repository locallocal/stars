//! Prepare bot jobs, dispatch committed batches and process engine callbacks.
use super::{Desk, Record, clean, prompt};
use crate::{
    engine::Command,
    jobs::{self, Owner},
};
use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, params};

impl Desk {
    pub(super) fn group(&self, id: i64, text: &str, root: &std::path::Path) -> Result<String> {
        let crew = self
            .crews()?
            .into_iter()
            .find(|c| c.id == id)
            .context("未找到助手群组")?;
        let text = prompt(text)?;
        let (targets, rest) = crew.targets(&self.bots()?, &text)?;
        self.launch(
            targets,
            rest,
            &format!("Crew · {}", crew.name),
            Some(id),
            None,
            root,
        )
    }
    pub(super) fn job_event(&self, job: i64, event: jobs::Event) -> Result<bool> {
        if let jobs::Event::Message(m) = &event
            && m.role != "approval"
            && m.role != "system"
        {
            return Ok(false);
        }
        let state: Option<(String, bool)> = self
            .db
            .query_row(
                "SELECT state,cancelled FROM bot_job WHERE id=?1",
                [job],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        self.notify_source(job, &event)?;
        let Some((state, cancelled)) = state else {
            return Ok(false);
        };
        let current = state.as_str();
        if !Record::active_state(current) {
            return Ok(false);
        }
        if cancelled {
            return match event {
                jobs::Event::Exited(_) | jobs::Event::Failed(_) => {
                    self.transition(job, current, "cancelled", "")
                }
                _ => Ok(false),
            };
        }
        let (state, detail) = match event {
            jobs::Event::Started(session) if current == "launching" => {
                self.db.execute(
                    "UPDATE bot_job SET session=?1,state='running' WHERE id=?2",
                    params![session, job],
                )?;
                return Ok(true);
            }
            jobs::Event::ReplyRejected(question) if current == "running" => ("waiting", question),
            jobs::Event::ReplyRejected(question) if current == "approval" => {
                self.db.execute(
                    "INSERT OR IGNORE INTO bot_question(job,text) VALUES(?1,?2)",
                    params![job, question],
                )?;
                return Ok(false);
            }
            jobs::Event::Failed(e) => ("failed", clean(&e, 500)),
            jobs::Event::Exited(code) => {
                if code == 0 {
                    ("closed", "进程已退出，未提交工作结论".into())
                } else {
                    ("failed", format!("进程已退出 · {code}"))
                }
            }
            jobs::Event::Message(m) if m.role == "approval" => ("approval", clean(&m.text, 1000)),
            jobs::Event::Message(m) if m.role == "system" => {
                return self.system_event(job, current, &m.title, &m.text);
            }
            _ => return Ok(false),
        };
        self.transition(job, current, state, &detail)
    }

    fn system_event(&self, job: i64, current: &str, title: &str, text: &str) -> Result<bool> {
        let (state, detail) = match title {
            "waiting_user" | "decision" | "approval" | "permission" => {
                ("approval", clean(text, 1000))
            }
            // A native confirmation can arrive while the worker is waiting
            // for an answer. Preserve that answer target across both orders.
            "question" => {
                let question = clean(text, 1000);
                if current == "approval" {
                    self.db.execute(
                        "INSERT OR REPLACE INTO bot_question(job,text) VALUES(?1,?2)",
                        params![job, question],
                    )?;
                    return Ok(false);
                }
                ("waiting", question)
            }
            "approval_resolved" if current == "approval" => {
                let question = self
                    .db
                    .query_row("SELECT text FROM bot_question WHERE job=?1", [job], |r| {
                        r.get::<_, String>(0)
                    })
                    .optional()?;
                match question {
                    Some(text) => ("waiting", text),
                    None => ("running", "已完成原生确认，等待执行结果".into()),
                }
            }
            "heartbeat" if current == "running" => ("running", clean(text, 500)),
            "worker_done" if text.trim_start().starts_with("STARS_PLAN ") => {
                match self.split(job, text.trim_start().trim_start_matches("STARS_PLAN ")) {
                    Ok(()) => {
                        self.pump()?;
                        return Ok(true);
                    }
                    Err(e) => ("failed", clean(&format!("{e:#}"), 500)),
                }
            }
            "worker_done" => {
                let tree: Option<String> = self.db.query_row(
                    "SELECT CASE WHEN isolate IS NOT NULL THEN tree END FROM bot_job WHERE id=?1",
                    [job],
                    |r| r.get(0),
                )?;
                let summary = clean(text, 4096);
                (
                    "done",
                    if let Some(tree) = tree {
                        format!("{tree}\n{summary}")
                    } else {
                        summary
                    },
                )
            }
            _ => return Ok(false),
        };
        self.transition(job, current, state, &detail)
    }

    fn transition(&self, job: i64, current: &str, state: &str, detail: &str) -> Result<bool> {
        let t = self.db.unchecked_transaction()?;
        if state == "approval" && current == "waiting" {
            t.execute(
                "INSERT OR REPLACE INTO bot_question(job,text) SELECT id,detail FROM bot_job WHERE id=?1",
                [job],
            )?;
        }
        if current == "approval" && state != "approval" {
            t.execute("DELETE FROM bot_question WHERE job=?1", [job])?;
        }
        let changed = t.execute(
            "UPDATE bot_job SET state=?1,detail=?2 WHERE id=?3",
            params![state, detail, job],
        )? > 0;
        t.commit()?;
        if !Record::active_state(state) {
            self.pump()?;
        }
        Ok(changed)
    }
    pub(super) fn reply(&self, id: i64, text: &str) -> Result<String> {
        let text = prompt(text)?;
        let tx = self.db.unchecked_transaction()?;
        let (session,question) = tx.query_row(
            "SELECT session,detail FROM visible_bot_job WHERE id=?1 AND state='waiting' AND session IS NOT NULL",
            [id],
            |r| Ok((r.get(0)?,r.get(1)?)),
        ).context("此请求已处理或会话已退出")?;
        tx.execute(
            "UPDATE bot_job SET state='running',detail='已提交回复，等待执行结果' WHERE id=?1",
            [id],
        )?;
        self.tx
            .try_send(Command::Reply(jobs::Reply {
                owner: Owner::Bot(id),
                session,
                question,
                text,
            }))
            .map_err(|_| anyhow::anyhow!("引擎繁忙，请重试"))?;
        tx.commit()?;
        self.notify_source(
            id,
            &jobs::Event::Message(crate::session::Message {
                role: "system".into(),
                title: "bot_answered".into(),
                ..Default::default()
            }),
        )?;
        Ok(format!("回复已提交至会话 #{session}"))
    }
}
