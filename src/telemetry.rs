//! L1 observes PTY output in place. L2 tails a native log on the background
//! worker. Snapshots contain counters and metadata only, never message bodies.
use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime},
};

use crate::transcript::{Chat, Message, timestamp};
use chrono::{DateTime, Local, Utc};
use regex::Regex;
use serde_json::Value;

static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        (
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)",
            "[REDACTED]",
        ),
        (
            r#"(?i)([a-z][a-z0-9+.-]*://|\b(?:https?|all|no)_proxy\s*=\s*)[^\s/"']+@"#,
            "${1}[REDACTED]@",
        ),
        (
            r#"(?i)\b(bearer[ \t]+)[^\s"',;]+|\b(basic[ \t]+)[a-z0-9+/_-]{8,}={0,2}"#,
            "${1}${2}[REDACTED]",
        ),
        (
            concat!(
                r"(?i)((?-u:\b)[a-z0-9_.-]*?(?:api[_-]?key|access[_-]?key[_-]?id|private[_-]?key|",
                r#"token|secret|passw(?:or)?d|pwd|x-auth|authorization|cookie)\b["']?[ \t]*[:=][ \t]*)"#,
                r#"(?:"(?:\\.|[^"\\])*"|'[^']*'|[^\s,;&"']+)"#,
            ),
            "${1}[REDACTED]",
        ),
        (
            r"(?i)\b(?:(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AIza|AKIA|ASIA)[\w-]{8,}|eyJ[\w-]+\.[\w-]+\.[\w-]+)",
            "[REDACTED]",
        ),
    ]
    .into_iter()
    .map(|(s, replacement)| (Regex::new(s).unwrap(), replacement))
    .collect()
});

/// Terminal rendering only needs a yes/no answer to mask a visual row.
pub fn sensitive(input: &str) -> bool {
    if !input.bytes().any(|b| {
        matches!(
            b,
            b':' | b'=' | b'@' | b'-' | b'_' | b'.' | b'A' | b'a' | b'B' | b'b'
        )
    }) {
        return false;
    }
    RULES.iter().any(|(pattern, _)| pattern.is_match(input))
}

