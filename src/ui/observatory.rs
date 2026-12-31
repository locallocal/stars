//! Native observatory. Every value comes from observed launch intervals,
//! minute-ledger deltas or a current local host sample. No guessed prices.
use super::*;
use crate::ledger::{Bucket, Limits};
use chrono::{Datelike, Local, NaiveDate, TimeDelta};
use std::collections::{BTreeMap, BTreeSet};

const PERIODS: [&str; 6] = ["概览", "今天", "昨天", "7 天", "30 天", "1 年"];
const FIELDS: [&str; 4] = ["全部 Agent", "全部项目", "全部账号", "全部模型"];
const METRICS: [&str; 3] = ["Token", "费用", "会话"];
const HEAT: [u32; 7] = [
    0x20293b, 0x15404f, 0x146579, 0x1593a2, 0x26beb4, 0x87caa6, 0xf5ad37,
];
const INPUT: u32 = 0x637d9e;

#[derive(Default)]
pub(super) struct State {
    pub(super) visible: bool,
    period: Option<usize>,
    metric: usize,
    filters: [Option<String>; 4],
    menu: Option<usize>,
    day: Option<NaiveDate>,
    page: i64,
    copied: bool,
}

#[derive(Clone)]
pub(super) enum Action {
    Period(usize),
    Metric(usize),
    Menu(usize),
    Pick(usize, Option<String>),
    Reset,
    Page(i64),
    Day(NaiveDate),
    Refresh,
    Copy(String),
    Back,
}

