//! Calendar aggregation for the charts and the annual ticket.
use super::{Bucket, Metric, NaiveDate, Period, State, TimeDelta, recorded_program_name};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Stats {
    runs: BTreeMap<i64, (i64, i64, Option<i64>, Option<u64>)>,
    agents: BTreeSet<String>,
    counted: BTreeSet<i64>,
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) read: u64,
    pub(super) write: u64,
    pub(super) usd: Option<f64>,
    pub(super) missing_cost: bool,
}

impl Stats {
    fn record(&mut self, b: &Bucket) {
        self.runs
            .insert(b.run, (b.start, b.stop, b.exit, b.response));
        if b.agent != "shell" {
            self.agents.insert(b.agent.clone());
        }
        if b.tokens() > 0 || b.agent == "shell" {
            self.counted.insert(b.run);
        }
        self.input += b.input;
        self.output += b.output;
        self.read += b.read;
        self.write += b.write;
        if let Some(v) = b.cost {
            *self.usd.get_or_insert(0.) += v;
        } else if b.tokens() > 0 {
            self.missing_cost = true;
        }
    }

    pub(super) fn sessions(&self) -> usize {
        self.runs.len()
    }

    pub(super) fn agents(&self) -> usize {
        self.agents.len()
    }

    pub(super) fn coverage_mark(&self) -> Option<&'static str> {
        (self.counted.len() < self.sessions()).then_some(if self.counted.is_empty() {
            "/"
        } else {
            "·"
        })
    }

    pub(super) fn tokens(&self) -> u64 {
        self.input + self.output + self.read + self.write
    }

    pub(super) fn metric(&self, key: Metric) -> f64 {
        match key {
            Metric::Cost => self.usd.unwrap_or_default(),
            Metric::Sessions => self.sessions() as f64,
            Metric::Tokens => self.tokens() as f64,
        }
    }

    pub(super) fn cost(&self) -> String {
        self.usd.map_or_else(
            || "—".into(),
            |v| format!("${v:.2}{}", if self.missing_cost { "*" } else { "" }),
        )
    }

    pub(super) fn hit(&self) -> String {
        let total = self.input + self.read + self.write;
        if total == 0 {
            "—".into()
        } else {
            format!("{:.1}%", 100. * self.read as f64 / total as f64)
        }
    }

    pub(super) fn kpis(&self) -> [String; 3] {
        let mut ms = 0u128;
        let mut timed = 0;
        let mut done = 0;
        let mut ok = 0;
        let mut ticks = Vec::new();
        for &(start, end, exit, response) in self.runs.values() {
            if let Some(value) = response {
                ms += value as u128;
                timed += 1;
            }
            if let Some(code) = exit {
                done += 1;
                ok += i32::from(code == 0);
            }
            ticks.push((start, 1));
            ticks.push((end.max(start + 1), -1));
        }
        ticks.sort_unstable();
        let mut peak = 0;
        let mut active = 0;
        for (_, delta) in ticks {
            active += delta;
            peak = peak.max(active);
        }
        [
            ms.checked_div(timed)
                .map_or_else(|| "—".into(), |avg| format!("{avg} ms")),
            if done > 0 {
                format!("{:.1}%", 100. * ok as f64 / done as f64)
            } else {
                "—".into()
            },
            peak.to_string(),
        ]
    }
}

pub(super) struct Report {
    pub(super) days: BTreeMap<NaiveDate, Stats>,
    pub(super) models: BTreeMap<String, Stats>,
    pub(super) period: Stats,
    pub(super) year: Stats,
    pub(super) start: NaiveDate,
    pub(super) end: NaiveDate,
    pub(super) today: NaiveDate,
    pub(super) active_days: usize,
    pub(super) options: [BTreeSet<String>; 5],
}

impl Period {
    fn bounds(self, data: &[Bucket], today: NaiveDate) -> (NaiveDate, NaiveDate) {
        let start = match self {
            Self::Overview => data
                .first()
                .and_then(|b| NaiveDate::parse_from_str(&b.day, "%Y-%m-%d").ok())
                .unwrap_or(today)
                .min(today),
            Self::Today => today,
            Self::Yesterday => today - TimeDelta::days(1),
            Self::Week => today - TimeDelta::days(6),
            Self::Month => today - TimeDelta::days(29),
            Self::Year => today - TimeDelta::days(364),
        };
        (
            start,
            if self == Self::Yesterday {
                start
            } else {
                today
            },
        )
    }
}

impl Report {
    pub(super) fn new(data: &[Bucket], state: &State, today: NaiveDate) -> Self {
        let (start, end) = state.period.bounds(data, today);
        let mut report = Self {
            days: BTreeMap::new(),
            models: BTreeMap::new(),
            period: Stats::default(),
            year: Stats::default(),
            start,
            end,
            today,
            active_days: 0,
            options: Default::default(),
        };
        for b in data {
            report.record(b, state);
        }
        report.active_days = report
            .days
            .range(today - TimeDelta::days(364)..=today)
            .count();
        report
    }

    fn record(&mut self, b: &Bucket, state: &State) {
        let Ok(day) = NaiveDate::parse_from_str(&b.day, "%Y-%m-%d") else {
            return;
        };
        let profile = b.profile.to_string();
        let bot = b.bot.map(|id| id.to_string()).unwrap_or_default();
        let values = [b.agent.as_str(), &b.root, &profile, &b.model, &bot];
        for (k, v) in values.iter().enumerate() {
            if !v.is_empty() {
                self.options[k].insert(v.to_string());
            }
        }
        if state
            .filters
            .iter()
            .zip(values)
            .any(|(choice, v)| choice.as_deref().is_some_and(|s| s != v))
        {
            return;
        }
        self.days.entry(day).or_default().record(b);
        if (self.start..=self.end).contains(&day) {
            self.period.record(b);
        }
        if day > self.today - TimeDelta::days(365) && day <= self.today {
            self.year.record(b);
        }
        // The zero-valued launch seed counts an active session but must
        // not appear as an extra model next to its billed samples.
        if state.day == Some(day) && !(b.model.is_empty() && b.tokens() == 0 && b.cost.is_none()) {
            let model = if b.model.is_empty() {
                recorded_program_name(&b.agent).to_owned()
            } else {
                b.model.clone()
            };
            self.models.entry(model).or_default().record(b);
        }
    }

    pub(super) fn peak(&self, first: NaiveDate, last: NaiveDate, metric: Metric) -> f64 {
        self.days
            .range(first..=last)
            .map(|(_, day)| day.metric(metric))
            .fold(0., f64::max)
    }

    pub(super) fn ticket(&self) -> String {
        tr!(
            "✦ Stars · 年度用量报告\n{0} – {1}\n活跃 {2} 天 · {3} 次会话 · {4} 个 Agent\n{5} Token · 输入 {6} · 输出 {7} · 缓存读 {8} / 写 {9}\n缓存命中 {10} · 已上报费用 {11}\n每个 Agent，各在其位。",
            super::display_date(self.today - TimeDelta::days(364)),
            super::display_date(self.today),
            self.active_days,
            self.year.sessions(),
            self.year.agents(),
            self.year.tokens(),
            self.year.input,
            self.year.output,
            self.year.read,
            self.year.write,
            self.year.hit(),
            self.year.cost()
        )
    }
}