/// For diagnostic strings and metadata, never mutate bytes going to a CLI.
pub fn redact(input: &str) -> String {
    let mut result = input.to_owned();
    for (pattern, replacement) in RULES.iter() {
        if let std::borrow::Cow::Owned(masked) = pattern.replace_all(&result, *replacement) {
            result = masked;
        }
    }
    result
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub status: String,
    pub exit_code: Option<i32>,
    pub model: String,
    pub effort: String,
    pub five_hour: Option<Quota>,
    pub seven_day: Option<Quota>,
    pub response_ms: Option<u64>,
    /// Exclusive counts: cached and newly cached tokens have their own slots.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub tokens: u64,
    pub tps: Option<f64>,
    pub cost_usd: Option<f64>,
    pub context_pct: Option<f64>,
    pub transcript: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quota {
    pub used_pct: f64,
    pub resets_at: i64,
}

fn read_limits(payload: &Value, m: &mut Metrics) {
    for limits in [
        payload.get("rate_limits"),
        payload.get("rateLimits"),
        payload.pointer("/info/rate_limits"),
        payload.get("quotas"),
    ]
    .into_iter()
    .flatten()
    {
        let mut read = |key: &str, window: &Value| {
            let used = [
                "used_percent",
                "usedPercent",
                "used_pct",
                "used_percentage",
                "utilization",
            ]
            .iter()
            .find_map(|name| window[*name].as_f64());
            let Some(used_pct) = used.filter(|n| (0.0..=100.0).contains(n)) else {
                return;
            };
            let Some(reset) = ["resets_at", "resetsAt", "reset_at", "resetAt"]
                .iter()
                .find_map(|name| window.get(*name))
            else {
                return;
            };
            let resets_at = match reset.as_i64() {
                Some(ts) if ts >= 1_000_000_000_000 => ts / 1000,
                Some(ts) => ts,
                None => match reset
                    .as_str()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                {
                    Some(d) => d.timestamp(),
                    None => return,
                },
            };
            if resets_at <= 0 {
                return;
            }
            let minutes = window["window_minutes"]
                .as_i64()
                .or_else(|| window["windowMinutes"].as_i64())
                .or_else(|| window["window_duration_mins"].as_i64());
            let quota = Some(Quota {
                used_pct,
                resets_at,
            });
            match (key, minutes) {
                (_, Some(300)) | ("five_hour" | "fiveHour" | "5h", None) => m.five_hour = quota,
                (_, Some(10080)) | ("seven_day" | "sevenDay" | "7d", None) => m.seven_day = quota,
                _ => {}
            }
        };
        if let Some(map) = limits.as_object() {
            for (key, value) in map {
                read(key, value);
            }
        } else if let Some(list) = limits.as_array() {
            for item in list {
                read("", item);
            }
        }
    }
}

#[derive(Default)]
struct Osc {
    escape: bool,
    inside: bool,
    data: Vec<u8>,
}

impl Osc {
    // Incremental OSC 133 (FinalTerm), 633 (VS Code) and 9;4 (progress).
    // Ignore titles, clipboard data, command strings and malformed sequences.
    fn feed(&mut self, bytes: &[u8], metrics: &mut Metrics) {
        for &byte in bytes {
            let escape = std::mem::replace(&mut self.escape, byte == 0x1b);
            if escape && byte == b']' {
                self.inside = true;
                self.data.clear();
            } else if self.inside && (byte == 7 || (escape && byte == b'\\')) {
                self.inside = false;
                self.dispatch(metrics);
                self.data.clear();
            } else if self.inside && (escape || self.data.len() >= 80) {
                self.inside = false;
                self.data.clear();
            } else if self.inside && !self.escape {
                self.data.push(byte);
            }
        }
    }

    fn dispatch(&self, m: &mut Metrics) {
        let Ok(osc) = std::str::from_utf8(&self.data) else {
            return;
        };
        let mut fields = osc.split(';');
        m.status = match (fields.next(), fields.next()) {
            (Some("133" | "633"), Some("A" | "B")) => "空闲",
            (Some("133" | "633"), Some("C")) => {
                m.exit_code = None;
                "执行中"
            }
            (Some("133" | "633"), Some("D")) => {
                m.exit_code = fields.next().and_then(|n| n.parse().ok());
                if m.exit_code.unwrap_or(0) == 0 {
                    "空闲"
                } else {
                    "命令失败"
                }
            }
            (Some("9"), Some("4")) => match fields.next() {
                Some("0") => "空闲",
                Some("1") => "执行中",
                Some("2") => "出错",
                Some("3") => "思考中",
                Some("4") => "等待输入",
                _ => return,
            },
            _ => return,
        }
        .into();
    }
}

#[derive(Default)]
struct Ledger {
    // A streamed message can repeat or gain tokens between fragments.
    seen: HashMap<String, ([u64; 4], f64)>,
    sample: Option<(i64, u64)>,
    last_rate: Option<Instant>,
    chat: Chat,
    fork_time: Option<i64>,
    fork: bool,
    baseline: Option<[u64; 3]>,
    reported_ms: Option<u64>,
}

fn count(value: &Value, name: &str) -> u64 {
    value.get(name).and_then(Value::as_u64).unwrap_or(0)
}

fn codex_counts(usage: &Value) -> [u64; 3] {
    let input = count(usage, "input_tokens");
    let cache = count(usage, "cached_input_tokens").min(input);
    [input - cache, cache, count(usage, "output_tokens")]
}

impl Ledger {
    fn apply(&mut self, row: &Value, m: &mut Metrics) {
        let payload = row.get("payload").unwrap_or(row);
        let message = payload.get("message").unwrap_or(payload);
        let kind = payload["type"].as_str().unwrap_or_default();
        let stamp = timestamp(row);
        self.chat.apply(row);
        if [
            "forked_from_id",
            "forkedFrom",
            "forked_from",
            "parentSession",
            "parent_session_id",
        ]
        .iter()
        .any(|key| !payload[*key].is_null())
        {
            self.fork = true;
            self.fork_time = timestamp(payload).or(stamp);
        }
        if let Some(base) = payload
            .get("fork_baseline")
            .or_else(|| payload.pointer("/info/fork_baseline"))
            .filter(|v| v.is_object())
        {
            self.baseline = Some(codex_counts(base));
        }
        // A fork may prefix the new journal with rows bearing the original
        // timestamps. Retain these for continuity, never for billing or quotas.
        if matches!((self.fork_time, stamp), (Some(start),Some(now)) if now < start) {
            if let Some(base) = payload
                .pointer("/info/total_token_usage")
                .filter(|v| v.is_object())
            {
                self.baseline = Some(codex_counts(base));
            }
            return;
        }
        read_limits(payload, m);
        if row.get("payload").is_some() {
            read_limits(row, m);
        }
        if matches!(
            kind,
            "task_started" | "turn_started" | "turn.prompt" | "user_message" | "user"
        ) {
            self.reported_ms = None;
        }
        if let Some(n) = [
            "first_token_latency_ms",
            "time_to_first_token_ms",
            "ttft_ms",
            "response_ms",
        ]
        .iter()
        .find_map(|key| payload[*key].as_u64())
        {
            self.reported_ms = Some(n);
        }
        m.response_ms = self.reported_ms.or(self.chat.response_ms);

        match kind {
            "task_started" | "turn_started" | "turn.prompt" | "user_message" | "user" => {
                m.status = "思考中".into();
                m.tps = None;
                self.sample = stamp.map(|ts| (ts, m.output));
            }
            "task_complete" | "turn_complete" | "turn.end" | "turn_aborted" | "task_aborted" => {
                m.status = "空闲".into()
            }
            "exec_approval_request" | "apply_patch_approval_request" | "request_user_input" => {
                m.status = "等待输入".into()
            }
            "exec_command_begin" | "function_call" | "tool_call" => m.status = "执行中".into(),
            "agent_message" | "agent_message_delta" => m.status = "输出中".into(),
            _ => {}
        }

        if let Some(model) = message["model"]
            .as_str()
            .or_else(|| message.pointer("/model/id").and_then(Value::as_str))
            .or_else(|| payload["modelId"].as_str())
            .filter(|s| {
                !s.is_empty()
                    && *s != "<synthetic>"
                    && s.len() <= 256
                    && !s.contains(char::is_control)
            })
        {
            let (base, effort) = model
                .rsplit_once('-')
                .filter(|(_, e)| {
                    matches!(*e, "xhigh" | "high" | "medium" | "low" | "minimal" | "max")
                })
                .unwrap_or((model, ""));
            if base != m.model || !effort.is_empty() {
                m.effort = effort.into();
            }
            m.model = redact(base);
        }
        if let Some(effort) = [
            payload.get("effort"),
            payload.pointer("/effort/level"),
            payload.get("reasoning_effort"),
            payload.pointer("/reasoning/effort"),
            payload.pointer("/collaboration_mode/settings/reasoning_effort"),
            message.get("effort"),
            payload.get("thinkingLevel"),
        ]
        .into_iter()
        .flatten()
        .find_map(Value::as_str)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 32
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        }) {
            m.effort = redact(effort);
        }

        if let Some(pct) = payload
            .pointer("/context_window/used_percentage")
            .and_then(Value::as_f64)
            .filter(|pct| (0.0..=100.0).contains(pct))
        {
            m.context_pct = Some(pct);
        }
        if let Some(usd) = payload
            .pointer("/cost/total_cost_usd")
            .and_then(Value::as_f64)
            .filter(|usd| *usd >= 0.)
        {
            m.cost_usd = Some(usd);
        }

        if let Some(usage) = payload
            .pointer("/info/total_token_usage")
            .filter(|u| u.is_object())
        {
            // Codex emits a running total, often repeated on rate-limit updates.
            // Cached input is a subset of input; reasoning is part of output.
            let info = &payload["info"];
            let total = codex_counts(usage);
            if self.fork && self.baseline.is_none() {
                let last = codex_counts(&info["last_token_usage"]);
                self.baseline = Some(std::array::from_fn(|i| total[i].saturating_sub(last[i])));
            }
            // Some CLI versions reset rather than inherit cumulative counters.
            let mut base = self.baseline.unwrap_or_default();
            if total.iter().zip(base).any(|(&t, b)| t < b) {
                base = [0; 3];
                self.baseline = Some(base);
            }
            [m.input, m.cache_read, m.output] = std::array::from_fn(|i| total[i] - base[i]);
            if let (Some(limit), Some(used)) = (
                info["model_context_window"].as_u64().filter(|n| *n > 0),
                info["last_token_usage"]["total_tokens"].as_u64(),
            ) {
                m.context_pct = Some((used as f64 * 100. / limit as f64).min(100.));
            }
        } else if let Some(usage) = message.get("usage").filter(|u| u.is_object()) {
            if message["role"].as_str().is_some_and(|r| r != "assistant") {
                return;
            }
            let id = message["id"]
                .as_str()
                .or_else(|| row["requestId"].as_str())
                .or_else(|| row["id"].as_str())
                .or_else(|| row["uuid"].as_str());
            // Claude Code and Pi report uncached input, cache reads and
            // cache writes as three distinct values.
            let tokens = |key: &str, alias: &str| {
                usage
                    .get(key)
                    .and_then(Value::as_u64)
                    .unwrap_or_else(|| count(usage, alias))
            };
            let current = if usage.get("inputOther").is_some() {
                // Kimi's journal also contains intermediate loop observations.
                if kind != "usage.record" || row["usageScope"].as_str().is_some_and(|s| s != "turn")
                {
                    return;
                }
                [
                    "inputOther",
                    "output",
                    "inputCacheRead",
                    "inputCacheCreation",
                ]
                .map(|key| count(usage, key))
            } else {
                [
                    tokens("input_tokens", "input"),
                    tokens("output_tokens", "output"),
                    tokens("cache_read_input_tokens", "cacheRead"),
                    tokens("cache_creation_input_tokens", "cacheWrite"),
                ]
            };
            let mut anonymous = Default::default();
            let (previous, previous_cost) = match id.filter(|id| id.len() <= 256 && !id.is_empty())
            {
                Some(id) => self.seen.entry(id.to_owned()).or_default(),
                None => &mut anonymous,
            };
            let totals = [
                &mut m.input,
                &mut m.output,
                &mut m.cache_read,
                &mut m.cache_write,
            ];
            for ((total, prev), value) in totals.into_iter().zip(previous).zip(current) {
                *total = total.saturating_add(value.saturating_sub(*prev));
                *prev = value.max(*prev);
            }
            if let Some(cost) = usage["cost"]["total"]
                .as_f64()
                .or_else(|| row["costUSD"].as_f64())
                .or_else(|| row["cost_usd"].as_f64())
                .filter(|v| *v >= 0.0)
            {
                let sum = m.cost_usd.unwrap_or_default() + (cost - *previous_cost).max(0.);
                *previous_cost = previous_cost.max(cost);
                if sum.is_finite() {
                    m.cost_usd = Some(sum);
                }
            }
            let tool = message["stop_reason"] == "tool_use" || message["stopReason"] == "toolUse";
            m.status = if tool { "执行中" } else { "空闲" }.into();
        } else {
            return;
        }

        m.tokens = m
            .input
            .saturating_add(m.output)
            .saturating_add(m.cache_read)
            .saturating_add(m.cache_write);
        if let Some(now) = stamp {
            if let Some((then, previous)) = self.sample {
                if previous == m.output {
                    return;
                }
                let elapsed = now.saturating_sub(then);
                if elapsed > 0 && previous < m.output {
                    m.tps = Some((m.output - previous) as f64 * 1000.0 / elapsed as f64);
                    self.last_rate = Some(Instant::now());
                }
            }
            self.sample = Some((now, m.output));
        }
    }
}