#[derive(Default)]
struct Stats {
    runs: BTreeMap<i64, (i64, i64, Option<i64>, Option<u64>)>,
    agents: BTreeSet<String>,
    counted: BTreeSet<i64>,
    input: u64,
    output: u64,
    read: u64,
    write: u64,
    usd: Option<f64>,
    missing_cost: bool,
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
    fn tokens(&self) -> u64 {
        self.input + self.output + self.read + self.write
    }
    fn metric(&self, key: usize) -> f64 {
        match key {
            1 => self.usd.unwrap_or_default(),
            2 => self.runs.len() as f64,
            _ => self.tokens() as f64,
        }
    }
    fn cost(&self) -> String {
        self.usd.map_or_else(
            || "—".into(),
            |v| format!("${v:.2}{}", if self.missing_cost { "*" } else { "" }),
        )
    }
    fn hit(&self) -> String {
        let total = self.input + self.read + self.write;
        if total == 0 {
            "—".into()
        } else {
            format!("{:.1}%", 100. * self.read as f64 / total as f64)
        }
    }
    fn kpis(&self) -> [String; 3] {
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

struct Report {
    days: BTreeMap<NaiveDate, Stats>,
    models: BTreeMap<String, Stats>,
    period: Stats,
    year: Stats,
    start: NaiveDate,
    end: NaiveDate,
    today: NaiveDate,
    active_days: usize,
    options: [BTreeSet<String>; 4],
}

impl Report {
    fn new(data: &[Bucket], state: &State, today: NaiveDate) -> Self {
        let first = data
            .first()
            .and_then(|b| NaiveDate::parse_from_str(&b.day, "%Y-%m-%d").ok())
            .unwrap_or(today);
        let ago = match state.period.unwrap_or(3) {
            0 => (today - first).num_days().max(0),
            1 => 0,
            2 => 1,
            3 => 6,
            4 => 29,
            _ => 364,
        };
        let end = today - TimeDelta::days(i64::from(state.period == Some(2)));
        let start = today - TimeDelta::days(ago);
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
            let Ok(day) = NaiveDate::parse_from_str(&b.day, "%Y-%m-%d") else {
                continue;
            };
            let profile = b.profile.to_string();
            let values = [b.agent.as_str(), &b.root, &profile, &b.model];
            for (k, v) in values.iter().enumerate() {
                if !v.is_empty() {
                    report.options[k].insert(v.to_string());
                }
            }
            if state
                .filters
                .iter()
                .zip(values)
                .any(|(choice, v)| choice.as_deref().is_some_and(|s| s != v))
            {
                continue;
            }
            report.days.entry(day).or_default().record(b);
            if (start..=end).contains(&day) {
                report.period.record(b);
            }
            if day > today - TimeDelta::days(365) && day <= today {
                report.year.record(b);
            }
            // The zero-valued launch seed counts an active session but must
            // not appear as an extra model next to its billed samples.
            if state.day == Some(day)
                && !(b.model.is_empty() && b.tokens() == 0 && b.cost.is_none())
            {
                let model = if b.model.is_empty() {
                    preset(&b.agent).name.to_owned()
                } else {
                    b.model.clone()
                };
                report.models.entry(model).or_default().record(b);
            }
        }
        report.active_days = report
            .days
            .range(today - TimeDelta::days(364)..=today)
            .count();
        report
    }
    fn ticket(&self) -> String {
        format!(
            "✦ Stars · 年度票根\n{} – {}\n活跃 {} 天 · {} 次会话 · {} 个 Agent\n{} Token · 输入 {} · 输出 {} · 缓存读 {} / 写 {}\n缓存命中 {} · 已上报费用 {}\nEvery agent in orbit.",
            self.today - TimeDelta::days(364),
            self.today,
            self.active_days,
            self.year.runs.len(),
            self.year.agents.len(),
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

fn panel() -> Div {
    col()
        .min_w_0()
        .flex_shrink_0()
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(12.))
        .p(px(16.))
        .gap(px(10.))
}
fn heading(title: &str) -> Div {
    label(title.to_owned(), MAIN, 14.).font_weight(FontWeight::SEMIBOLD)
}
fn number(value: u64) -> String {
    if value == 0 {
        "0".into()
    } else {
        compact(value)
    }
}
fn swatch(color: u32, title: &str) -> Div {
    row()
        .gap(px(5.))
        .child(div().size(px(7.)).rounded(px(2.)).bg(rgb(color)))
        .child(label(title.to_owned(), SUB, 11.))
}
fn countdown(end: i64, now: i64) -> String {
    let secs = end - now;
    if end == 0 {
        "—".into()
    } else if secs <= 0 {
        "待刷新".into()
    } else if secs >= 86400 {
        format!("{}天 {}h", secs / 86400, secs % 86400 / 3600)
    } else {
        format!(
            "{:02}:{:02}:{:02}",
            secs / 3600,
            secs % 3600 / 60,
            secs % 60
        )
    }
}

impl Workspace {
    pub(super) fn obs_action(&mut self, action: Action, cx: &mut Cx) {
        let old = self.obs.menu.take();
        self.obs.copied = false;
        match action {
            Action::Period(k) => {
                self.obs.period = Some(k);
                self.obs.day = None;
                self.obs.page = 0;
            }
            Action::Metric(k) => self.obs.metric = k,
            Action::Menu(k) => self.obs.menu = (old != Some(k)).then_some(k),
            Action::Pick(k, value) => {
                self.obs.filters[k] = value;
                self.obs.day = None;
            }
            Action::Reset => {
                self.obs.filters = Default::default();
                self.obs.day = None;
                self.obs.page = 0;
            }
            Action::Day(day) => self.obs.day = (self.obs.day != Some(day)).then_some(day),
            Action::Page(delta) => {
                self.obs.page = (self.obs.page + delta).max(0);
                self.obs.day = None;
            }
            Action::Refresh => self.send(Cmd::Dashboard),
            Action::Copy(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.obs.copied = true;
            }
            Action::Back => {
                if old.is_none() && self.obs.day.take().is_none() {
                    self.obs.visible = false;
                }
            }
        }
        cx.notify();
    }
    pub(super) fn obs_key(&mut self, key: &str, cx: &mut Cx) {
        let a = match key {
            "1" | "2" | "3" | "4" | "5" | "6" => Action::Period(key.as_bytes()[0] as usize - 49),
            "t" | "T" => Action::Metric(0),
            "c" | "C" => Action::Metric(1),
            "s" | "S" => Action::Metric(2),
            "r" | "R" => Action::Refresh,
            "escape" | "esc" => Action::Back,
            _ => return,
        };
        self.obs_action(a, cx);
    }
    fn filter_name(&self, k: usize, value: &str) -> String {
        match k {
            0 => preset(value).name.to_owned(),
            1 => name(Path::new(value)),
            2 => self.profile_label(value.parse().unwrap_or_default()),
            _ => value.into(),
        }
    }

    fn controls(&self, r: &Report, width: f32, cx: &Cx) -> Div {
        let mut head = row()
            .gap(px(9.))
            .child(icon("logo", GOLD, 22.))
            .child(label("Observatory", MAIN, 19.).font_weight(FontWeight::SEMIBOLD));
        if width > 900. {
            head = head.child(label(
                format!(
                    "{} 次会话  ·  {} 个 Agent",
                    r.period.runs.len(),
                    r.period.agents.len()
                ),
                SUB,
                12.,
            ));
        }
        let mut periods = row()
            .gap(px(2.))
            .rounded(px(8.))
            .p(px(3.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(BORDER));
        for (i, name) in PERIODS.iter().enumerate() {
            let active = i == self.obs.period.unwrap_or(3);
            periods = periods.child(
                self.button(("obs-period", i), Act::Obs(Action::Period(i)), cx)
                    .h(px(25.))
                    .px(px(if width < 820. { 7. } else { 12. }))
                    .when(active, |d| d.bg(rgb(0x293347)))
                    .child(label(*name, if active { MAIN } else { SUB }, 12.)),
            );
        }
        head = head
            .child(grow())
            .child(periods)
            .child(self.glyph("obs-refresh", "reload", Act::Obs(Action::Refresh), cx))
            .child(self.glyph("obs-close", "x", Act::Dashboard, cx));
        let mut bar = row().gap(px(7.));
        for (k, default) in FIELDS.iter().enumerate() {
            let title = self.obs.filters[k]
                .as_ref()
                .map(|s| self.filter_name(k, s))
                .unwrap_or_else(|| default.to_string());
            let on = self.obs.menu == Some(k) || self.obs.filters[k].is_some();
            bar = bar.child(
                self.button(("obs-menu", k), Act::Obs(Action::Menu(k)), cx)
                    .bg(rgb(SURFACE))
                    .border_1()
                    .border_color(rgb(if on { GOLD } else { LINE }))
                    .child(label(
                        cut(&title, if width < 900. { 11 } else { 19 }),
                        if on { GOLD } else { SUB },
                        12.,
                    ))
                    .child(icon("down", SUB, 11.)),
            );
        }
        if self.obs.filters.iter().any(Option::is_some) {
            bar = bar.child(
                self.button("obs-reset", Act::Obs(Action::Reset), cx)
                    .child(label("清除", GOLD, 12.)),
            );
        }
        if width > 1100. {
            bar = bar.child(grow()).child(mono(
                "1–6 周期   T/C/S 指标   R 刷新   Esc 返回",
                MUTED,
                11.,
            ));
        }
        let mut controls = col().gap(px(10.)).flex_shrink_0().child(head).child(bar);
        if let Some(k) = self.obs.menu {
            let mut menu = col()
                .id("obs-options")
                .overflow_y_scroll()
                .max_h(px(176.))
                .w_full()
                .p(px(5.))
                .rounded(px(8.))
                .bg(rgb(RAISED));
            for (i, value) in std::iter::once(None)
                .chain(r.options[k].iter().cloned().map(Some))
                .enumerate()
            {
                let selected = self.obs.filters[k] == value;
                let title = match value.as_deref() {
                    Some(s) if k == 1 => s.to_string(),
                    Some(s) => self.filter_name(k, s),
                    None => FIELDS[k].to_string(),
                };
                menu = menu.child(
                    self.button(("obs-pick", i), Act::Obs(Action::Pick(k, value)), cx)
                        .child(label(title, if selected { GOLD } else { MAIN }, 12.).truncate())
                        .when(selected, |d| d.child(icon("check", GOLD, 13.))),
                );
            }
            controls = controls.child(menu);
        }
        controls
    }

    fn heatmap(&self, r: &Report, width: f32, cx: &Cx) -> Div {
        let today = r.today;
        let first = today - TimeDelta::days(364 + today.weekday().num_days_from_monday() as i64);
        let peak = r
            .days
            .range(first..=today)
            .map(|(_, s)| s.metric(self.obs.metric))
            .fold(0f64, f64::max);
        let mut grid = row().items_end().gap(px(2.)).flex_1().min_w_0();
        let mut names = col().gap(px(2.)).mr(px(3.));
        for n in ["一", "", "三", "", "五", "", "日"] {
            names = names.child(label(n, MUTED, 9.).h(px(11.)).line_height(px(11.)));
        }
        grid = grid.child(names);
        for week in 0..53 {
            let mut column = col().flex_1().min_w_0().gap(px(2.));
            let monday = first + TimeDelta::weeks(week);
            let month = if (1..=7).contains(&monday.day()) && week < 52 {
                monday.format("%m").to_string()
            } else {
                String::new()
            };
            column = column.child(mono(month, MUTED, 9.).h(px(14.)).line_height(px(14.)));
            for i in 0..7 {
                let date = monday + TimeDelta::days(i);
                let s = r.days.get(&date);
                let value = s.map_or(0., |d| d.metric(self.obs.metric));
                let level = if value <= 0. {
                    0
                } else {
                    (value / peak).sqrt().mul_add(5., 1.).round().clamp(1., 6.) as usize
                };
                let mut cell = div()
                    .relative()
                    .h(px(11.))
                    .w_full()
                    .rounded(px(2.))
                    .bg(rgb(if date > today { SURFACE } else { HEAT[level] }));
                if let Some(d) = s {
                    if d.counted.len() < d.runs.len() {
                        cell = cell.child(
                            label(if d.counted.is_empty() { "/" } else { "·" }, MAIN, 10.)
                                .line_height(px(10.))
                                .text_center(),
                        );
                    }
                    cell = cell.when(self.obs.day == Some(date), |c| {
                        c.border_1().border_color(rgb(MAIN))
                    });
                }
                if date <= today {
                    let element = self
                        .button(
                            ("obs-date", (week * 7 + i) as usize),
                            Act::Obs(Action::Day(date)),
                            cx,
                        )
                        .p_0()
                        .w_full()
                        .h(px(11.))
                        .rounded(px(2.))
                        .child(cell.hover(|b| b.opacity(0.55)));
                    column = column.child(element);
                } else {
                    column = column.child(cell);
                }
            }
            grid = grid.child(column);
        }
        let mut legend = row().gap(px(3.)).child(label("少", MUTED, 10.));
        for color in HEAT {
            legend = legend.child(div().size(px(9.)).rounded(px(2.)).bg(rgb(color)));
        }
        legend = legend.child(label("多", MUTED, 10.));
        let mut line = row().gap(px(18.));
        let title = col()
            .gap(px(9.))
            .child(heading("年度活跃度"))
            .child(mono(format!("{} 天", r.active_days), MAIN, 24.).font_weight(FontWeight::MEDIUM))
            .child(legend);
        if width > 1110. {
            line = line.child(title);
        }
        line = line.child(grid);
        let mut kpis = if width > 950. {
            col().w(px(163.)).gap(px(11.))
        } else {
            row().w_full().gap(px(15.))
        };
        for (i, (value, label_text)) in r
            .period
            .kpis()
            .iter()
            .zip(["平均响应", "成功率", "峰值并发"])
            .enumerate()
        {
            kpis = kpis.child(
                row()
                    .flex_1()
                    .gap(px(7.))
                    .child(label(label_text, SUB, 11.))
                    .child(grow())
                    .child(mono(value.clone(), [MAIN, GREEN, BLUE][i], 13.)),
            );
        }
        let mut card = panel().child(
            row()
                .gap(px(8.))
                .child(icon("activity", BLUE, 16.))
                .child(heading("Every orbit recorded"))
                .when(width <= 1110., |d| {
                    d.child(label(format!("近一年活跃 {} 天", r.active_days), SUB, 11.))
                })
                .child(grow())
                .child(label(
                    format!(
                        "按 {} 着色    / 缺失    · 部分采集",
                        METRICS[self.obs.metric]
                    ),
                    MUTED,
                    11.,
                )),
        );
        if width > 950. {
            card = card.child(line.child(kpis));
        } else {
            card = card.child(line).child(kpis);
        }
        card
    }

    fn usage(&self, r: &Report, cx: &Cx) -> Div {
        let s = &r.period;
        let mut head = row().gap(px(3.)).child(heading("每日用量")).child(grow());
        for (k, title) in METRICS.iter().enumerate() {
            let on = self.obs.metric == k;
            head = head.child(
                self.button(("obs-metric", k), Act::Obs(Action::Metric(k)), cx)
                    .h(px(24.))
                    .px(px(8.))
                    .when(on, |d| d.bg(rgb(0x293347)))
                    .child(label(*title, if on { MAIN } else { SUB }, 11.)),
            );
        }
        let total = match self.obs.metric {
            1 => s.cost(),
            2 => format!("{} 次", s.runs.len()),
            _ => format!("{} tok", number(s.tokens())),
        };
        let summary = row()
            .gap(px(11.))
            .child(mono(total, MAIN, 21.).font_weight(FontWeight::MEDIUM))
            .child(grow())
            .child(
                label(format!("缓存命中 {}", s.hit()), GREEN, 11.)
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .bg(rgb(0x112e2b)),
            );
        let page = self.obs.page.min((r.end - r.start).num_days() / 30);
        let right = r.end - TimeDelta::days(page * 30);
        let left = (right - TimeDelta::days(29)).max(r.start);
        let days = (right - left).num_days() + 1;
        let peak = r
            .days
            .range(left..=right)
            .map(|(_, d)| d.metric(self.obs.metric))
            .fold(0., f64::max);
        let range = format!("{} – {}", left.format("%m/%d"), right.format("%m/%d"));
        let mut nav = row().gap(px(5.)).child(label(range, SUB, 11.));
        if left > r.start {
            nav = nav.child(self.glyph("older", "back", Act::Obs(Action::Page(1)), cx));
        }
        if page > 0 {
            nav = nav.child(self.glyph("newer", "right", Act::Obs(Action::Page(-1)), cx));
        }
        nav = nav.child(grow());
        if self.obs.metric == 0 {
            nav = nav
                .child(swatch(INPUT, "输入"))
                .child(swatch(GOLD, "输出"))
                .child(swatch(BLUE, "缓存读写"));
        } else {
            nav = nav.child(swatch(
                if self.obs.metric == 1 { GREEN } else { BLUE },
                if self.obs.metric == 1 {
                    "已上报费用"
                } else {
                    "活跃会话"
                },
            ));
        }
        let mut graph = row()
            .relative()
            .w_full()
            .h(px(139.))
            .items_end()
            .px(px(2.))
            .gap(px(2.));
        for i in 0..=4 {
            graph = graph.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(21. + i as f32 * 28.))
                    .h(px(1.))
                    .bg(rgb(BORDER)),
            );
        }
        for i in 0..days {
            let day = left + TimeDelta::days(i);
            let d = r.days.get(&day);
            let active = self.obs.day == Some(day);
            let mut bar = col()
                .justify_end()
                .h(px(113.))
                .w_full()
                .max_w(px(42.))
                .rounded_t(px(3.))
                .overflow_hidden();
            if let Some(v) = d
                && peak > 0.
            {
                let parts = match self.obs.metric {
                    1 => vec![(v.metric(1), GREEN)],
                    2 => vec![(v.metric(2), BLUE)],
                    _ => vec![
                        ((v.read + v.write) as f64, BLUE),
                        (v.output as f64, GOLD),
                        (v.input as f64, INPUT),
                    ],
                };
                for (amount, color) in parts {
                    if amount > 0. {
                        bar = bar.child(
                            div()
                                .h(px((112. * amount / peak).max(1.) as f32))
                                .w_full()
                                .bg(rgb(color)),
                        );
                    }
                }
            }
            let tick = if days <= 8 {
                day.format("%m/%d").to_string()
            } else if (i + 1) % 5 == 0 || i == 0 {
                day.format("%d").to_string()
            } else {
                String::new()
            };
            let col = self
                .button(("usage-day", i as usize), Act::Obs(Action::Day(day)), cx)
                .h(px(138.))
                .flex_col()
                .justify_end()
                .px_0()
                .min_w_0()
                .flex_1()
                .gap(px(3.))
                .rounded(px(4.))
                .when(active, |d| d.bg(rgb(0x2d354a)))
                .child(bar)
                .child(
                    mono(tick, if active { GOLD } else { MUTED }, 10.)
                        .line_height(px(18.))
                        .h(px(18.)),
                );
            graph = graph.child(col);
        }
        if peak == 0. {
            let hint = if self.obs.metric == 1 {
                "此时间段没有费用上报"
            } else if self.obs.metric == 0 && !s.runs.is_empty() {
                "此时间段没有 Token 上报"
            } else {
                "此时间段没有活动"
            };
            graph = graph.child(
                row()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(41.))
                    .justify_center()
                    .child(label(hint, SUB, 12.).bg(rgb(SURFACE)).px(px(10.))),
            );
        }
        let mut chart = row().gap(px(7.)).h(px(139.)).w_full();
        if peak > 0. {
            let mut axis = col().h(px(139.)).pb(px(15.)).justify_between();
            for i in (0..=4).rev() {
                let value = peak * i as f64 / 4.;
                let tick = match self.obs.metric {
                    1 => format!("${value:.2}"),
                    2 if value.fract() > 0. => String::new(),
                    _ => number(value.round() as u64),
                };
                axis = axis.child(mono(tick, MUTED, 9.).line_height(px(12.)).text_right());
            }
            chart = chart.child(axis.flex_shrink_0());
        }
        let bottom = row()
            .gap(px(8.))
            .child(
                label(
                    format!(
                        "输入 {}   输出 {}   读 {}   写 {}",
                        number(s.input),
                        number(s.output),
                        number(s.read),
                        number(s.write)
                    ),
                    SUB,
                    11.,
                )
                .truncate(),
            )
            .child(grow())
            .child(mono(s.cost(), MAIN, 12.));
        panel()
            .flex_1()
            .min_w_0()
            .child(head)
            .child(summary)
            .child(nav.h(px(22.)))
            .child(chart.child(graph.flex_1().min_w_0()))
            .child(bottom)
            .child(label(
                if s.missing_cost && s.usd.is_some() {
                    "* 费用仅含已上报部分 · 点选日期查看模型明细"
                } else {
                    "点选柱条或上方热力图，查看当日模型明细"
                },
                MUTED,
                11.,
            ))
    }

    fn day_detail(&self, r: &Report, day: NaiveDate, cx: &Cx) -> Div {
        let mut title = row()
            .gap(px(10.))
            .child(icon("grid", BLUE, 15.))
            .child(heading(&format!("{}  ·  模型明细", day)));
        if let Some(s) = r.days.get(&day) {
            title = title.child(label(
                format!("{} 次会话 · {} Token", s.runs.len(), s.tokens()),
                SUB,
                12.,
            ));
        }
        let mut card = panel().child(title.child(grow()).child(self.glyph(
            "detail-x",
            "x",
            Act::Obs(Action::Day(day)),
            cx,
        )));
        if r.models.is_empty() {
            let text = if r.days.contains_key(&day) {
                "当日没有模型用量上报"
            } else {
                "当日无匹配的会话"
            };
            return card.child(label(text, SUB, 12.));
        }
        let line = |name: String, values: [String; 5], color| {
            let mut body = row()
                .gap(px(10.))
                .child(label(name, color, 12.).min_w_0().truncate().flex_1());
            for value in values {
                body = body.child(mono(value, color, 11.).w(px(82.)).text_right().truncate());
            }
            body
        };
        card = card.child(line(
            "模型 / Agent".into(),
            ["输入", "输出", "缓存读", "缓存写", "费用"].map(String::from),
            MUTED,
        ));
        for (name, s) in &r.models {
            card = card.child(line(
                name.clone(),
                [
                    s.input.to_string(),
                    s.output.to_string(),
                    s.read.to_string(),
                    s.write.to_string(),
                    s.cost(),
                ],
                MAIN,
            ));
        }
        card
    }

    fn quota_card(&self, l: &Limits, now: i64) -> Div {
        let agent = preset(&l.agent);
        let mut title = row()
            .gap(px(7.))
            .child(icon(agent.id, agent.color, 15.))
            .child(
                label(
                    format!("{} · {}", self.profile_label(l.profile), agent.name),
                    MAIN,
                    12.,
                )
                .truncate(),
            )
            .child(grow());
        let profile = self.profiles.iter().find(|p| p.id == l.profile);
        if [l.five, l.week]
            .into_iter()
            .flatten()
            .any(|q| q.used_pct >= 85.)
        {
            title = title.child(label("接近上限", GOLD, 11.));
        } else if l.local.contains(&true) {
            title = title.child(label("含本地预算", MUTED, 10.));
        }
        let mut item = col()
            .flex_shrink_0()
            .p(px(11.))
            .rounded(px(8.))
            .gap(px(6.))
            .bg(rgb(RAISED))
            .child(title);
        for (i, quota) in [l.five, l.week].into_iter().enumerate() {
            let pct = quota.map_or(0., |v| v.used_pct);
            let color = if pct >= 95. {
                RED
            } else if pct >= 85. {
                GOLD
            } else {
                [BLUE, GREEN][i]
            };
            let bar = div()
                .h(px(5.))
                .rounded_full()
                .flex_1()
                .min_w(px(32.))
                .bg(rgb(LINE))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .w(relative((pct / 100.).clamp(0., 1.) as f32))
                        .bg(rgb(color)),
                );
            let amount = if l.local[i] {
                let cap = profile.map_or(0, |p| [p.short, p.long][i]);
                format!("{}/{}", number(l.spent[i]), number(cap))
            } else if quota.is_some() {
                format!("{pct:.1}%")
            } else {
                "未上报".to_string()
            };
            let reset = quota.map_or_else(|| "—".into(), |q| countdown(q.resets_at, now));
            item = item.child(
                row()
                    .gap(px(9.))
                    .child(mono(["5H", "7D"][i], SUB, 10.))
                    .child(bar)
                    .child(
                        mono(amount, if quota.is_some() { color } else { MUTED }, 11.)
                            .w(px(102.))
                            .text_right(),
                    )
                    .child(mono(reset, SUB, 11.).w(px(66.)).text_right()),
            );
        }
        item
    }

