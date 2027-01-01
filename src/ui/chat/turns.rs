//! Keep the native log intact for handoffs. Only the conversation and the
//! inactive pane preview use this projection, rebuilt on feed updates.
use super::*;
use crate::session::Phase;

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Native,
    Pending,
    Hook,
}

pub(super) struct Entry {
    pub id: usize,
    pub msg: Message,
    source: Source,
}

impl Entry {
    fn acknowledges(&self, text: &str) -> bool {
        self.source == Source::Pending
            && (self.msg.text.split_whitespace().eq(text.split_whitespace())
                || self.msg.text.len() > text.len()
                    && crate::transcript::prompt_preview(&self.msg.text) == text)
    }

    // Tool results and streamed text replace their earlier versions in place.
    fn continues(&self, new: &Message) -> bool {
        let old = &self.msg;
        if old.role == "approval" && new.title == "审批记录" {
            return old.text == new.text;
        }
        old.role == new.role
            && old.turn_start == new.turn_start
            && (old.text == new.text
                || matches!(old.role.as_str(), "assistant" | "tool" | "diff")
                    && new.title.starts_with(&old.title)
                    && new.text.starts_with(&old.text))
    }
}

// Repeated prompts are common. Prefer the longest matching suffix when
// the backend rotates its bounded window, preserving disclosure state.
fn alignment(old: &[Entry], incoming: &[Message]) -> usize {
    let Some(first) = incoming.first() else {
        return old.len();
    };
    let mut best = (0, old.len());
    for (start, entry) in old.iter().enumerate() {
        if best.0 >= incoming.len().min(old.len() - start) {
            break;
        }
        if entry.continues(first) {
            let count = old[start..]
                .iter()
                .zip(incoming)
                .take_while(|(old, new)| old.continues(new))
                .count();
            if count > best.0 {
                best = (count, start);
            }
        }
    }
    best.1
}

#[derive(Default)]
pub(super) struct Turn {
    pub id: usize,
    pub prompt: Option<usize>,
    pub answer: Vec<usize>,
    pub steps: Vec<usize>,
    pub approvals: Vec<usize>,
    pub error: Option<usize>,
    pub result: Option<usize>,
}

pub(super) fn needs_confirmation(m: &Message) -> bool {
    m.role == "approval"
        || m.role == "system"
            && matches!(
                m.title.as_str(),
                "question" | "waiting_user" | "approval" | "permission" | "decision"
            )
}

impl Turn {
    fn project(entries: &[Entry], start: usize, end: usize) -> Self {
        let prompt = (entries[start].msg.role == "user").then_some(start);
        let first = start + usize::from(prompt.is_some());
        let mut turn = Self {
            id: entries[start].id,
            prompt,
            ..Self::default()
        };
        // Untagged prose before a tool invocation is generally a progress
        // update. Keep all trailing answer paragraphs, including around diffs.
        let last_tool = (first..end).rfind(|&i| {
            let msg = &entries[i].msg;
            msg.role == "tool" || msg.role == "diff" && msg.output_start.is_some()
        });
        let final_answer = (first..end).find(|&i| entries[i].msg.phase == Some(Phase::Final));
        for (i, entry) in entries.iter().enumerate().take(end).skip(first) {
            let m = &entry.msg;
            if needs_confirmation(m) && (end == entries.len() || entry.source == Source::Native) {
                turn.approvals.push(i);
            } else if !m.failed
                && (m.role == "assistant"
                    && match m.phase {
                        Some(Phase::Final) => true,
                        Some(Phase::Progress) => false,
                        None => {
                            last_tool.is_none_or(|tool| i > tool)
                                && final_answer.is_none_or(|final_i| i > final_i)
                        }
                    }
                    || m.role == "system" && m.title == "worker_done")
            {
                turn.answer.push(i);
            } else {
                if m.failed {
                    turn.error = Some(i);
                }
                if turn.result.is_none() || matches!(m.role.as_str(), "tool" | "diff" | "assistant")
                {
                    turn.result = Some(i);
                }
                turn.steps.push(i);
            }
        }
        turn
    }

    pub fn standalone(&self) -> bool {
        self.steps.len() == 1 && self.answer.is_empty() && self.approvals.is_empty()
    }

    pub fn preview(&self) -> Option<usize> {
        self.approvals
            .last()
            .copied()
            .or_else(|| self.answer.last().copied())
            .or(self.result)
    }
}

impl Feed {
    fn entry(&mut self, msg: Message, source: Source) -> Entry {
        let id = self.next_id;
        self.next_id += 1;
        Entry { id, msg, source }
    }

    fn project(&mut self, new_errors: &[usize]) {
        self.turns.clear();
        let mut start = 0;
        while start < self.entries.len() {
            let end = (start + 1..self.entries.len())
                .find(|&i| {
                    let m = &self.entries[i].msg;
                    // With no native prompt echo, local hooks may have already
                    // arrived between the submitted prompt and this marker.
                    m.role == "user"
                        || m.turn_start
                            && !(self.entries[start].msg.role == "user"
                                && self.entries[start + 1..i]
                                    .iter()
                                    .all(|e| e.source == Source::Hook))
                })
                .unwrap_or(self.entries.len());
            let turn = Turn::project(&self.entries, start, end);
            if let Some(i) = turn.error
                && new_errors.contains(&self.entries[i].id)
            {
                self.details.remove(&turn.id);
            }
            self.turns.push(turn);
            start = end;
        }
        self.has_transcript = self.entries.iter().any(|e| {
            e.source == Source::Native && e.msg.role != "user" || e.msg.title == "worker_done"
        });
        if self.has_transcript {
            self.terminal.get_mut().take();
        }
        let live: HashSet<_> = self.entries.iter().map(|e| e.id).collect();
        self.expanded.retain(|id, _| live.contains(id));
        self.details.retain(|id, _| live.contains(id));
        self.body.retain(|id| live.contains(&id));
    }