// Active readers may share a working directory. Never bill a transcript to
// two sessions, even when their first poll happens on different threads.
static CLAIMS: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

struct Transcript {
    path: PathBuf,
    id: String,
    file: File,
    partial: Vec<u8>,
    skipping: bool,
    offset: u64,
}

impl Drop for Transcript {
    fn drop(&mut self) {
        CLAIMS.lock().unwrap().remove(&self.path);
    }
}

const MAX_LINE: usize = 2 * 1024 * 1024;

fn session_id(row: &Value) -> Option<&str> {
    row["sessionId"]
        .as_str()
        .or_else(|| row["session_id"].as_str())
        .or_else(|| match row["type"].as_str()? {
            "session_meta" => row["payload"]["id"].as_str(),
            "session" => row["id"].as_str(),
            _ => None,
        })
}

impl Transcript {
    fn open(path: &Path) -> Option<File> {
        if !fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path).ok()?;
        file.metadata().ok()?.is_file().then_some(file)
    }

    fn claim(path: &Path, id: &str, file: File) -> Option<Self> {
        let realpath = path.canonicalize().ok()?;
        if !CLAIMS.lock().unwrap().insert(realpath.clone()) {
            return None;
        }
        Some(Self {
            path: realpath,
            id: id.to_owned(),
            file,
            partial: Vec::new(),
            skipping: false,
            offset: 0,
        })
    }

    fn read(&mut self, ledger: &mut Ledger, metrics: &mut Metrics) -> std::io::Result<()> {
        let metadata = self.file.metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let current = fs::symlink_metadata(&self.path)?;
            if current.dev() != metadata.dev() || current.ino() != metadata.ino() {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
        }
        let len = metadata.len();
        if len == self.offset {
            return Ok(());
        }
        if len < self.offset {
            // A compacted or truncated log must pass identity checks again.
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        self.file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::new((&self.file).take((MAX_LINE * 2) as u64));
        loop {
            let buf = reader.fill_buf()?;
            if buf.is_empty() {
                break;
            }
            let part = buf.split_inclusive(|&ch| ch == b'\n').next().unwrap();
            let consumed = part.len();
            let complete = part.ends_with(b"\n");
            self.skipping |= self.partial.len() + consumed > MAX_LINE;
            if !self.skipping {
                self.partial.extend_from_slice(part);
            }
            if complete {
                if !self.skipping
                    && let Ok(row) = serde_json::from_slice::<Value>(&self.partial)
                    && row["isSidechain"] != true
                    && session_id(&row).is_none_or(|id| id == self.id)
                {
                    ledger.apply(&row, metrics);
                }
                self.partial.clear();
                self.skipping = false;
            }
            self.offset += consumed as u64;
            reader.consume(consumed);
        }
        Ok(())
    }
}