    fn quota_list(&self) -> Div {
        let now = Local::now().timestamp();
        let mut list = col()
            .id("obs-limits")
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .overflow_y_scroll();
        for q in &self.limits {
            list = list.child(self.quota_card(q, now));
        }
        if self.limits.is_empty() {
            list = list.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(9.))
                    .child(icon("clock", MUTED, 23.))
                    .child(label("尚无账号用量", SUB, 13.))
                    .child(label("启动 Agent 后显示其配额或本地预算", MUTED, 11.)),
            );
        }
        panel()
            .min_w_0()
            .flex_1()
            .child(
                row()
                    .gap(px(8.))
                    .child(heading("账号配额与限额"))
                    .child(grow())
                    .child(dot(GREEN))
                    .child(label("当前快照", SUB, 11.)),
            )
            .child(label(
                "已用比例或 Token 预算  ·  右列为重置倒计时",
                MUTED,
                11.,
            ))
            .child(list)
    }

    fn host(&self) -> Div {
        let host = match std::env::consts::OS {
            "macos" => "本机 Mac",
            "windows" => "本机 Windows",
            "linux" => "本机 Linux",
            _ => "本地设备",
        };
        let roots: BTreeSet<_> = self
            .sessions
            .iter()
            .filter(|s| s.pid.is_some())
            .map(|s| s.root.as_path())
            .collect();
        let mut body = panel().flex_1().child(
            row()
                .gap(px(8.))
                .child(icon("cpu", BLUE, 16.))
                .child(heading(host))
                .child(grow())
                .child(dot(GREEN))
                .child(label("在线", GREEN, 11.)),
        );
        let (cpu, mem) = self
            .health
            .last()
            .map_or(("—".into(), "—".into()), |(cpu, mem)| {
                (format!("{cpu:.1}%"), format!("{mem:.1} GB"))
            });
        let history = self.health.clone();
        let graph = canvas(
            |_, _, _| (),
            move |a, _, window, _| {
                if history.len() < 2 {
                    return;
                }
                let mut path = PathBuilder::stroke(px(1.6));
                for (i, (v, _)) in history.iter().enumerate() {
                    let point = point(
                        a.left() + a.size.width * (i as f32 / (history.len() - 1) as f32),
                        a.bottom() - a.size.height * (v / 100.).clamp(0.03, 0.97),
                    );
                    if i == 0 {
                        path.move_to(point)
                    } else {
                        path.line_to(point)
                    }
                }
                if let Ok(p) = path.build() {
                    window.paint_path(p, rgb(GREEN));
                }
            },
        )
        .flex_1()
        .h(px(36.));
        body = body.child(
            row()
                .gap(px(14.))
                .child(mono(format!("CPU {cpu}"), MAIN, 13.))
                .child(mono(format!("MEM {mem}"), SUB, 12.))
                .child(graph),
        );
        body.child(label(
            format!(
                "{} 个活动目录  ·  {} 个运行中会话",
                roots.len(),
                self.running()
            ),
            SUB,
            11.,
        ))
    }

    pub(super) fn observatory(&self, width: f32, _height: f32, cx: &Cx) -> AnyElement {
        let r = Report::new(&self.buckets, &self.obs, Local::now().date_naive());
        let narrow = width < 960.;
        let mut page = col()
            .id("observatory-page")
            .size_full()
            .bg(rgb(CANVAS))
            .overflow_y_scroll()
            .p(px(if narrow { 14. } else { 22. }))
            .gap(px(14.))
            .child(self.controls(&r, width, cx))
            .child(self.heatmap(&r, width, cx));
        let usage = self.usage(&r, cx);
        let quotas = self.quota_list();
        page = if narrow {
            page.child(usage.h(px(321.)).flex_none())
                .child(quotas.h(px(286.)).flex_none())
        } else {
            page.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(14.))
                    .h(px(321.))
                    .flex_shrink_0()
                    .child(usage)
                    .child(quotas),
            )
        };
        if let Some(day) = self.obs.day {
            page = page.child(self.day_detail(&r, day, cx));
        }
        let ticket = panel()
            .flex_1()
            .border_color(rgb(0x4a3a2b))
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("logo", GOLD, 16.))
                    .child(heading("年度票根"))
                    .child(grow())
                    .child(
                        self.button("copy-report", Act::Obs(Action::Copy(r.ticket())), cx)
                            .h(px(25.))
                            .bg(rgb(RAISED))
                            .child(icon(
                                if self.obs.copied { "check" } else { "copy" },
                                GOLD,
                                12.,
                            ))
                            .child(label(
                                if self.obs.copied {
                                    "已复制"
                                } else {
                                    "复制报告"
                                },
                                GOLD,
                                11.,
                            )),
                    ),
            )
            .child(mono(
                format!("{} tok  ·  {}", number(r.year.tokens()), r.year.cost()),
                MAIN,
                19.,
            ))
            .child(label(
                format!(
                    "近 365 天  ·  {} 次会话  ·  {} 个 Agent",
                    r.year.runs.len(),
                    r.year.agents.len()
                ),
                SUB,
                11.,
            ));
        page.child(
            div()
                .flex()
                .flex_row()
                .gap(px(14.))
                .flex_shrink_0()
                .child(self.host())
                .child(ticket),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Bucket, NaiveDate, Report, State};
    #[test]
    fn filters_and_intervals_are_per_run() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let a = Bucket {
            day: day.to_string(),
            run: 1,
            input: 8,
            read: 2,
            agent: "codex".into(),
            exit: Some(0),
            start: 1,
            stop: 10,
            response: Some(300),
            ..Default::default()
        };
        let b = Bucket {
            model: "other".into(),
            ..a.clone()
        };
        let c = Bucket {
            run: 2,
            agent: "pi".into(),
            exit: Some(1),
            start: 2,
            ..a.clone()
        };
        let data = [a, b, c];
        let mut state = State::default();
        let report = Report::new(&data, &state, day);
        assert_eq!(report.period.kpis(), ["300 ms", "50.0%", "2"]);
        assert_eq!(report.period.hit(), "20.0%");
        assert_eq!(report.period.tokens(), 30);
        state.filters[0] = Some("codex".into());
        assert_eq!(Report::new(&data, &state, day).period.tokens(), 20);
        state.period = Some(2);
        assert_eq!(Report::new(&data, &state, day).period.tokens(), 0);
    }
}
