//! Evaluate calendar rules in the system time zone, storing due times as UTC
//! seconds. The original DTSTART must survive pauses and restarts for COUNT,
//! INTERVAL and BYDAY to keep their meaning.
use anyhow::{Context, Result, ensure};
use chrono::{Local, TimeZone};
use croner::Cron;
use rrule::{Frequency, RRule, RRuleSet, Tz, Unvalidated};

pub const PRESETS: [(&str, &str, &str); 4] = [
    ("hourly", "每小时整点", "0 * * * *"),
    ("daily", "每天 09:00", "0 9 * * *"),
    ("weekdays", "工作日 09:00", "0 9 * * 1-5"),
    ("weekly", "周一 09:00", "0 9 * * 1"),
];

pub const TRIGGERS: [(&str, &str); 5] = [
    ("github.pr", "GitHub PR 开启"),
    ("github.ci", "CI 失败"),
    ("linear.assigned", "Linear 指派"),
    ("jira.assigned", "Jira 指派"),
    ("webhook", "本地 Webhook"),
];

pub fn normalize(rule: &str) -> Result<String> {
    let rule = rule.trim();
    ensure!(
        !rule.is_empty() && rule.len() <= 512 && !rule.contains(char::is_control),
        "请输入有效触发规则"
    );
    if let Some((_, _, cron)) = PRESETS.iter().find(|(key, _, _)| *key == rule) {
        return Ok((*cron).to_owned());
    }
    if let Some(kind) = rule.strip_prefix("event:") {
        ensure!(TRIGGERS.iter().any(|(key, _)| *key == kind), "未知事件类型");
        return Ok(rule.to_owned());
    }
    let rule = rule.to_ascii_uppercase();
    if let Some(parts) = rule
        .strip_prefix("RRULE:")
        .or_else(|| rule.starts_with("FREQ=").then_some(rule.as_str()))
    {
        ensure!(
            parts.is_ascii() && !parts.is_empty(),
            "请输入 RRULE，例如 FREQ=DAILY;BYHOUR=9;BYMINUTE=0"
        );
        let parsed: RRule<Unvalidated> = parts.parse().context("RRULE 格式错误")?;
        ensure!(
            parsed.get_freq() != Frequency::Secondly
                && parsed.get_interval() > 0
                && !parts
                    .split(';')
                    .any(|s| s.starts_with("BYSECOND=") && s != "BYSECOND=0"),
            "自动化执行间隔至少为一分钟，请勿设置秒级触发"
        );
        return Ok(format!("RRULE:{parts}"));
    }
    ensure!(
        rule.split_whitespace().count() == 5,
        "请输入五段 Cron 表达式，例如 0 9 * * 1-5"
    );
    rule.parse::<Cron>().context("Cron 格式错误")?;
    Ok(rule.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub fn next(rule: &str, anchor: i64, after: i64) -> Result<Option<i64>> {
    if rule.starts_with("event:") {
        return Ok(None);
    }
    let current = Local
        .timestamp_opt(after, 0)
        .single()
        .context("时间超出范围")?;
    if let Some(rrule) = rule.strip_prefix("RRULE:") {
        let zone = Tz::Local(Local);
        let start = zone
            .timestamp_opt(anchor, 0)
            .single()
            .context("起始时间无效")?;
        let after = zone
            .timestamp_opt(after + 1, 0)
            .single()
            .context("时间超出范围")?;
        let rule = rrule.parse::<RRule<Unvalidated>>()?.validate(start)?;
        let result = RRuleSet::new(start).rrule(rule).after(after).all(1);
        ensure!(
            !result.dates.is_empty() || !result.limited,
            "RRULE 搜索超限，请简化规则"
        );
        Ok(result.dates.first().map(|date| date.timestamp()))
    } else {
        let next = rule
            .parse::<Cron>()?
            .find_next_occurrence(&current, false)?;
        Ok(Some(next.timestamp()))
    }
}

pub fn label(rule: &str) -> &str {
    if let Some(kind) = rule.strip_prefix("event:") {
        return TRIGGERS
            .iter()
            .find(|(key, _)| *key == kind)
            .map_or(kind, |(_, title)| *title);
    }
    PRESETS
        .iter()
        .find(|(_, _, expr)| *expr == rule)
        .map_or(rule, |(_, title, _)| *title)
}

pub fn time(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map_or_else(|| "—".into(), |date| date.format("%m-%d %H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_weekdays_and_finite_rrules() -> Result<()> {
        let fri = Local
            .with_ymd_and_hms(2026, 1, 9, 9, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        let mon = Local
            .with_ymd_and_hms(2026, 1, 12, 9, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        assert_eq!(next(&normalize("weekdays")?, fri, fri)?, Some(mon));
        let rule = normalize("freq=weekly;BYDAY=FR,MO;COUNT=2")?;
        assert_eq!(next(&rule, fri, fri - 1)?, Some(fri));
        assert_eq!(next(&rule, fri, fri)?, Some(mon));
        assert_eq!(next(&rule, fri, mon)?, None);
        for bad in [
            "* * * * * *",
            "* * *",
            "66 25 * * *",
            "RRULE:FREQ=SECONDLY",
            "FREQ=HOURLY;BYSECOND=1,5",
            "event:unknown",
        ] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
        Ok(())
    }
}