enum Source {
    Dated(PathBuf),
    Folder(PathBuf),
    Kimi { home: PathBuf, offset: u64 },
}

// Kimi's wire log omits the working directory. Follow only new entries in
// the CLI's top-level index and never trust an arbitrary path from a row.
fn kimi_session(
    home: &Path,
    offset: &mut u64,
    cwd: &Path,
    expected: Option<&str>,
) -> Option<Transcript> {
    let mut index = Transcript::open(&home.join("session_index.jsonl"))?;
    let len = index.metadata().ok()?.len();
    if len <= *offset {
        *offset = len;
        return None;
    }
    index.seek(SeekFrom::Start(*offset)).ok()?;
    let mut reader = BufReader::new(index.take(64 * 1024));
    let mut buf = Vec::new();
    while reader.read_until(b'\n', &mut buf).ok()? > 0 {
        if !buf.ends_with(b"\n") {
            break;
        }
        let start = *offset;
        *offset += buf.len() as u64;
        let row = serde_json::from_slice::<Value>(&buf);
        buf.clear();
        let Ok(row) = row else {
            continue;
        };
        let (Some(id), Some(dir), Some(work)) = (
            row["sessionId"].as_str(),
            row["sessionDir"].as_str(),
            row["workDir"].as_str(),
        ) else {
            continue;
        };
        if Path::new(work) != cwd
            || row["deleted"] == true
            || id.is_empty()
            || id.len() > 256
            || expected.is_some_and(|wanted| wanted != id)
        {
            continue;
        }
        let base = home.join("sessions");
        let dir = home.join(dir);
        let Some(bucket) = dir.parent() else {
            continue;
        };
        let label = bucket
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if bucket.parent() != Some(base.as_path())
            || dir.file_name().and_then(|s| s.to_str()) != Some(id)
            || !(label.starts_with("wd_") || label.starts_with("wm_"))
        {
            continue;
        }
        let wire = dir.join("agents/main/wire.jsonl");
        let relative = wire.strip_prefix(home).ok()?;
        let mut check = home.to_path_buf();
        if relative.components().any(|part| {
            check.push(part);
            check.is_symlink()
        }) {
            continue;
        }
        if !wire.exists() {
            *offset = start;
            return None;
        }
        let Some(file) = Transcript::open(&wire) else {
            continue;
        };
        if let Some(log) = Transcript::claim(&wire, id, file) {
            *offset = start;
            return Some(log);
        }
    }
    None
}

