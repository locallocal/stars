//! Prompt preparation, delivery receipts and worker feedback. Only a PTY
//! receipt commits pending notes. A manual keystroke cancels a queued prompt.
use super::{Core, Update};
use crate::{agents::is_agent, jobs, notes, remote, session::Message};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};

pub(super) const MAX_PROMPT_BYTES: usize = 128 * 1024;

pub(super) struct Delivery {
    pub(super) notes: Option<notes::Request>,
}

pub(super) struct Initial {
    pub(super) at: Instant,
    deadline: Instant,
    text: String,
}

impl Initial {
    fn new(prompt: &str, now: Instant) -> Self {
        let text = prompt
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        Self {
            at: now + Duration::from_millis(850),
            deadline: now + Duration::from_secs(12),
            text,
        }
    }

    // Give a newly started CLI time to switch out of canonical input mode.
    // On deadline, release the prompt for a single checked delivery attempt.
    fn ready(&mut self, now: Instant, line_too_long: impl FnOnce(usize) -> bool) -> bool {
        if now < self.at {
            return false;
        }
        if now < self.deadline && line_too_long(self.text.len() + 1) {
            self.at = now + Duration::from_millis(200);
            return false;
        }
        true
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Running,
    Question,
    Approval,
    Done,
}
#[derive(Default)]
pub(super) struct Worker {
    stage: Stage,
    pub(super) summary: String,
}

impl Worker {
    pub(super) fn waiting(&self) -> bool {
        matches!(self.stage, Stage::Question | Stage::Approval)
    }
    pub(super) fn approval(&self) -> bool {
        matches!(self.stage, Stage::Approval)
    }
    pub(super) fn done(&self) -> bool {
        matches!(self.stage, Stage::Done)
    }
    fn observe(&mut self, msg: &Message) {
        // A native approval still requires input, but can no longer be
        // accepted from a mobile client.
        if msg.role == "approval" && self.approval() {
            self.stage = Stage::Question;
            return;
        }
        self.stage = match (msg.role.as_str(), msg.title.as_str()) {
            ("system", "question") => Stage::Question,
            ("system", "waiting_user") => Stage::Approval,
            ("system", "worker_done") => Stage::Done,
            ("system", "heartbeat") if !self.waiting() => Stage::Running,
            _ => return,
        };
        self.summary = remote::summary(&msg.text);
    }
}

impl Core {
    pub(super) fn hook(&mut self, id: i64, generation: u64, turn: Option<i64>, msg: Message) {
        let Some(live) = self
            .live
            .get_mut(&id)
            .filter(|live| live.generation == generation)
        else {
            return;
        };
        // A coordinator keeps its PTY generation across multiple tickets.
        // Never route a late report to the next turn or reopen a closed turn.
        if live.coordinator
            && live.owner.is_some()
            && matches!(msg.role.as_str(), "system" | "approval")
            && (live.initial.is_some() || live.worker.done() || turn.map(jobs::Owner) != live.owner)
        {
            return;
        }
        if let Some(owner) = live.owner {
            self.services
                .event(owner, jobs::Event::Message(msg.clone()));
        }
        live.worker.observe(&msg);
        self.send(Update::Hook(id, msg));
    }

    pub(super) fn queue_prompt(&mut self, id: i64, prompt: String) {
        if let Some(live) = self.live.get_mut(&id) {
            live.initial = Some(Initial::new(&prompt, Instant::now()));
        }
    }

    pub(super) fn flush_initial(&mut self) {
        let now = Instant::now();
        let ready: Vec<_> = self
            .live
            .iter_mut()
            .filter_map(|(&id, live)| {
                let initial = live
                    .initial
                    .take_if(|p| p.ready(now, |len| live.pty.line_too_long(len)))?;
                Some((id, live.owner, initial.text))
            })
            .collect();
        for (id, owner, text) in ready {
            if let Err(e) = self.deliver(id, text, None) {
                if let Some(owner) = owner {
                    self.services
                        .event(owner, jobs::Event::Failed(e.to_string()));
                }
                self.error(e.to_string());
            }
        }
    }

