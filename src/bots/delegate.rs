//! Reuse a run or race's prepared worktree without creating a second PTY.
//! Original attempt IDs stay immutable and receive their own lifecycle events.
use super::{Desk, RunControl, clean, queue};
use crate::{
    engine::Command,
    jobs::{self, Event, Launch, Owner},
    race, runs,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, params};
use std::path::Path;

pub(crate) fn assistant_id(key: &str) -> Option<i64> {
    let body = key.strip_prefix("bot-")?;
    let id = body.parse::<i64>().ok()?;
    (id > 0 && id.to_string() == body).then_some(id)
}

pub(crate) fn route(root: &Path, launch: Launch) -> Command {
    if let Some(id) = assistant_id(&launch.agent) {
        Command::Bots(super::Request::Delegate(root.into(), id, launch))
    } else {
        Command::Launch(launch)
    }
}

impl Desk {
    pub(super) fn delegate(&self, project: &Path, id: i64, task: Launch) -> Result<()> {
        let (source, delegate, attempt) = match task.owner {
            Owner::Run(key) => ("任务编排", "run", key),
            Owner::Race(key) => ("方案对比", "race", key),
            Owner::Bot(_) => anyhow::bail!("不允许递归分配任务"),
        };
        let b = self.worker(id)?;
        ensure!(
            b.enabled && !b.is_project() && b.host.is_none(),
            "请选择工作区内已启用的本机助手"
        );
        let project_id = self.validate_root(project, b.workspace)?;
        ensure!(
            task.root != project && self.validate_root(&task.root, b.workspace)? == project_id,
            "任务工作树不属于该项目"
        );
        ensure!(
            !task.prompt.trim().is_empty()
                && task.prompt.len() <= 96 * 1024
                && !crate::redaction::sensitive(&task.prompt),
            "任务内容无效或包含凭据"
        );
        let t = self.db.unchecked_transaction()?;
        let job = queue::enqueue(&t, project, Some(id), &task.prompt, source, None, None)?;
        t.execute(
            "UPDATE bot_job SET tree=?1,delegate=?2,attempt=?3 WHERE id=?4",
            params![task.root.to_string_lossy(), delegate, attempt, job],
        )?;
        t.commit()?;
        self.pump()
    }

    pub(super) fn relay(&self, owner: Owner, event: Event) -> Result<()> {
        let cmd = match owner {
            Owner::Run(id) => Command::Runs(runs::Request::Job(id, event)),
            Owner::Race(id) => Command::Race(race::Request::Job(id, event)),
            Owner::Bot(_) => anyhow::bail!("不允许递归分配任务"),
        };
        self.tx
            .try_send(cmd)
            .map_err(|_| anyhow::anyhow!("主引擎不可用"))
    }

    pub(super) fn notify_source(&self, job: i64, event: &Event) -> Result<()> {
        if let Event::Message(m) = event
            && (m.role != "system"
                || !matches!(
                    m.title.as_str(),
                    "question" | "worker_done" | "heartbeat" | "bot_answered"
                ))
        {
            return Ok(());
        }
        let target = self
            .db
            .query_row(
                "SELECT delegate,attempt FROM bot_job WHERE id=?1 AND delegate IS NOT NULL",
                [job],
                |r| {
                    let kind: String = r.get(0)?;
                    let id = r.get(1)?;
                    Ok(if kind == "run" {
                        Owner::Run(id)
                    } else {
                        Owner::Race(id)
                    })
                },
            )
            .optional()?;
        if let Some(owner) = target {
            self.relay(owner, event.clone())?;
        }
        Ok(())
    }

    pub(super) fn delegate_answer(&self, reply: jobs::Reply) -> Result<()> {
        let Owner::Run(attempt) = reply.owner else {
            anyhow::bail!("任务编排来源不匹配")
        };
        let job = self
            .db
            .query_row(
                "SELECT id FROM visible_bot_job WHERE delegate='run' AND attempt=?1 AND session=?2",
                params![attempt, reply.session],
                |r| r.get(0),
            )
            .context("此任务已结束")?;
        if let Err(error) = self.reply(job, &reply.text) {
            self.relay(
                reply.owner,
                Event::ReplyRejected(clean(&reply.question, 1000)),
            )?;
            return Err(error);
        }
        Ok(())
    }

    /// The run scheduler owns approvals and cancellation. Only its queued
    /// attempts are paused or cancelled. Active terminals keep their slots.
    pub(super) fn run_control(&self, attempts: &[i64], control: RunControl) -> Result<()> {
        let t = self.db.unchecked_transaction()?;
        for &attempt in attempts {
            match &control {
                RunControl::Pause => t.execute(
                    "UPDATE bot_job SET state='blocked' WHERE delegate='run' AND attempt=?1 AND state='queued'",
                    [attempt],
                )?,
                RunControl::Resume => t.execute(
                    "UPDATE bot_job SET state='queued' WHERE delegate='run' AND attempt=?1 AND state='blocked'",
                    [attempt],
                )?,
                RunControl::Cancel => t.execute(
                    "UPDATE bot_job SET state='cancelled' WHERE delegate='run' AND attempt=?1 AND state IN ('blocked','queued')",
                    [attempt],
                )?,
                RunControl::Complete(text) => t.execute(
                    "UPDATE bot_job SET state='done',detail=?2 WHERE delegate='run' AND attempt=?1 AND state='running'",
                    params![attempt,clean(text,1200)],
                )?,
            };
        }
        t.commit()?;
        self.pump()
    }
}