    pub(in crate::ui) fn receive(&mut self, messages: Vec<Message>) {
        self.follow();
        // Native snapshots contain neither outstanding prompts nor hooks.
        // Keep those at their arrival positions, even as the log drops a prefix.
        let mut native = Vec::with_capacity(self.entries.len());
        let mut local = Vec::new();
        for entry in self.entries.drain(..) {
            if entry.source == Source::Native {
                native.push(entry);
            } else {
                local.push((native.len(), entry));
            }
        }
        let dropped = alignment(&native, &messages);
        let old = &native[dropped..];
        if old.is_empty() && local.is_empty() {
            self.next_id = 0;
            self.expanded.clear();
            self.details.clear();
            self.body = Default::default();
        }
        let mut incoming = Vec::with_capacity(messages.len());
        let mut new_errors = Vec::new();
        for (i, msg) in messages.into_iter().enumerate() {
            let prev = old.get(i).filter(|e| e.continues(&msg));
            let ack = if prev.is_none() && msg.role == "user" {
                local
                    .iter()
                    .position(|(pos, e)| *pos <= i + dropped && e.acknowledges(&msg.text))
            } else {
                None
            };
            let id = prev.map(|e| e.id).or_else(|| {
                ack.map(|index| {
                    let (_, prompt) = local.remove(index);
                    // Hooks sent after this prompt belong after its native echo.
                    for (pos, _) in &mut local[index..] {
                        *pos = (*pos).max(i + dropped + 1);
                    }
                    prompt.id
                })
            });
            let entry = if let Some(id) = id {
                Entry {
                    id,
                    msg,
                    source: Source::Native,
                }
            } else {
                self.entry(msg, Source::Native)
            };
            if entry.msg.failed && prev.is_none_or(|e| !e.msg.failed) {
                new_errors.push(entry.id);
                self.expanded.entry(entry.id).or_default();
            }
            incoming.push(entry);
        }
        // A later queued prompt must not swallow a delayed answer for an
        // earlier one. Only logs that echo prompts need to wait for the echo.
        if let Some(index) = local.iter().position(|(_, e)| e.source == Source::Pending)
            && incoming.iter().any(|e| e.msg.role == "user")
        {
            let pos = local[index].0.saturating_sub(dropped);
            let anchor = incoming
                .iter()
                .enumerate()
                .skip(pos)
                .find(|(_, e)| e.msg.turn_start)
                .map_or(incoming.len(), |(i, _)| i);
            for (pos, _) in &mut local[index..] {
                *pos = (*pos).max(dropped + anchor);
            }
        }
        let mut local = local
            .into_iter()
            .filter(|(pos, _)| *pos >= dropped)
            .peekable();
        for (i, entry) in incoming.into_iter().enumerate() {
            while local.peek().is_some_and(|(pos, _)| *pos <= i + dropped) {
                self.entries.extend(local.next().map(|(_, e)| e));
            }
            self.entries.push(entry);
        }
        self.entries.extend(local.map(|(_, e)| e));
        self.project(&new_errors);
    }

    fn append(&mut self, m: Message, source: Source, limit: usize) {
        if self.entries.iter().filter(|e| e.source == source).count() >= limit
            && let Some(i) = self.entries.iter().position(|e| e.source == source)
        {
            self.entries.remove(i);
        }
        let entry = self.entry(m, source);
        let failed = entry.msg.failed.then_some(entry.id);
        if let Some(id) = failed {
            self.expanded.entry(id).or_default();
        }
        self.entries.push(entry);
        self.project(failed.as_slice());
    }

    pub(in crate::ui) fn add_prompt(&mut self, text: String) {
        self.append(
            Message {
                role: "user".into(),
                text: redact(&text),
                ..Default::default()
            },
            Source::Pending,
            48,
        );
        self.scroll.scroll_to_bottom();
    }

    pub(in crate::ui) fn hook(&mut self, m: Message) {
        self.follow();
        if m.title == "heartbeat"
            && let Some(e) = self.entries.last_mut()
            && e.source == Source::Hook
            && e.msg.title == "heartbeat"
            && e.msg.failed == m.failed
        {
            e.msg = m;
            return;
        }
        if matches!(m.title.as_str(), "worker_done" | "approval_resolved") {
            for e in self
                .entries
                .iter_mut()
                .rev()
                .take_while(|e| e.msg.role != "user")
            {
                if e.source == Source::Hook && needs_confirmation(&e.msg) {
                    e.msg.role = "system".into();
                    e.msg.title = "审批记录".into();
                }
            }
        }
        self.append(m, Source::Hook, 40);
    }

    pub(in crate::ui) fn cards(&self) -> impl DoubleEndedIterator<Item = &Message> {
        self.entries.iter().map(|e| &e.msg)
    }

    pub(in crate::ui) fn previews(&self) -> impl DoubleEndedIterator<Item = &Message> {
        self.turns
            .iter()
            .flat_map(|t| [t.prompt, t.preview()])
            .flatten()
            .map(|i| &self.entries[i].msg)
    }

    pub(super) fn native_approval(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.source == Source::Native && e.msg.role == "approval")
    }
}
