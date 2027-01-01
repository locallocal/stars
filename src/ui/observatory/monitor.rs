//! Local host samples have their own rolling time window. The usage ledger,
//! its date range and its agent filters never change this view.
use super::*;
use crate::engine::HealthSample;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

mod plot;
#[cfg(test)]
mod tests;

const MAX_GAP: Duration = HealthSample::MAX_GAP;
const MAX_SAMPLES: usize = 205;
type History = VecDeque<HealthSample>;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::ui) enum WindowSize {
    #[default]
    Minute,
    FiveMinutes,
}

impl WindowSize {
    fn span(self) -> Duration {
        Duration::from_secs(match self {
            Self::Minute => 60,
            Self::FiveMinutes => 300,
        })
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) window: WindowSize,
    pub(super) collapsed: bool,
    pub(super) cursor: Option<Instant>,
}

pub(in crate::ui) fn record_sample(history: &mut History, mut sample: HealthSample) {
    let at = *sample.at.get_or_insert_with(Instant::now);
    if history.back().and_then(|s| s.at).is_some_and(|t| t >= at) {
        return;
    }
    while history.len() >= MAX_SAMPLES
        || history
            .front()
            .and_then(|s| s.at)
            .is_some_and(|t| at.duration_since(t) > WindowSize::FiveMinutes.span())
    {
        history.pop_front();
    }
    history.push_back(sample);
}

#[derive(Clone)]
struct Timeline {
    history: Rc<History>,
    first: usize,
    span: Duration,
    end: Instant,
    selected: Option<usize>,
}

impl Timeline {
    fn new(history: &Rc<History>, state: &State) -> Self {
        let span = state.window.span();
        let end = history
            .back()
            .and_then(|s| s.at)
            .unwrap_or_else(Instant::now);
        let first = history
            .partition_point(|s| s.at.is_none_or(|t| end.saturating_duration_since(t) > span));
        let selected = state.cursor.and_then(|at| {
            history
                .binary_search_by_key(&Some(at), |s| s.at)
                .ok()
                .filter(|i| *i >= first)
        });
        Self {
            history: history.clone(),
            first,
            span,
            end,
            selected,
        }
    }

    fn fraction(&self, time: Instant) -> f32 {
        1. - self.end.saturating_duration_since(time).as_secs_f32() / self.span.as_secs_f32()
    }

    fn nearest(&self, fraction: f32) -> Option<Instant> {
        let age = self.span.mul_f32(1. - fraction.clamp(0., 1.));
        let time = self.end.checked_sub(age)?;
        let i = self.history.partition_point(|s| s.at < Some(time));
        let distance = |&at: &Instant| at.max(time).duration_since(at.min(time));
        [i.saturating_sub(1), i]
            .into_iter()
            .filter(|&idx| idx >= self.first)
            .filter_map(|idx| self.history.get(idx)?.at)
            .min_by_key(distance)
            .filter(|at| distance(at) <= MAX_GAP / 2)
    }

    fn sample(&self) -> Option<&HealthSample> {
        self.selected
            .map(|i| &self.history[i])
            .or_else(|| self.history.back())
    }

    fn samples(&self) -> impl Iterator<Item = &HealthSample> {
        self.history.iter().skip(self.first)
    }
}

fn rate(value: f64) -> String {
    if !value.is_finite() || value < 0. {
        return "—".into();
    }
    let mut n = value;
    let mut unit = "B/s";
    for next in ["kB/s", "MB/s", "GB/s", "TB/s"] {
        if n < 999.5 {
            break;
        }
        n /= 1000.;
        unit = next;
    }
    if n >= 99.95 || unit == "B/s" {
        format!("{n:.0} {unit}")
    } else {
        format!("{n:.1} {unit}")
    }
}

fn memory_pct(s: &HealthSample) -> Option<f64> {
    if s.total_memory_gb > 0. {
        Some(100. * s.memory_gb / s.total_memory_gb)
    } else {
        None
    }
}

