//! Bounded, in-memory projection of native JSONL records. Only explicit
//! public message/tool fields are projected; never echo raw records, system
//! instructions, reasoning or inline attachment data to the UI.
use crate::{
    redaction::redact,
    session::{Message, Phase},
};
use anyhow::{Context, Result, ensure};
use chrono::DateTime;
use serde_json::Value;
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const HISTORY_BYTES: u64 = 4 * 1024 * 1024;
const CHAT_BYTES: usize = 256 * 1024;
const ENTRY_BYTES: usize = 16 * 1024;
const MAX_CARDS: usize = 160;

fn field<'a>(value: &'a Value, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|name| value[*name].as_str().filter(|s| !s.is_empty()))
}

pub(crate) fn timestamp(row: &Value) -> Option<i64> {
    let time = row
        .get("timestamp")
        .or_else(|| row.get("time"))
        .or_else(|| row.pointer("/message/timestamp"))?;
    if let Some(s) = time.as_str() {
        return Some(DateTime::parse_from_rfc3339(s).ok()?.timestamp_millis());
    }
    let raw = time.as_i64()?;
    Some(if (1_000_000_000..10_000_000_000).contains(&raw) {
        raw * 1000
    } else {
        raw
    })
}

fn elapsed(then: Option<i64>, now: Option<i64>) -> Option<u64> {
    u64::try_from(now?.checked_sub(then?)?).ok()
}

fn duration_ms(v: &Value) -> Option<u64> {
    v["duration_ms"]
        .as_u64()
        .or_else(|| v["durationMs"].as_u64())
        .or_else(|| v["elapsed_ms"].as_u64())
        .or_else(|| {
            let d = &v["duration"];
            d["secs"]
                .as_u64()?
                .checked_mul(1000)?
                .checked_add(d["nanos"].as_u64().unwrap_or(0) / 1_000_000)
        })
}

fn phase(v: &Value) -> Option<Phase> {
    match field(v, &["phase", "stop_reason", "stopReason", "finish_reason"]) {
        Some("commentary" | "progress" | "tool_use" | "toolUse" | "tool_calls") => {
            Some(Phase::Progress)
        }
        Some("final_answer" | "final" | "end_turn" | "stop") => Some(Phase::Final),
        _ => None,
    }
}

pub(crate) fn failed(v: &Value) -> bool {
    v["is_error"] == true
        || v["isError"] == true
        || v["isApiErrorMessage"] == true
        || v["failed"] == true
        || v["success"] == false
        || matches!(
            field(v, &["status", "stopReason", "stop_reason"]),
            Some("error" | "failed")
        )
        || [&v["exit_code"], &v["exitCode"], &v["metadata"]["exit_code"]]
            .iter()
            .any(|code| code.as_i64().is_some_and(|n| n != 0))
}

// Codex also serializes exit status in the command output header. Do not
// interpret a test name or other arbitrary text in stdout as a failure.
fn command_failed(output: &str) -> bool {
    output
        .lines()
        .take(5)
        .take_while(|line| !line.starts_with("Output:"))
        .find_map(|line| {
            line.strip_prefix("Exit code: ")
                .or_else(|| line.strip_prefix("Process exited with code "))
                .and_then(|code| code.trim().parse::<i32>().ok())
        })
        .is_some_and(|code| code != 0)
}

fn clip(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        let mut end = limit;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n…");
        text.shrink_to_fit();
    }
    text
}

fn clean(text: &str, limit: usize) -> String {
    clean_chunk(text.trim_matches('\n'), limit)
}

pub(crate) fn prompt_preview(text: &str) -> String {
    clean(text, ENTRY_BYTES)
}

