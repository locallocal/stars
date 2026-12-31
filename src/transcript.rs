//! Bounded, in-memory projection of native JSONL records. Only explicit
//! public message/tool fields are projected; never echo raw records, system
//! instructions, reasoning or inline attachment data to the UI.
use crate::telemetry::redact;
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub role: String,
    pub text: String,
    pub title: String,
    pub elapsed_ms: Option<u64>,
}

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
    static ESCAPES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\|\z))").unwrap()
    });
    let clean = ESCAPES.replace_all(text, "");
    let printable: String = clean
        .trim_matches('\n')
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

#[derive(Default)]
pub(crate) struct Chat {
    cards: VecDeque<Card>,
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
    }

    fn add(
        &mut self,
        role: &str,
        title: &str,
        text: &str,
        time: Option<i64>,
        id: &str,
        ms: Option<u64>,
    ) {
        let text = clean(text, ENTRY_BYTES);
        if text.is_empty() && !matches!(role, "approval" | "tool") {
            return;
        }
        let id = if id.len() <= 256 { id } else { "" };
        let last = self.cards.back();
        if last.is_some_and(|c| {
            c.message.role == role && c.message.text == text && (id.is_empty() || c.id == id)
        }) {
            return;
        }
        if role == "user" {
            self.finish_approvals("");
            self.prompt = time;
            self.response_ms = None;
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
            },
            started: time,
            id: id.into(),
            finished: false,
        });
        self.trim();
    }

    fn say(&mut self, role: &str, text: &str, time: Option<i64>, ms: Option<u64>) {
        if text.is_empty() || (role == "user" && is_instruction(text)) {
            return;
        }
        let title = match role {
            "assistant" => "Agent",
            "user" => "你",
            _ => "系统",
        };
        if role == "assistant" {
            if let Some(last) = self.cards.back_mut()
                && last.message.role == "assistant"
                && !last.finished
                && text.starts_with(&last.message.text)
            {
                last.message.text = clean(text, ENTRY_BYTES);
                last.finished = true;
                self.trim();
                return;
            }
            if let Some((before, block)) = text.split_once("```diff")
                && let Some((patch, after)) = block.split_once("```")
            {
                self.add(role, title, before, time, "", ms);
                self.add("diff", "Diff", patch, time, "", None);
                self.add(role, title, after, time, "", ms);
                return;
            }
        }
        self.add(role, title, text, time, "", ms);
    }

    fn finish_approvals(&mut self, id: &str) {
        for card in self.cards.iter_mut().rev() {
            if card.message.role == "approval"
                && (id.is_empty() || card.id.is_empty() || card.id == id)
            {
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
        self.finish_approvals(id);
        let output = item
            .get("output")
            .or_else(|| item.get("content"))
            .or_else(|| item.get("result"))
            .unwrap_or(item);
        let result = clean(&plain(output), ENTRY_BYTES);
        let error = item["is_error"] == true
            || item["isError"] == true
            || item["exit_code"].as_i64().is_some_and(|v| v != 0);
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
                .find(|c| c.id == id && matches!(c.message.role.as_str(), "tool" | "diff"))
        {
            card.message.elapsed_ms = duration_ms(item)
                .or(card.message.elapsed_ms)
                .or_else(|| elapsed(card.started, time));
            if !card.finished && !result.is_empty() {
                if card.message.text.is_empty() {
                    card.message.text = result;
                } else {
                    card.message.text =
                        clip(format!("{}\n\n{result}", card.message.text), ENTRY_BYTES);
                }
            }
            if error && !card.finished {
                card.message.title.push_str(" · 出错");
            }
            card.finished = true;
            self.trim();
            return;
        }
        self.add("tool", label, &result, time, id, duration_ms(item));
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
        let id = field(p, &["call_id", "tool_call_id", "id"]).unwrap_or_default();
        match kind {
            "task_started" | "turn_started" => {
                self.finish_approvals("");
                self.prompt = time;
                self.response_ms = None;
            }
            "user_message" | "turn.prompt" => {
                let text = field(p, &["message", "prompt", "input", "text"])
                    .map(str::to_owned)
                    .unwrap_or_else(|| plain(&p["input"]));
                self.say("user", &text, time, ms);
            }
            "agent_message" | "agent_message_delta" => {
                let text = field(p, &["message", "delta", "text"]).unwrap_or_default();
                if kind == "agent_message_delta"
                    && let Some(last) = self.cards.back_mut()
                    && last.message.role == "assistant"
                    && !last.finished
                {
                    last.message.text = clean(&format!("{}{text}", last.message.text), ENTRY_BYTES);
                    self.trim();
                } else {
                    self.say("assistant", text, time, ms);
                }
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
            "approval_response"
            | "permission_response"
            | "turn.end"
            | "task_complete"
            | "turn_complete"
            | "turn_aborted"
            | "task_aborted" => {
                self.finish_approvals("");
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
                self.say(
                    role,
                    &plain(if content.is_null() { msg } else { content }),
                    time,
                    ms,
                );
                for part in content.as_array().into_iter().flatten() {
                    match part["type"].as_str() {
                        Some("tool_use" | "toolCall" | "tool_call" | "function_call") => {
                            self.call(part, time)
                        }
                        Some("tool_result" | "toolResult") => self.result(part, time),
                        Some("diff") => self.add("diff", "Diff", &plain(part), time, "", ms),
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
        assert_eq!(m[2].elapsed_ms, Some(100));
        assert_eq!(m[3].role, "system");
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