    pub(super) fn reply_to_job(&mut self, reply: jobs::Reply) -> Result<()> {
        let jobs::Reply {
            session,
            owner,
            text,
            question,
        } = reply;
        // Never send a stale response to a session that has since been restarted.
        let result = match self.live.get(&session) {
            Some(live)
                if live.owner == Some(owner)
                    && !live.worker.approval()
                    && live.approval().is_none() =>
            {
                self.deliver(session, text, None)
            }
            Some(live) if live.owner == Some(owner) => {
                Err(anyhow::anyhow!("请先处理终端中的原生确认"))
            }
            _ => Err(anyhow::anyhow!("回复对应的任务会话已结束")),
        };
        if result.is_err() {
            self.services
                .event(owner, jobs::Event::ReplyRejected(question));
        }
        result
    }

    pub(super) fn deliver(
        &mut self,
        id: i64,
        text: String,
        notes: Option<notes::Request>,
    ) -> Result<()> {
        let l = self
            .live
            .get_mut(&id)
            .ok_or_else(|| anyhow::anyhow!("会话未运行，草稿已保留"))?;
        ensure!(is_agent(&l.agent), "不能将反馈发送到 Shell");
        ensure!(!l.remote, "请在目标终端核对当前连接并直接输入");
        ensure!(l.approval().is_none(), "请在原生终端核对安全提示");
        ensure!(l.initial.is_none(), "任务正在准备中，请等待首次投递");
        ensure!(
            !text.trim().is_empty()
                && text.len() <= MAX_PROMPT_BYTES
                && !text.chars().any(|c| c.is_control() && c != '\n'),
            "草稿含控制字符或超过 128 KiB"
        );
        let bytes = l.vt.prompt(&text)?;
        ensure!(l.outbox.is_none(), "上一条还在发送");
        ensure!(
            notes.as_ref().is_none_or(|r| r.root() == l.root),
            "批注工作区不一致"
        );
        l.pty.deliver(bytes, text)?;
        l.worker = Worker::default();
        l.outbox = Some(Delivery { notes });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_prompt_defers_long_lines_until_raw_mode_or_deadline() {
        let now = Instant::now();
        let mut prompt = Initial::new("中文\tA\r\nB\x1b", now);
        assert_eq!(prompt.text, "中文 A\nB");
        assert!(!prompt.ready(now, |_| panic!("checked PTY too soon")));
        let first = prompt.at;
        assert!(!prompt.ready(first, |bytes| {
            assert_eq!(bytes, "中文 A\nB".len() + 1);
            true
        }));
        assert!(prompt.at > first);
        assert!(!prompt.ready(first, |_| panic!("retry too soon")));
        assert!(prompt.ready(prompt.at, |_| false));
        let mut blocked = Initial::new("still canonical", now);
        assert!(blocked.ready(blocked.deadline, |_| panic!("must stop retrying")));
    }

    #[test]
    fn heartbeat_preserves_decision_and_native_approval_blocks_delegation() {
        let mut worker = Worker::default();
        let hook = |title: &str| Message {
            role: "system".into(),
            title: title.into(),
            text: title.into(),
            ..Default::default()
        };
        worker.observe(&hook("waiting_user"));
        worker.observe(&hook("heartbeat"));
        assert!(worker.waiting() && worker.approval());
        assert_eq!(worker.summary, "waiting_user");
        worker.observe(&Message {
            role: "approval".into(),
            ..Default::default()
        });
        assert!(worker.waiting() && !worker.approval());
        worker.observe(&hook("worker_done"));
        assert!(worker.done() && !worker.waiting());
        worker.observe(&hook("heartbeat"));
        assert!(!worker.done());
    }
}