fn confined(root: &Path, path: &Path) -> bool {
    let Ok(tail) = path.strip_prefix(root) else {
        return false;
    };
    let mut current = root.to_path_buf();
    root.is_absolute()
        && !root.is_symlink()
        && tail.components().all(|part| {
            current.push(part);
            matches!(part, std::path::Component::Normal(_)) && !current.is_symlink()
        })
}

fn source(agent: &str, cwd: &Path, profile: Option<&Path>) -> Option<Source> {
    let base = |key: &str, fallback: &str| {
        if let Some(root) = profile {
            let dir = root.join(fallback);
            return confined(root, &dir).then_some(dir);
        }
        env::var_os(key)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|root| root.join(fallback)))
    };
    let path = cwd.to_string_lossy();
    let agent = agent.to_ascii_lowercase();
    let override_var = format!(
        "STARS_{}_LOG_DIR",
        agent.to_ascii_uppercase().replace('-', "_")
    );
    if profile.is_none()
        && let Some(dir) = env::var_os(override_var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    {
        return Some(Source::Folder(dir));
    }
    match agent.as_str() {
        "codex" => Some(Source::Dated(
            base("CODEX_HOME", ".codex")?.join("sessions"),
        )),
        "kimi" => {
            let home = base("KIMI_CODE_HOME", ".kimi-code")?;
            let offset = fs::symlink_metadata(home.join("session_index.jsonl"))
                .map(|meta| meta.len())
                .unwrap_or_default();
            Some(Source::Kimi { home, offset })
        }
        "claude" | "claude-code" => {
            let encoded = path.replace(|ch: char| !ch.is_ascii_alphanumeric(), "-");
            Some(Source::Folder(
                base("CLAUDE_CONFIG_DIR", ".claude")?
                    .join("projects")
                    .join(encoded),
            ))
        }
        "pi" => {
            let encoded = path
                .trim_start_matches(['/', '\\'])
                .replace(['/', '\\', ':'], "-");
            Some(Source::Folder(
                base("PI_CODING_AGENT_DIR", ".pi/agent")?
                    .join("sessions")
                    .join(format!("--{encoded}--")),
            ))
        }
        _ => None,
    }
}

pub struct Telemetry {
    osc: Osc,
    metrics: Metrics,
    source: Option<Source>,
    profile: Option<PathBuf>,
    cwd: PathBuf,
    started: SystemTime,
    expected: Option<String>,
    bound_path: Option<PathBuf>,
    dir_times: HashMap<PathBuf, SystemTime>,
    inspected: HashMap<PathBuf, u64>,
    log: Option<Transcript>,
    ledger: Ledger,
}

impl Telemetry {
    /// Construct before spawning the PTY so stale sessions aren't candidates.
    pub fn new(agent: &str, cwd: &Path) -> Self {
        Self::for_profile(agent, cwd, None)
    }

    pub fn for_profile(agent: &str, cwd: &Path, home: Option<&Path>) -> Self {
        Self {
            osc: Osc::default(),
            metrics: Metrics::default(),
            source: source(agent, cwd, home),
            profile: home.map(Path::to_path_buf),
            cwd: cwd.to_owned(),
            started: SystemTime::now(),
            expected: None,
            bound_path: None,
            dir_times: HashMap::new(),
            inspected: HashMap::new(),
            log: None,
            ledger: Ledger::default(),
        }
    }

    /// Only a native CLI session identifier qualifies, never a Stars row id.
    #[cfg(test)]
    pub fn with_session_id(mut self, id: &str) -> Self {
        self.expected = Some(id.to_owned());
        self
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.osc.feed(bytes, &mut self.metrics);
    }

    pub fn messages(&self) -> Vec<Message> {
        self.ledger.chat.messages()
    }

    pub fn snapshot(&self) -> Metrics {
        let mut metrics = self.metrics.clone();
        if self
            .ledger
            .last_rate
            .is_some_and(|t| t.elapsed() > Duration::from_secs(8))
        {
            metrics.tps = None;
        }
        metrics
    }

    /// Background worker only. No discovery or reads for unsupported CLIs.
    pub fn poll(&mut self) {
        if self.log.is_none() {
            let Some(log) = self.discover() else {
                return;
            };
            self.metrics.transcript = Some(log.path.clone());
            self.inspected.clear();
            self.log = Some(log);
        }
        if let Some(log) = &mut self.log
            && log.read(&mut self.ledger, &mut self.metrics).is_err()
        {
            self.expected = Some(log.id.clone());
            self.bound_path = Some(log.path.clone());
            self.dir_times.clear();
            self.log = None;
            self.ledger = Ledger::default();
            self.metrics = Metrics::default();
        }
    }

