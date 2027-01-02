//! State transitions are synchronous. Only the scheduler performs I/O.
use super::{Control, Decision, Mode, PLAN, Run, Signal, Stage, Task, now, safe};
use crate::jobs;
use anyhow::{Context, Result, ensure};

impl Task {
    pub fn coordinator(&self) -> bool {
        self.spec.id == PLAN
    }
    pub fn pending(&self) -> bool {
        matches!(self.stage, Stage::Gate | Stage::Question | Stage::Rejected)
    }
    pub fn active(&self) -> bool {
        matches!(
            self.stage,
            Stage::Starting | Stage::Running | Stage::Question
        )
    }

    fn heartbeat(&mut self, text: &str) {
        let value = serde_json::from_str::<serde_json::Value>(text).ok();
        let pct = value
            .as_ref()
            .and_then(|v| v["progress"].as_u64())
            .or_else(|| {
                text.split_whitespace()
                    .next()?
                    .trim_end_matches('%')
                    .parse()
                    .ok()
            });
        if let Some(pct) = pct {
            self.percent = pct.min(99) as u8;
        }
        self.note = safe(text, 512);
    }
}

impl Run {
    pub fn terminal(&self) -> bool {
        matches!(self.mode, Mode::Cancelled | Mode::Completed)
    }
    pub fn blocked(&self) -> bool {
        self.tasks
            .iter()
            .any(|t| t.pending() || matches!(t.stage, Stage::Interrupted | Stage::Failed))
    }
    pub fn task(&self, k: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.spec.id == k)
    }
    pub(super) fn index(&self, k: &str) -> Result<usize> {
        self.tasks
            .iter()
            .position(|t| t.spec.id == k)
            .context("找不到任务")
    }
    pub(super) fn record(&mut self, i: usize, kind: &str, body: &str) {
        self.updated = now();
        self.tasks[i].updated = self.updated;
        let event = Signal {
            time: self.updated,
            task: self.tasks[i].spec.id.clone(),
            kind: kind.into(),
            body: safe(body, 768),
        };
        if self.inbox.len() >= 96 {
            self.inbox.remove(0);
        }
        self.inbox.push(event);
    }
    pub(super) fn recover(&mut self) {
        if self.terminal() {
            return;
        }
        self.mode = Mode::Recovery;
        for t in &mut self.tasks {
            if matches!(t.stage, Stage::Running | Stage::Starting) {
                t.stage = Stage::Interrupted;
            }
            t.job = None;
            if t.stage != Stage::Done {
                t.session = None;
            }
        }
    }
    /// Gate the entire ready frontier before dispatching any member of it.
    /// An already active worker keeps its terminal; pausing never kills a PTY.
    pub(super) fn next(&mut self) -> Option<usize> {
        if self.mode != Mode::Live || self.blocked() {
            return None;
        }
        if self.tasks.iter().all(|t| t.stage == Stage::Done) {
            self.mode = Mode::Completed;
            self.updated = now();
            return None;
        }
        let ready: Vec<_> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t.stage == Stage::Queued
                    && t.spec
                        .after
                        .iter()
                        .all(|k| self.task(k).is_some_and(|d| d.stage == Stage::Done))
            })
            .map(|(i, _)| i)
            .collect();
        for &i in &ready {
            if !self.tasks[i].approved
                && let Some(reason) = self.tasks[i].spec.gate.clone()
            {
                self.tasks[i].stage = Stage::Gate;
                self.tasks[i].note = reason.clone();
                self.record(i, "gate", &reason);
            }
        }
        if self.blocked() || self.tasks.iter().filter(|t| t.active()).count() >= self.parallel {
            return None;
        }
        ready.first().copied()
    }

    fn done(&mut self, i: usize, summary: &str) -> Result<()> {
        let t = &mut self.tasks[i];
        ensure!(
            t.stage == Stage::Running && !t.coordinator(),
            "仅运行中的执行 Agent 可报告完成"
        );
        t.stage = Stage::Done;
        t.percent = 100;
        t.note = safe(summary, 1200);
        self.record(i, "worker_done", summary);
        Ok(())
    }

    /// Prepare a follow-up for the original task and session. The scheduler
    /// rolls the decision back if the command queue refuses the reply.
    pub(super) fn control(&mut self, c: Control) -> Result<Option<jobs::Reply>> {
        ensure!(!self.terminal(), "编排已结束");
        self.updated = now();
        match c {
            Control::Plan(json) => self.plan(&json)?,
            Control::Pause => {
                ensure!(self.mode == Mode::Live, "当前未运行");
                self.mode = Mode::Paused;
            }
            Control::Resume => {
                ensure!(
                    matches!(self.mode, Mode::Paused | Mode::Recovery),
                    "当前无需恢复"
                );
                for t in &mut self.tasks {
                    if t.stage == Stage::Interrupted {
                        t.stage = Stage::Queued;
                    }
                }
                self.mode = Mode::Live;
            }
            Control::Cancel => self.mode = Mode::Cancelled,
            Control::Retry(k) => {
                let i = self.index(&k)?;
                let t = &mut self.tasks[i];
                ensure!(
                    matches!(t.stage, Stage::Failed | Stage::Interrupted),
                    "仅失败或中断的任务可以重试"
                );
                ensure!(t.session.is_none(), "旧终端仍在运行，请先检查并关闭旧会话");
                t.stage = Stage::Queued;
                t.note.clear();
                t.percent = 0;
                t.job = None;
                self.record(i, "retry", "重试，保留已有工作树");
            }
            Control::Complete(k, summary) => {
                let i = self.index(&k)?;
                self.done(i, &summary)?;
            }
            Control::Decision(k, choice, body) => return self.decide(&k, choice, &body),
        }
        Ok(None)
    }

    fn decide(&mut self, key: &str, choice: Decision, body: &str) -> Result<Option<jobs::Reply>> {
        let i = self.index(key)?;
        let t = &mut self.tasks[i];
        ensure!(t.pending(), "任务没有待审批或待答复的请求");
        let body = safe(body, 1500);
        match choice {
            Decision::Reject => {
                t.stage = Stage::Rejected;
                t.approved = false;
                self.record(i, "rejected", &body);
            }
            Decision::Revise => {
                ensure!(!body.is_empty(), "请填写补充指示");
                t.instructions = body.clone();
                if t.stage == Stage::Rejected {
                    t.stage = if t.session.is_some() {
                        Stage::Question
                    } else {
                        Stage::Gate
                    };
                }
                self.record(i, "revision", &body);
            }
            Decision::Approve => {
                if !body.is_empty() {
                    t.instructions = body;
                }
                let target = match t.session {
                    Some(session) => Some((
                        session,
                        jobs::Owner::Run(t.job.context("已失去任务会话绑定")?),
                    )),
                    None => None,
                };
                t.approved = true;
                let question = std::mem::take(&mut t.note);
                t.stage = if target.is_some() {
                    Stage::Running
                } else {
                    Stage::Queued
                };
                let answer = if t.instructions.is_empty() {
                    "已批准本次请求，按已确认的范围继续。".to_string()
                } else {
                    t.instructions.clone()
                };
                self.record(i, "approved", &answer);
                return Ok(target.map(|(session, owner)| jobs::Reply {
                    session,
                    owner,
                    question,
                    text: format!("【Stars 人工决策】{answer}"),
                }));
            }
        }
        Ok(None)
    }

    pub(super) fn job(&mut self, i: usize, ev: jobs::Event) -> Result<()> {
        use jobs::Event::*;
        if self.terminal() {
            return Ok(());
        }
        let t = &mut self.tasks[i];
        if t.stage == Stage::Done {
            return Ok(());
        }
        match ev {
            Started(id) if t.stage == Stage::Starting => {
                t.stage = Stage::Running;
                t.session = Some(id);
                self.record(i, "started", &format!("已启动会话 #{id}"));
            }
            ReplyRejected(question) if t.stage == Stage::Running && t.session.is_some() => {
                t.stage = Stage::Question;
                t.approved = false;
                t.note = safe(&question, 768);
                self.record(i, "reply_rejected", "未能投递，请检查会话后重试");
            }
            Failed(reason) => {
                if !t.pending() {
                    t.stage = Stage::Failed;
                    t.note = safe(&reason, 500);
                }
                self.record(i, "failed", &reason);
            }
            Exited(code) => {
                t.session = None;
                if !t.pending() && t.stage != Stage::Failed {
                    t.stage = Stage::Failed;
                    t.note = format!("会话已退出（{code}），未收到完成报告");
                }
                self.record(i, "exited", &format!("进程退出 · {code}"));
            }
            Message(m)
                if t.stage == Stage::Question
                    && m.role == "system"
                    && m.title == "bot_answered"
                    && crate::bots::assistant_id(&t.spec.agent).is_some() =>
            {
                t.stage = Stage::Running;
                self.record(i, "answered", "已提交回复");
            }
            Message(m) if t.stage == Stage::Running && m.role == "system" => match m.title.as_str()
            {
                "worker_done" => self.done(i, &m.text)?,
                "heartbeat" => {
                    t.heartbeat(&m.text);
                    self.record(i, "heartbeat", &m.text);
                }
                "question" => {
                    t.stage = Stage::Question;
                    t.approved = false;
                    t.instructions.clear();
                    t.note = safe(&m.text, 768);
                    self.record(i, "question", &m.text);
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}