fn clean_chunk(text: &str, limit: usize) -> String {
    static ESCAPES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\|\z))").unwrap()
    });
    let clean = ESCAPES.replace_all(text, "");
    let printable: String = clean
        .chars()
        .filter(|c| {
            (!c.is_control() || matches!(c, '\n' | '\t'))
                && !matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(limit * 2)
        .collect();
    clip(redact(&printable), limit)
}

fn plain(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    if let Some(values) = v.as_array() {
        return values
            .iter()
            .filter_map(|v| match v["type"].as_str() {
                Some("input_text" | "output_text" | "text" | "text_delta") => v["text"].as_str(),
                None => v.as_str(),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    field(v, &["text", "output", "stdout", "message"])
        .unwrap_or_default()
        .to_owned()
}

fn is_instruction(text: &str) -> bool {
    [
        "<environment_context>",
        "<permissions instructions>",
        "# AGENTS.md instructions",
        "<system-reminder>",
        "<local-command-caveat>",
        "<turn_aborted>",
        "<developer_instructions>",
    ]
    .iter()
    .any(|s| text.trim_start().starts_with(s))
}

#[derive(Default)]
struct Card {
    message: Message,
    id: String,
    started: Option<i64>,
    finished: bool,
}

impl Card {
    fn continues(&self, text: &str, delta: bool, stage: Option<Phase>) -> bool {
        if self.message.role != "assistant"
            || matches!((self.message.phase, stage), (Some(a), Some(b)) if a != b)
        {
            return false;
        }
        if delta {
            !self.finished
        } else {
            text.starts_with(self.message.text.trim_end_matches('\n'))
        }
    }
}

#[derive(Default)]
pub(crate) struct Chat {
    cards: VecDeque<Card>,
    // Tool IDs and streamed deltas are scoped to their native turn.
    turn_len: usize,
    prompt: Option<i64>,
    pub(crate) response_ms: Option<u64>,
}

impl Chat {
    pub(crate) fn messages(&self) -> Vec<Message> {
        self.cards.iter().map(|c| c.message.clone()).collect()
    }

    fn trim(&mut self) {
        let mut total = 0;
        let keep = self
            .cards
            .iter()
            .rev()
            .take(MAX_CARDS)
            .take_while(|c| {
                total += c.message.title.len() + c.message.text.len();
                total <= CHAT_BYTES
            })
            .count();
        self.cards.drain(..self.cards.len() - keep);
        self.turn_len = self.turn_len.min(keep);
    }

    fn begin_turn(&mut self, time: Option<i64>) {
        self.finish_approvals(None);
        self.prompt = time;
        self.response_ms = None;
        self.turn_len = 0;
    }

    fn add(
        &mut self,
        role: &str,
        title: &str,
        text: &str,
        time: Option<i64>,
        id: &str,
        ms: Option<u64>,
    ) -> Option<&mut Card> {
        let text = match role {
            "assistant" => clean_chunk(text, ENTRY_BYTES),
            "user" => prompt_preview(text),
            _ => clean(text, ENTRY_BYTES),
        };
        if text.is_empty() && !matches!(role, "approval" | "tool") {
            return None;
        }
        let id = if id.len() <= 256 { id } else { "" };
        let last = self.cards.back();
        if self.turn_len > 0
            && last.is_some_and(|c| {
                c.message.role == role && c.message.text == text && (id.is_empty() || c.id == id)
            })
        {
            return self.cards.back_mut();
        }
        let turn_start =
            self.turn_len == 0 && role != "user" && last.is_some_and(|c| c.message.role != "user");
        if role == "user" {
            self.begin_turn(time);
        }
        let ms = if role == "assistant" {
            let delay = ms.or_else(|| elapsed(self.prompt, time));
            if self.response_ms.is_none() {
                self.response_ms = delay;
            }
            delay
        } else {
            ms
        };
        self.cards.push_back(Card {
            message: Message {
                role: role.into(),
                title: clean(title, 256),
                text,
                elapsed_ms: ms,
                turn_start,
                ..Default::default()
            },
            started: time,
            id: id.into(),
            finished: false,
        });
        self.turn_len += 1;
        self.trim();
        self.cards.back_mut()
    }

    fn say(&mut self, role: &str, text: &str, time: Option<i64>, event: &Value) {
        let delta = event["type"] == "agent_message_delta";
        let text = if delta { text } else { text.trim_matches('\n') };
        if text.is_empty() || (role == "user" && is_instruction(text)) {
            return;
        }
        let ms = duration_ms(event);
        if role == "user" {
            self.add(role, "你", text, time, "", ms);
            return;
        }
        let stage = phase(&event["message"]).or_else(|| phase(event));
        let error = failed(event) || failed(&event["message"]);
        if self.turn_len > 0
            && let Some(last) = self.cards.back_mut()
            && last.continues(text, delta, stage)
        {
            if delta {
                if last.message.text.len() <= ENTRY_BYTES {
                    last.message.text.push_str(text);
                    last.message.text = clean_chunk(&last.message.text, ENTRY_BYTES);
                }
            } else {
                last.message.text = clean(text, ENTRY_BYTES);
            }
            last.message.phase = stage.or(last.message.phase);
            last.message.failed |= error;
            last.finished = !delta;
            self.trim();
            return;
        }
        let mut body = text;
        if !delta
            && let Some((before, block)) = text.split_once("```diff")
            && let Some((patch, after)) = block.split_once("```")
        {
            // Codex can emit the same answer as an event and a response item.
            let parts = [(role, after), ("diff", patch), (role, before)];
            let mut previous = self.cards.iter().rev().take(self.turn_len);
            if parts.iter().all(|(kind, part)| {
                let part = part.trim_matches('\n');
                part.is_empty()
                    || previous
                        .next()
                        .is_some_and(|c| c.message.role == *kind && c.message.text == part)
            }) {
                return;
            }
            if let Some(card) = self.add(role, "Agent", before.trim_matches('\n'), time, "", ms) {
                card.message.phase = stage;
                card.message.failed = error;
                card.finished = true;
            }
            self.add("diff", "Diff", patch, time, "", None);
            body = after.trim_matches('\n');
        }
        if let Some(card) = self.add(role, "Agent", body, time, "", ms) {
            card.message.phase = stage.or(card.message.phase);
            card.message.failed |= error;
            card.finished = !delta;
        }
    }

    // Only a turn boundary can retire every outstanding approval. An unkeyed
    // response (e.g. ACP) must not resolve an unrelated keyed request.
    fn finish_approvals(&mut self, id: Option<&str>) {
        for card in self.cards.iter_mut().rev() {
            if card.message.role == "approval" && id.is_none_or(|id| card.id == id) {
                card.message.role = "system".into();
                card.message.title = "审批记录".into();
            }
        }
    }

    fn call(&mut self, item: &Value, time: Option<i64>) {
        let id = field(item, &["call_id", "tool_call_id", "toolCallId", "id"]).unwrap_or_default();
        let item = item.get("function").unwrap_or(item);
        if !id.is_empty()
            && self
                .cards
                .iter()
                .rev()
                .take(self.turn_len)
                .any(|c| c.id == id && matches!(c.message.role.as_str(), "tool" | "diff"))
        {
            return;
        }
        let name = field(item, &["name", "tool", "toolName"]).unwrap_or_else(|| match item["type"]
            .as_str()
        {
            Some("exec_command_begin") => "Bash",
            Some("patch_apply_begin") => "Apply patch",
            _ => "工具调用",
        });
        let input = item
            .get("arguments")
            .or_else(|| item.get("input"))
            .or_else(|| item.get("args"))
            .unwrap_or(item);
        let parsed = input
            .as_str()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let args = parsed.as_ref().unwrap_or(input);
        let file = field(args, &["file_path", "path", "filePath"]).unwrap_or_default();
        let cmd = field(
            args,
            &[
                "command",
                "cmd",
                "pattern",
                "query",
                "url",
                "patch",
                "description",
            ],
        );
        let edits = args["edits"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or_else(|| std::slice::from_ref(args));
        let mut patch = String::new();
        for edit in edits {
            let old = field(edit, &["old_string", "oldText", "old_str"]);
            let new = field(edit, &["new_string", "newText", "new_str"]);
            if old.is_some() || new.is_some() {
                if !patch.is_empty() {
                    patch.push_str("@@\n");
                }
                for (prefix, lines) in [('-', old), ('+', new)] {
                    for line in lines.unwrap_or_default().lines() {
                        patch.push(prefix);
                        patch.push_str(line);
                        patch.push('\n');
                    }
                }
            }
        }
        if let Some(changes) = item["changes"].as_object() {
            for (path, change) in changes {
                if let Some(lines) = field(change, &["unified_diff", "diff", "patch"]) {
                    patch.push_str(&format!("*** {path}\n{lines}\n"));
                }
            }
        }
        let edited = !patch.is_empty();
        let text = if edited {
            patch
        } else if let Some(command) = cmd {
            command.to_owned()
        } else if let Some(parts) = args["command"].as_array() {
            parts
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        } else if args.is_string() {
            plain(args)
        } else if !file.is_empty() {
            file.to_owned()
        } else {
            String::new()
        };
        let diff = edited
            || name == "apply_patch"
            || text.starts_with("*** Begin Patch")
            || text.starts_with("diff --git")
            || text.starts_with(['-', '+']) && !file.is_empty();
        let title = if !file.is_empty() && text != file {
            format!("{name} · {file}")
        } else {
            name.to_owned()
        };
        self.add(
            if diff { "diff" } else { "tool" },
            &title,
            &text,
            time,
            id,
            duration_ms(item),
        );
    }

    fn result(&mut self, item: &Value, time: Option<i64>) {
        let id = field(
            item,
            &["call_id", "tool_call_id", "tool_use_id", "toolCallId", "id"],
        )
        .unwrap_or_default();
        self.finish_approvals(Some(id));
        let output = item
            .get("output")
            .or_else(|| item.get("content"))
            .or_else(|| item.get("result"))
            .unwrap_or(item);
        let wrapped = output
            .as_str()
            .filter(|s| s.starts_with('{') && item["type"] == "function_call_output")
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .filter(|v| v["metadata"]["exit_code"].is_number() && v["output"].is_string());
        let output = wrapped.as_ref().unwrap_or(output);
        let result = clean(&plain(output), ENTRY_BYTES);
        let error = failed(item)
            || failed(output)
            || (item["type"] == "function_call_output"
                && output.is_string()
                && command_failed(&result));
        let label = if error {
            "工具出错"
        } else {
            "工具结果"
        };
        if !id.is_empty()
            && let Some(card) = self
                .cards
                .iter_mut()
                .rev()
                .take(self.turn_len)
                .find(|c| c.id == id && matches!(c.message.role.as_str(), "tool" | "diff"))
        {
            card.message.elapsed_ms = duration_ms(item)
                .or(card.message.elapsed_ms)
                .or_else(|| elapsed(card.started, time));
            if !card.finished && !result.is_empty() {
                card.finished = true;
                if card.message.text.is_empty() {
                    card.message.text = result;
                } else {
                    let start = card.message.text.len() + 2;
                    let joined = format!("{}\n\n{result}", card.message.text);
                    // The truncation marker itself is not command output.
                    card.message.output_start =
                        (start < joined.floor_char_boundary(ENTRY_BYTES)).then_some(start);
                    card.message.text = clip(joined, ENTRY_BYTES);
                }
            }
            card.message.failed |= error;
            self.trim();
            return;
        }
        if let Some(card) = self.add("tool", label, &result, time, id, duration_ms(item)) {
            card.message.failed |= error;
            card.finished = !result.is_empty();
        }
    }

    pub(crate) fn apply(&mut self, row: &Value) {
        if row["isSidechain"] == true || row["isMeta"] == true {
            return;
        }
        let time = timestamp(row);
        let p = row
            .get("payload")
            .or_else(|| {
                row.get("event")
                    .filter(|_| row["type"] == "context.append_loop_event")
            })
            .unwrap_or(row);
        let kind = p["type"].as_str().unwrap_or_default();
        let ms = duration_ms(p);
        let id = field(
            p,
            &[
                "call_id",
                "tool_call_id",
                "toolCallId",
                "tool_use_id",
                "request_id",
                "requestId",
                "id",
            ],
        )
        .unwrap_or_default();
        match kind {
            "task_started" | "turn_started" => self.begin_turn(time),
            "user_message" | "turn.prompt" => {
                let text = field(p, &["message", "prompt", "input", "text"])
                    .map(str::to_owned)
                    .unwrap_or_else(|| plain(&p["input"]));
                if text.is_empty() && kind == "turn.prompt" {
                    self.begin_turn(time);
                }
                self.say("user", &text, time, p);
            }
            "agent_message" | "agent_message_delta" => {
                let text = field(p, &["message", "delta", "text"]).unwrap_or_default();
                self.say("assistant", text, time, p);
            }
            "exec_approval_request"
            | "apply_patch_approval_request"
            | "permission_request"
            | "approval_request"
            | "tool.approval.requested"
            | "request_user_input" => {
                let details = field(
                    p,
                    &[
                        "reason",
                        "description",
                        "message",
                        "command",
                        "prompt",
                        "question",
                    ],
                )
                .map(str::to_owned)
                .unwrap_or_else(|| plain(&p["command"]));
                self.add("approval", "等待确认", &details, time, id, None);
            }
            "approval_response" | "permission_response" => self.finish_approvals(Some(id)),
            "turn.end" | "task_complete" | "turn_complete" | "turn_aborted" | "task_aborted" => {
                self.finish_approvals(None);
            }
            "function_call" | "custom_tool_call" | "exec_command_begin" | "tool_call"
            | "tool.call" | "patch_apply_begin" => self.call(p, time),
            "function_call_output"
            | "custom_tool_call_output"
            | "exec_command_end"
            | "tool_result"
            | "tool.result"
            | "patch_apply_end" => self.result(p, time),
            "turn_diff" | "diff" => {
                if let Some(diff) = field(p, &["unified_diff", "diff", "patch"]) {
                    self.add("diff", "Diff", diff, time, id, ms);
                }
            }
            "user"
            | "assistant"
            | "message"
            | "context.append_message"
            | "agent.message.appended"
            | "" => {
                let msg = p.get("message").unwrap_or(p);
                let role = msg["role"]
                    .as_str()
                    .unwrap_or(if kind == "agent.message.appended" {
                        "assistant"
                    } else {
                        kind
                    });
                if matches!(role, "tool" | "toolResult" | "tool_result") {
                    self.result(msg, time);
                    return;
                }
                if !matches!(role, "user" | "assistant") {
                    return;
                }
                let content = &msg["content"];
                let body = plain(if content.is_null() { msg } else { content });
                let text = if body.is_empty() && role == "assistant" && failed(msg) {
                    field(msg, &["errorMessage", "error_message"]).unwrap_or_default()
                } else {
                    &body
                };
                self.say(role, text, time, p);
                for part in content.as_array().into_iter().flatten() {
                    match part["type"].as_str() {
                        Some("tool_use" | "toolCall" | "tool_call" | "function_call") => {
                            self.call(part, time)
                        }
                        Some("tool_result" | "toolResult") => self.result(part, time),
                        Some("diff") => {
                            self.add("diff", "Diff", &plain(part), time, "", ms);
                        }
                        _ => {}
                    }
                }
                for tool in msg["tool_calls"].as_array().into_iter().flatten() {
                    self.call(tool, time);
                }
            }
            _ => {}
        }
    }
}

/// Read only a small tail on the background worker. Never follow a symlink in
/// the saved path (including a directory swapped out since the session ended).
pub fn history(path: &Path) -> Result<Vec<Message>> {
    ensure!(
        path.is_absolute() && path.extension().is_some_and(|e| e == "jsonl"),
        "仅支持本机 JSONL 会话记录"
    );
    for part in path.ancestors() {
        ensure!(
            !fs::symlink_metadata(part)?.is_symlink(),
            "会话记录路径包含软链接"
        );
    }
    ensure!(path.is_file(), "会话记录不存在");
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(path).context("无法打开会话记录")?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "会话记录不是普通文件");
    let start = meta.len().saturating_sub(HISTORY_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut tail = Vec::new();
    file.take(HISTORY_BYTES).read_to_end(&mut tail)?;
    let mut chat = Chat::default();
    for line in tail.split(|&b| b == b'\n').skip(usize::from(start > 0)) {
        if let Ok(row) = serde_json::from_slice::<Value>(line) {
            chat.apply(&row);
        }
    }
    let mut messages = chat.messages();
    for message in &mut messages {
        if message.role == "approval" {
            message.role = "system".into();
            message.title = "审批记录".into();
        }
    }
    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    #[test]
    fn codex_collapses_mirrors_pairs_tools_and_retires_approvals() {
        let mut chat = Chat::default();
        for row in [
            json!({"timestamp":100,"payload":{"type":"user_message","message":"test"}}),
            json!({"timestamp":101,"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"test"}]}}),
            json!({"timestamp":140,"payload":{"type":"agent_message","message":"working"}}),
            json!({"timestamp":160,"payload":{"type":"function_call","name":"Bash","call_id":"a","arguments":"{\"cmd\":\"cargo test\"}"}}),
            json!({"timestamp":170,"payload":{"type":"exec_approval_request","call_id":"a","command":["cargo","test"]}}),
        ] {
            chat.apply(&row);
        }
        assert_eq!(chat.response_ms, Some(40));
        assert_eq!(chat.messages().last().unwrap().role, "approval");
        chat.apply(&json!({"timestamp":260,"payload":{"type":"function_call_output","call_id":"a","output":"ok"}}));
        let m = chat.messages();
        assert_eq!(m.len(), 4);
        assert_eq!(m[2].text, "cargo test\n\nok");
        assert_eq!(m[2].output_start, Some("cargo test\n\n".len()));
        assert_eq!(m[2].elapsed_ms, Some(100));
        assert_eq!(m[3].role, "system");
    }

    #[test]
    fn only_paired_results_with_visible_utf8_output_have_an_offset() {
        let mut chat = Chat::default();
        let command = "echo 测试\n\nok";
        chat.apply(&json!({"type":"function_call","call_id":"a","arguments":{"cmd":command}}));
        assert_eq!(chat.messages()[0].output_start, None);
        chat.apply(&json!({"type":"function_call_output","call_id":"a","output":"结束"}));
        chat.apply(&json!({"type":"function_call_output","call_id":"unpaired","output":command}));
        let messages = chat.messages();
        let start = messages[0].output_start.unwrap();
        assert_eq!(&messages[0].text[start..], "结束");
        assert_eq!(messages[1].output_start, None);

        for (remaining, expected) in [(2, None), (3, Some("完\n…"))] {
            let cmd = "a".repeat(ENTRY_BYTES - 2 - remaining);
            let mut clipped = Chat::default();
            clipped.apply(&json!({"type":"tool_call","id":"t","arguments":{"cmd":cmd}}));
            clipped.apply(&json!({"type":"tool_result","id":"t","output":"完成"}));
            let msg = &clipped.messages()[0];
            assert_eq!(msg.output_start.map(|start| &msg.text[start..]), expected);
        }
    }

    #[test]
    fn permission_response_retires_only_its_own_request() {
        let mut chat = Chat::default();
        for row in [
            json!({"type":"permission_request","requestId":"a","reason":"first"}),
            json!({"type":"approval_request","call_id":"b","reason":"second"}),
            json!({"type":"approval_request","reason":"third"}),
            json!({"type":"permission_response","requestId":"a"}),
        ] {
            chat.apply(&row);
        }
        let messages = chat.messages();
        assert_eq!(messages[0].role, "system");
        assert_eq!(messages[1].role, "approval");
        assert_eq!(messages[2].role, "approval");
        chat.apply(&json!({"type":"approval_response"}));
        assert_eq!(chat.messages()[1].role, "approval");
        assert_eq!(chat.messages()[2].role, "system");
        chat.apply(&json!({"type":"turn_complete"}));
        assert!(chat.messages().iter().all(|m| m.role == "system"));
    }

    #[test]
    fn prompt_preview_matches_clipped_and_redacted_native_echo() {
        let text = format!("API_KEY=never_show\n{}", "测试".repeat(4000));
        let mut chat = Chat::default();
        chat.apply(&json!({"type":"user_message","message":text}));
        let preview = prompt_preview(&text);
        assert_eq!(chat.messages()[0].text, preview);
        assert!(preview.starts_with("API_KEY=[REDACTED]"));
        assert!(preview.ends_with("\n…"));
    }

    #[test]
    fn streamed_and_mirrored_answers_preserve_phase_and_native_turn_boundaries() {
        let mut chat = Chat::default();
        for row in [
            json!({"type":"user_message","message":"test"}),
            json!({"type":"agent_message","message":"working","phase":"commentary"}),
            json!({"type":"agent_message_delta","delta":"working now","phase":"final_answer"}),
            json!({"type":"agent_message_delta","delta":"\n"}),
            json!({"type":"agent_message_delta","delta":"ok"}),
            json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"working now\nok"}]}),
            json!({"type":"task_started"}),
            json!({"type":"agent_message","message":"working now\nok"}),
        ] {
            chat.apply(&row);
        }
        let messages = chat.messages();
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[1].phase, Some(Phase::Progress));
        assert_eq!(messages[2].phase, Some(Phase::Final));
        assert_eq!(messages[2].text, "working now\nok");
        assert!(messages[3].turn_start);
    }

    #[test]
    fn mirrored_fenced_patch_is_emitted_once_with_its_surrounding_text() {
        let mut chat = Chat::default();
        let text = "before\n```diff\n-old\n+new\n```\nafter";
        chat.apply(&json!({"type":"agent_message","message":text,"phase":"final_answer"}));
        chat.apply(&json!({"type":"message","role":"assistant","content":text}));
        let messages = chat.messages();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].text, "before");
        assert_eq!(messages[1].role, "diff");
        assert_eq!(messages[2].text, "after");
    }

    #[test]
    fn codex_tool_failures_follow_metadata_not_stdout_and_scope_ids_to_turns() {
        let mut chat = Chat::default();
        for (prompt, output, failed) in [
            ("first", "Exit code: 0\nOutput:\nExit code: 1", false),
            (
                "second",
                "Wall time: 0.1 seconds\nProcess exited with code 101\nOutput:\nerror",
                true,
            ),
            (
                "third",
                r#"{"output":"problem","metadata":{"exit_code":1}}"#,
                true,
            ),
        ] {
            chat.apply(&json!({"type":"user_message","message":prompt}));
            chat.apply(&json!({"type":"function_call","call_id":"0","name":"Bash","arguments":{"cmd":"cargo test"}}));
            chat.apply(&json!({"type":"function_call_output","call_id":"0","output":output}));
            assert_eq!(chat.messages().last().unwrap().failed, failed);
        }
        let messages = chat.messages();
        assert_eq!(messages.len(), 6);
        assert_eq!(messages[5].text, "cargo test\n\nproblem");
        assert!(!messages[1].failed);
    }

    #[test]
    fn claude_pi_and_kimi_keep_public_failure_flags() {
        let mut chat = Chat::default();
        for row in [
            json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"read"},{"type":"tool_use","id":"a","name":"Read"}],"stop_reason":"tool_use"}}),
            json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"a","is_error":true,"content":"missing"}]}}),
            json!({"type":"message","message":{"role":"toolResult","toolCallId":"b","isError":true,"content":"denied"}}),
            json!({"type":"context.append_loop_event","event":{"type":"tool.result","call_id":"c","result":{"output":"failed","status":"failed"}}}),
            json!({"type":"message","message":{"role":"assistant","content":"done","stopReason":"stop"}}),
            json!({"type":"message","message":{"role":"assistant","stopReason":"error","errorMessage":"API_KEY=secret","content":[{"type":"thinking","text":"private"}]}}),
        ] {
            chat.apply(&row);
        }
        let messages = chat.messages();
        assert_eq!(messages[0].phase, Some(Phase::Progress));
        assert!(messages[1..4].iter().all(|m| m.role == "tool" && m.failed));
        assert_eq!(messages[4].phase, Some(Phase::Final));
        assert!(messages[5].failed);
        assert_eq!(messages[5].text, "API_KEY=[REDACTED]");
    }

    #[test]
    fn claude_edit_pi_tool_kimi_turn_and_private_fields() {
        let mut chat = Chat::default();
        for row in [
            json!({"type":"turn.prompt","input":"改文案"}),
            json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","text":"private"},{"type":"tool_use","id":"edit","name":"Edit","input":{"file_path":"a.txt","old_string":"before","new_string":"after"}}]}}),
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"edit","content":"done"}]}}),
            json!({"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"read","name":"read","arguments":{"path":"a.txt"}}]}}),
            json!({"type":"message","message":{"role":"toolResult","toolCallId":"read","content":[{"type":"text","text":"API_KEY=never_print"}]}}),
            json!({"type":"agent.message.appended","message":{"role":"assistant","content":"已完成"}}),
        ] {
            chat.apply(&row);
        }
        let m = chat.messages();
        assert_eq!(m.len(), 4);
        assert_eq!(m[1].role, "diff");
        assert!(m[1].text.contains("-before\n+after"));
        assert!(m[2].text.contains("[REDACTED]"));
        assert!(!format!("{m:?}").contains("never_print"));
        assert!(!format!("{m:?}").contains("private"));
    }

    #[test]
    fn history_is_bounded_and_cannot_trigger_approvals() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().canonicalize()?.join("log.jsonl");
        let mut f = File::create(&path)?;
        for i in 0..300 {
            writeln!(
                f,
                "{}",
                json!({"role":"user","content":format!("request {i}")})
            )?;
        }
        writeln!(
            f,
            "{}",
            json!({"type":"permission_request","command":"install"})
        )?;
        let m = history(&path)?;
        assert_eq!(m.len(), MAX_CARDS);
        assert_eq!(m.last().unwrap().role, "system");
        #[cfg(unix)]
        {
            let link = tmp.path().join("alias.jsonl");
            std::os::unix::fs::symlink(&path, &link)?;
            assert!(history(&link).is_err());
        }
        Ok(())
    }
}