    fn discover(&mut self) -> Option<Transcript> {
        let mut folders = match self.source.as_mut()? {
            Source::Kimi { home, offset } => {
                if self
                    .profile
                    .as_deref()
                    .is_some_and(|root| !confined(root, home))
                {
                    return None;
                }
                return kimi_session(home, offset, &self.cwd, self.expected.as_deref());
            }
            Source::Folder(dir) => vec![dir.clone()],
            Source::Dated(dir) => {
                let mut dates = Vec::new();
                for stamp in [self.started, SystemTime::now()] {
                    let utc = DateTime::<Utc>::from(stamp);
                    dates.push(dir.join(utc.format("%Y/%m/%d").to_string()));
                    dates.push(dir.join(utc.with_timezone(&Local).format("%Y/%m/%d").to_string()));
                }
                dates
            }
        };
        folders.sort();
        folders.dedup();
        let mut candidates = Vec::new();
        for dir in folders {
            if dir.is_symlink()
                || self
                    .profile
                    .as_deref()
                    .is_some_and(|root| !confined(root, &dir))
            {
                continue;
            }
            // Most polls before the first prompt only need to stat a known
            // project/day directory. Retry incomplete headers on file growth.
            if let Ok(time) = fs::metadata(&dir).and_then(|meta| meta.modified())
                && self.dir_times.insert(dir.clone(), time) == Some(time)
                && !self
                    .inspected
                    .iter()
                    .any(|(path, n)| path.parent() == Some(dir.as_path()) && *n != u64::MAX)
            {
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "jsonl") {
                    continue;
                }
                if let Some(bound) = &self.bound_path
                    && path.file_name() != bound.file_name()
                {
                    continue;
                }
                if matches!(&self.source, Some(Source::Dated(_)))
                    && !entry.file_name().to_string_lossy().starts_with("rollout-")
                {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let Ok(created) = meta.created().or_else(|_| meta.modified()) else {
                    continue;
                };
                if self.expected.is_none() && created < self.started {
                    continue;
                }
                if meta.len() == 0 {
                    self.inspected.insert(path, 0);
                    continue;
                }
                if self
                    .inspected
                    .get(&path)
                    .is_some_and(|n| *n == meta.len() || *n == u64::MAX)
                {
                    continue;
                }
                candidates.push((created, path, meta.len()));
            }
        }
        candidates.sort_unstable();

        // No recursion or historical replay. Limit each discovery attempt to
        // 8 * 512 KiB even when malformed files share the same directory.
        const HEADER: u64 = 512 * 1024;
        if candidates.len() > 8 {
            self.dir_times.clear();
        }
        for (_, path, size) in candidates.into_iter().take(8) {
            self.inspected
                .insert(path.clone(), if size < HEADER { size } else { u64::MAX });
            let Some(file) = Transcript::open(&path) else {
                continue;
            };
            let mut reader = BufReader::new((&file).take(HEADER));
            let mut buf = Vec::new();
            while reader.read_until(b'\n', &mut buf).unwrap_or_default() > 0 {
                if !buf.ends_with(b"\n") {
                    break;
                }
                let row = serde_json::from_slice::<Value>(&buf);
                buf.clear();
                let Ok(row) = row else { continue };
                let Some(id) = session_id(&row) else { continue };
                let Some(cwd) = row["cwd"]
                    .as_str()
                    .or_else(|| row["payload"]["cwd"].as_str())
                else {
                    continue;
                };
                self.inspected.insert(path.clone(), u64::MAX);
                if id.is_empty()
                    || id.len() > 256
                    || self
                        .expected
                        .as_ref()
                        .is_some_and(|matching| id != matching)
                    || row["isSidechain"] == true
                    || row["payload"]["source"].get("subagent").is_some()
                    || Path::new(cwd) != self.cwd
                {
                    break;
                }
                drop(reader);
                if let Some(log) = Transcript::claim(&path, id, file) {
                    return Some(log);
                } else {
                    // The other process may still be creating this session's
                    // file within the same filesystem clock tick.
                    self.dir_times.clear();
                    break;
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn fixture(dir: &Path) -> Telemetry {
        let mut t = Telemetry::new("shell", Path::new("/example"));
        t.source = Some(Source::Folder(dir.to_path_buf()));
        t.started = SystemTime::UNIX_EPOCH;
        t
    }

    #[test]
    fn recognizes_osc_across_reads_and_ignores_untrusted_titles() {
        let mut t = Telemetry::new("shell", Path::new("/"));
        for byte in b"\x1b]133;C\x07\x1b]0;token=secret\x07" {
            t.feed(&[*byte]);
        }
        assert_eq!(t.snapshot().status, "执行中");
        t.feed(b"\x1b]633;D;127\x1b");
        assert_eq!(t.snapshot().exit_code, None);
        t.feed(b"\\");
        assert_eq!(t.snapshot().exit_code, Some(127));
        t.feed(b"\x1b]9;4;4;0\x07");
        assert_eq!(t.snapshot().status, "等待输入");
        t.feed(b"\x1b]52;c;");
        t.feed(&[b'x'; 10_000]);
        t.feed(b"\x07\x1b]133;A\x07");
        assert_eq!(t.snapshot().status, "空闲");
        assert!(t.osc.data.is_empty());
    }

    #[test]
    fn protects_credentials_and_keeps_normal_diagnostics() {
        assert!(sensitive("sk-opaque-example"));
        assert!(sensitive("API_KEY=xyz"));
        assert!(sensitive("Bearer abc.de.f"));
        assert!(!sensitive("cargo test --lib"));
        let line = redact(
            r#"OPENAI_API_KEY=xyz Authorization: Bearer aaa.bbb.ccc
            HTTPS_PROXY=http://user:p4ss@localhost:9000
            {"access_token":"abc def", "password":"hunter2"} github_pat_sample9999
            sk-ant-example1234
            -----BEGIN RSA PRIVATE KEY-----
            superprivate
            -----END RSA PRIVATE KEY-----
            exit code 42"#,
        );
        for secret in [
            "xyz",
            "aaa.bbb",
            "user:p4ss",
            "abc def",
            "hunter2",
            "sample9999",
            "example1234",
            "superprivate",
        ] {
            assert!(!line.contains(secret), "{secret}");
        }
        assert!(line.contains("[REDACTED]@localhost:9000"));
        assert!(line.contains("exit code 42"));
        assert_eq!(redact("cargo test --lib"), "cargo test --lib");
    }

    #[test]
    fn codex_uses_running_totals_without_recounting_cached_input_or_reasoning() {
        let tmp = tempfile::tempdir().unwrap();
        let mut file = File::create(tmp.path().join("codex.jsonl")).unwrap();
        writeln!(
            file,
            "{}",
            json!({"type":"session_meta","payload":{"id":"one","cwd":"/example"}})
        )
        .unwrap();
        writeln!(
            file,
            "{}",
            json!({"type":"turn_context","payload":{"model":"model-A"}})
        )
        .unwrap();
        writeln!(
            file,
            "{}",
            json!({"timestamp":"2026-01-01T00:00:00Z","payload":{"type":"task_started"}})
        )
        .unwrap();
        let usage = json!({"timestamp":"2026-01-01T00:00:02Z","type":"event_msg","payload":{"type":"token_count","info":{
            "total_token_usage":{"input_tokens":200,"cached_input_tokens":90,"reasoning_output_tokens":5,"output_tokens":30,"total_tokens":230},
            "last_token_usage":{"total_tokens":120},"model_context_window":200}}});
        write!(file, "{usage}").unwrap();
        let mut t = fixture(tmp.path()).with_session_id("one");
        t.poll();
        assert_eq!(t.snapshot().model, "model-A");
        assert_eq!(t.snapshot().tokens, 0);
        writeln!(file, "\n{usage}").unwrap();
        t.poll();
        let m = t.snapshot();
        assert_eq!(
            (m.input, m.cache_read, m.output, m.tokens),
            (110, 90, 30, 230)
        );
        assert_eq!(m.context_pct, Some(60.0));
        assert_eq!(m.tps, Some(15.0));
        assert!(m.cost_usd.is_none());
        assert_eq!(
            t.log.as_ref().unwrap().offset,
            file.metadata().unwrap().len()
        );
        t.poll();
        assert_eq!(m, t.snapshot());
    }

    #[test]
    fn claude_filters_foreign_sessions_and_duplicates() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = fixture(tmp.path()).with_session_id("abc");
        let mut file = File::create(tmp.path().join("claude.jsonl")).unwrap();
        writeln!(file, "malformed").unwrap();
        writeln!(
            file,
            "{}",
            json!({"type":"user","sessionId":"abc","cwd":"/example"})
        )
        .unwrap();
        for (session, id) in [("abc", "m1"), ("abc", "m1"), ("other", "m3"), ("abc", "m2")] {
            writeln!(
                file,
                "{}",
                json!({"type":"assistant","sessionId":session,"message":{
                "id":id,"model":"claude","usage":{"input_tokens":100,"cache_read_input_tokens":50,
                    "cache_creation_input_tokens":25,"output_tokens":10}}})
            )
            .unwrap();
        }
        t.poll();
        let m = t.snapshot();
        assert_eq!(
            (m.input, m.output, m.cache_read, m.cache_write, m.tokens),
            (200, 20, 100, 50, 370)
        );
        assert_eq!(m.model, "claude");
    }

    #[test]
    fn learns_partial_headers_and_rechecks_after_compaction() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = fixture(tmp.path());
        let path = tmp.path().join("run.jsonl");
        let mut file = File::create(&path).unwrap();
        write!(file, "{{\"type\":\"session\",").unwrap();
        t.poll();
        assert!(t.log.is_none());
        writeln!(file, "\"id\":\"ok\",\"cwd\":\"/example\"}}").unwrap();
        for output in [2, 8, 8, 2] {
            writeln!(
                file,
                "{}",
                json!({"id":"same", "usage":{"output":output,"input":3}})
            )
            .unwrap();
        }
        t.poll();
        assert_eq!(t.snapshot().tokens, 11);
        fs::write(
            &path,
            "{\"type\":\"session\",\"id\":\"foreign\",\"cwd\":\"/example\"}\n",
        )
        .unwrap();
        t.poll();
        t.poll();
        assert!(t.log.is_none());
        assert_eq!(t.snapshot().tokens, 0);
    }

    #[test]
    fn active_sessions_do_not_share_transcripts_or_pick_old_workspaces() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("a.jsonl"),
            "{\"type\":\"session\",\"cwd\":\"/other\",\"id\":\"wrong\"}\n",
        )
        .unwrap();
        fs::write(
            tmp.path().join("b.jsonl"),
            "{\"type\":\"session\",\"cwd\":\"/example\",\"id\":\"ok\"}\n",
        )
        .unwrap();
        let mut a = fixture(tmp.path());
        let mut b = fixture(tmp.path());
        b.started = SystemTime::now() + Duration::from_secs(1);
        b.poll();
        assert!(b.log.is_none());
        b = fixture(tmp.path());
        a.poll();
        b.poll();
        assert_eq!(a.log.as_ref().unwrap().id, "ok");
        assert!(b.log.is_none());
        fs::write(
            tmp.path().join("c.jsonl"),
            "{\"type\":\"session\",\"cwd\":\"/example\",\"id\":\"new\"}\n",
        )
        .unwrap();
        b.poll();
        assert_eq!(b.log.as_ref().unwrap().id, "new");
    }

