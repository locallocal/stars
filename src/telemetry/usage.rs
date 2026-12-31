//! Convert native usage reports into per-launch totals. Only the transcript
//! projection keeps chat content. Its lifetime matches the counters.
use crate::{
    redaction::redact,
    session::{Message, Metrics, Quota},
    transcript::{Chat, timestamp},
};
use chrono::DateTime;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Ledger {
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
    pub(super) fn apply(&mut self, row: &Value, m: &mut Metrics) {
        let payload = row.get("payload").unwrap_or(row);
        let message = payload.get("message").unwrap_or(payload);
        let kind = payload["type"].as_str().unwrap_or_default();
        let stamp = timestamp(row);
        self.chat.apply(row);
        if self.inherited_row(payload, stamp) {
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

        read_model(payload, message, m);
        if let Some(usage) = payload
            .pointer("/info/total_token_usage")
            .filter(|u| u.is_object())
        {
            self.apply_totals(payload, usage, m);
        } else if let Some(usage) = message.get("usage").filter(|u| u.is_object()) {
            if !self.apply_turn(row, message, usage, kind, m) {
                return;
            }
        } else {
            return;
        }

        self.update_rate(m, stamp);
    }

    fn update_rate(&mut self, m: &mut Metrics, stamp: Option<i64>) {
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

    fn inherited_row(&mut self, payload: &Value, stamp: Option<i64>) -> bool {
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
            return true;
        }
        false
    }

    fn apply_totals(&mut self, payload: &Value, usage: &Value, m: &mut Metrics) {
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
    }

    fn apply_turn(
        &mut self,
        row: &Value,
        message: &Value,
        usage: &Value,
        kind: &str,
        m: &mut Metrics,
    ) -> bool {
        if message["role"].as_str().is_some_and(|r| r != "assistant") {
            return false;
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
            if kind != "usage.record" || row["usageScope"].as_str().is_some_and(|s| s != "turn") {
                return false;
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
        let (previous, previous_cost) = match id.filter(|id| id.len() <= 256 && !id.is_empty()) {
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
        true
    }

    pub(super) fn messages(&self) -> Vec<Message> {
        self.chat.messages()
    }

    pub(super) fn snapshot(&self, metrics: &Metrics) -> Metrics {
        let mut snapshot = metrics.clone();
        if self
            .last_rate
            .is_some_and(|t| t.elapsed() > Duration::from_secs(8))
        {
            snapshot.tps = None;
        }
        snapshot
    }
}

fn read_model(payload: &Value, message: &Value, m: &mut Metrics) {
    if let Some(model) = message["model"]
        .as_str()
        .or_else(|| message.pointer("/model/id").and_then(Value::as_str))
        .or_else(|| payload["modelId"].as_str())
        .filter(|s| {
            !s.is_empty() && *s != "<synthetic>" && s.len() <= 256 && !s.contains(char::is_control)
        })
    {
        let (base, effort) = model
            .rsplit_once('-')
            .filter(|(_, e)| matches!(*e, "xhigh" | "high" | "medium" | "low" | "minimal" | "max"))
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
        !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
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