fn capacity((used, total): (u64, u64)) -> String {
    let (scale, unit) = if total >= 1 << 40 {
        (1_099_511_627_776., "TiB")
    } else {
        (1_073_741_824., "GiB")
    };
    format!(
        "{:.1} / {:.1} {unit}",
        used as f64 / scale,
        total as f64 / scale
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Channel {
    Cpu,
    Memory,
    Network,
    Disk,
}

impl Channel {
    fn info(self) -> (&'static str, &'static str, u32) {
        match self {
            Self::Cpu => ("cpu", "CPU", GREEN),
            Self::Memory => ("memory", "内存", BLUE),
            Self::Network => ("network", "网络", BLUE),
            Self::Disk => ("disk", "系统盘", GOLD),
        }
    }

    fn values(self, s: &HealthSample) -> Option<(f64, f64)> {
        match self {
            Self::Cpu => Some((f64::from(s.cpu), 0.)),
            Self::Memory => memory_pct(s).map(|v| (v, 0.)),
            Self::Network => s.network,
            Self::Disk => s.disk_io,
        }
    }

    fn dual(self) -> bool {
        matches!(self, Self::Network | Self::Disk)
    }
}

fn reading(stacked: bool, title: &'static str, value: String, color: Option<Rgba>) -> Div {
    row()
        .gap(px(4.))
        .flex_none()
        .when(stacked, |r| r.w_full())
        .when_some(color, |r, ink| r.child(dot(MUTED).bg(ink)))
        .child(label(title, SUB, Role::Caption))
        .when(stacked, |r| r.child(grow()))
        .child(label(value, MAIN, Role::Number))
}

fn metric(timeline: &Timeline, kind: Channel, stacked: bool, cx: &Cx) -> Div {
    let (key, name, tone) = kind.info();
    let current = timeline.sample();
    let mut peak = None;
    let mut sum = 0.;
    let mut count = 0;
    for (a, b) in timeline.samples().filter_map(|s| kind.values(s)) {
        sum += a;
        count += 1;
        peak = Some(a.max(b).max(peak.unwrap_or_default()));
    }
    let missing = || "—".to_owned();
    let percent = |n: f64| format!("{n:.1}%");
    let colors = if kind.dual() {
        palette::pair()
    } else {
        [palette::accent(tone); 2]
    };
    let mut summary = row().flex_wrap().gap(px(7.)).justify_between().min_w_0();
    let value = match kind {
        Channel::Cpu => {
            let average = (count > 0).then(|| sum / f64::from(count));
            summary = summary
                .child(reading(
                    stacked,
                    "平均",
                    average.map_or_else(missing, percent),
                    None,
                ))
                .child(reading(
                    stacked,
                    "峰值",
                    peak.map_or_else(missing, percent),
                    None,
                ));
            current.map_or_else(missing, |s| percent(s.cpu.into()))
        }
        Channel::Memory => {
            let known = current.filter(|s| s.total_memory_gb > 0.);
            summary = summary
                .child(reading(
                    stacked,
                    "已用",
                    known.map_or_else(missing, |s| format!("{:.1} GiB", s.memory_gb)),
                    None,
                ))
                .child(reading(
                    stacked,
                    "总计",
                    known.map_or_else(missing, |s| format!("{:.1} GiB", s.total_memory_gb)),
                    None,
                ));
            known.and_then(memory_pct).map_or_else(missing, percent)
        }
        Channel::Network | Channel::Disk => {
            let [first, second] = if kind == Channel::Network {
                ["下载", "上传"]
            } else {
                ["读取", "写入"]
            };
            let rates = current.and_then(|s| kind.values(s));
            summary = summary
                .child(reading(
                    stacked,
                    first,
                    rates.map_or_else(missing, |v| rate(v.0)),
                    Some(colors[0]),
                ))
                .child(reading(
                    stacked,
                    second,
                    rates.map_or_else(missing, |v| rate(v.1)),
                    Some(colors[1]),
                ));
            if kind == Channel::Disk {
                current
                    .and_then(|s| s.disk_space)
                    .map_or_else(missing, capacity)
            } else {
                peak.map_or_else(missing, |p| format!("{} {}", "峰值".ui_text(), rate(p)))
            }
        }
    };
    let hint = match kind {
        Channel::Network => Some("网络统计包含非回环接口的收发流量。"),
        Channel::Disk => Some("显示系统盘的读写速率和已用容量。"),
        _ => None,
    };
    let title = row()
        .id(("resource-title", kind as usize))
        .gap(px(6.))
        .child(icon(key, tone, 15.).text_color(palette::accent(tone)))
        .child(label(name, MAIN, Role::Emphasis))
        .when_some(hint, |d, hint| {
            d.tooltip(layout::hint(hint.ui_text(), None))
        });
    let max = if kind.dual() {
        peak.unwrap_or_default().max(1.)
    } else {
        100.
    };
    col()
        .flex_1()
        .min_w_0()
        .gap(px(6.))
        .debug_selector(move || format!("monitor-{key}"))
        .child(
            row()
                .gap(px(5.))
                .flex_wrap()
                .justify_between()
                .when(stacked && kind.dual(), |r| r.flex_col().items_start())
                .child(title)
                .child(label(value, MAIN, Role::Number).text_color(if kind.dual() {
                    rgb(SUB)
                } else {
                    colors[0]
                })),
        )
        .child(plot::chart(timeline, kind, colors, max, peak.is_some(), cx))
        .child(summary)
}

impl Workspace {
    fn monitor_header(&self, timeline: &Timeline, cx: &Cx) -> Div {
        let state = &self.obs.monitor;
        let heading = self
            .button("monitor-toggle", Act::Obs(Action::ToggleMonitor), cx)
            .debug_selector(|| "monitor-toggle".into())
            .px(px(4.))
            .h(Role::Heading.line_height() + px(6.))
            .child(icon(
                if state.collapsed { "right" } else { "down" },
                SUB,
                13.,
            ))
            .child(deck_title("系统资源"))
            .tooltip(layout::hint(
                "图表显示本机实时数据，不受用量筛选条件影响。".ui_text(),
                None,
            ));
        let (ink, stamp) = if let Some(i) = timeline.selected {
            let age = timeline.history[i]
                .at
                .map(|t| timeline.end.duration_since(t).as_secs())
                .unwrap_or_default();
            (GOLD, tr!("{0} 秒前", age))
        } else if timeline.sample().is_some() {
            (GREEN, "实时".ui_text().to_string())
        } else {
            (MUTED, "监控中".ui_text().to_string())
        };
        let mut periods = row().rounded(px(7.)).p(px(2.)).bg(rgb(SIDE)).gap(px(2.));
        for (size, name, id) in [
            (WindowSize::Minute, "1 分钟", "monitor-1m"),
            (WindowSize::FiveMinutes, "5 分钟", "monitor-5m"),
        ] {
            let active = state.window == size;
            periods = periods.child(
                layout::Sidebar::interactive(
                    self.plain_button(id, Act::Obs(Action::MonitorWindow(size)), cx),
                    active,
                )
                .debug_selector(move || id.into())
                .h(Role::Caption.line_height() + px(6.))
                .child(label(
                    name,
                    if active { NAV_ACCENT } else { SUB },
                    Role::Badge,
                )),
            );
        }
        row()
            .gap(px(7.))
            .flex_wrap()
            .child(heading)
            .when(!state.collapsed, |r| {
                r.child(dot(ink))
                    .child(label(stamp, SUB, Role::Caption))
                    .child(grow())
                    .child(periods)
            })
    }

    pub(super) fn resource_monitor(&self, width: f32, cx: &Cx) -> Div {
        use Channel::*;
        let timeline = Timeline::new(&self.health, &self.obs.monitor);
        let panel = panel()
            .debug_selector(|| "observatory-monitor".into())
            .child(self.monitor_header(&timeline, cx));
        if self.obs.monitor.collapsed {
            return panel;
        }
        let metrics = |channels: &[Channel]| {
            let compact = px(width)
                < Role::Number.width_for(30) * channels.len() as f32
                    + px(30. * channels.len() as f32);
            let mut strip = div().flex().flex_row().w_full().gap(px(13.));
            for (idx, &channel) in channels.iter().enumerate() {
                if idx > 0 {
                    strip = strip.child(div().w(px(1.)).flex_none().bg(rgb(BORDER)));
                }
                strip = strip.child(metric(&timeline, channel, compact, cx));
            }
            strip
        };
        if px(width) >= Role::Number.width_for(30) * 4. + px(120.) {
            panel.child(metrics(&[Cpu, Memory, Network, Disk]))
        } else {
            panel
                .child(metrics(&[Cpu, Memory]))
                .child(div().w_full().h(px(1.)).bg(rgb(BORDER)))
                .child(metrics(&[Network, Disk]))
        }
    }
}