    #[test]
    fn kimi_follows_only_new_matching_index_rows_and_turn_usage() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_owned();
        let mut index = File::create(home.join("session_index.jsonl")).unwrap();
        let mut t = fixture(&home);
        let entry = |id: &str| {
            json!({"sessionId":id, "workDir":"/example",
            "sessionDir":home.join("sessions/wd_demo").join(id)})
        };
        writeln!(index, "{}", entry("old")).unwrap();
        t.source = Some(Source::Kimi {
            home: home.clone(),
            offset: index.metadata().unwrap().len(),
        });
        writeln!(index, "{}", json!({"sessionId":"bad","workDir":"/example","sessionDir":home.join("outside/wd_demo/bad")})).unwrap();
        writeln!(index, "{}", entry("active")).unwrap();
        t.poll();
        assert!(t.log.is_none());
        let path = home.join("sessions/wd_demo/active/agents/main");
        fs::create_dir_all(&path).unwrap();
        let mut wire = File::create(path.join("wire.jsonl")).unwrap();
        for scope in ["turn", "session"] {
            writeln!(
                wire,
                "{}",
                json!({"type":"usage.record","usageScope":scope,"model":"kimi",
                "usage":{"inputOther":100,"output":20,"inputCacheRead":11,"inputCacheCreation":2}})
            )
            .unwrap();
        }
        t.poll();
        assert_eq!(t.snapshot().tokens, 133);
        assert_eq!(t.log.as_ref().unwrap().id, "active");
    }

    #[test]
    fn pi_handles_a_large_tool_record_and_only_displays_native_costs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut file = File::create(tmp.path().join("pi.jsonl")).unwrap();
        writeln!(
            file,
            "{}",
            json!({"type":"session","cwd":"/example","id":"pi-1"})
        )
        .unwrap();
        file.write_all(&vec![b'x'; MAX_LINE + 1]).unwrap();
        writeln!(file, "\n{}", json!({"type":"message","id":"msg-1","message":{"role":"assistant",
            "model":"some-model","usage":{"input":10,"output":20,"cacheRead":4,"cacheWrite":7,"cost":{"total":0.33}}}})).unwrap();
        let mut t = fixture(tmp.path());
        t.poll();
        assert_eq!(t.snapshot().tokens, 41);
        assert_eq!(t.snapshot().cost_usd, Some(0.33));
    }
}

#[cfg(test)]
mod beta {
    use super::*;
    use serde_json::json;
    #[test]
    fn fork_history_quota_and_response() {
        let mut t = Telemetry::new("shell", Path::new("/demo"));
        for v in [
            json!({"timestamp":100,"type":"session_meta","payload":{"forked_from_id":"p"}}),
            json!({"timestamp":50,"payload":{"info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":50,"output_tokens":18}}}}),
            json!({"timestamp":101,"payload":{"type":"user_message","message":"hello"}}),
            json!({"timestamp":104,"payload":{"type":"agent_message","message":"hi"}}),
            json!({"timestamp":110,"payload":{"model":"sonnet-xhigh","rate_limits":{"primary":{"window_minutes":300,"used_percent":14.5,"resets_at":1900000000},"secondary":{"window_minutes":10080,"used_percent":38,"resets_at":1900000123000i64}},"info":{"total_token_usage":{"input_tokens":132,"cached_input_tokens":60,"output_tokens":25}}}}),
        ] {
            t.ledger.apply(&v, &mut t.metrics);
        }
        let m = t.snapshot();
        assert_eq!(m.model, "sonnet");
        assert_eq!(m.effort, "xhigh");
        assert_eq!(m.tokens, 39);
        assert_eq!(m.cache_read, 10);
        assert_eq!(m.response_ms, Some(3));
        assert_eq!(t.messages().len(), 2);
        assert_eq!(m.five_hour.unwrap().used_pct, 14.5);
        assert_eq!(m.seven_day.unwrap().resets_at, 1900000123);
    }
    #[test]
    fn isolated_profile_respects_config_root_and_rejects_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let cwd = Path::new("/test");
        let t = Telemetry::for_profile("claude", cwd, Some(&root));
        assert!(
            matches!(t.source,Some(Source::Folder(path)) if path==root.join(".claude/projects/-test"))
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, root.join(".codex")).unwrap();
            assert!(
                Telemetry::for_profile("codex", cwd, Some(&root))
                    .source
                    .is_none()
            );
        }
    }
}
