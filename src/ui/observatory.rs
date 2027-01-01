//! Native observatory. Every value comes from observed launch intervals,
//! minute-ledger deltas or a current local host sample. No guessed prices.
use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::ledger::{Bucket, Limits};
use chrono::{Datelike, Local, NaiveDate, TimeDelta};
use report::{Report, Stats};

mod controls;
mod heatmap;
mod monitor;
mod palette;
pub(super) use monitor::record_sample;
mod quota;
mod report;
mod usage;

#[cfg(test)]
mod tests;

// Usage can outlive a preset. Keep its recorded ID instead of attributing it to Shell.
fn recorded_program_name(id: &str) -> &str {
    programs().find(|p| p.id == id).map_or(id, |p| p.name)
}

fn display_date(day: NaiveDate) -> String {
    tr!(
        "{0}年{1}月{2}日",
        day.format("%Y"),
        day.format("%m"),
        day.format("%d")
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Period {
    Overview,
    Today,
    Yesterday,
    #[default]
    Week,
    Month,
    Year,
}

impl Period {
    const CHOICES: [(Self, &'static str); 6] = [
        (Self::Overview, "概览"),
        (Self::Today, "今天"),
        (Self::Yesterday, "昨天"),
        (Self::Week, "7 天"),
        (Self::Month, "30 天"),
        (Self::Year, "1 年"),
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Metric {
    #[default]
    Tokens,
    Cost,
    Sessions,
}

impl Metric {
    const ALL: [Self; 3] = [Self::Tokens, Self::Cost, Self::Sessions];
    fn title(self) -> &'static str {
        match self {
            Self::Tokens => "Token 数",
            Self::Cost => "费用",
            Self::Sessions => "会话",
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) visible: bool,
    period: Period,
    metric: Metric,
    filters: [Option<String>; 4],
    menu: Option<usize>,
    day: Option<NaiveDate>,
    page: i64,
    copied: bool,
    monitor: monitor::State,
    report: std::cell::OnceCell<Report>,
}

impl State {
    pub(super) fn toggle(&mut self) {
        self.visible = !self.visible;
        self.monitor.cursor = None;
        self.menu = None;
        self.copied = false;
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Period(Period),
    Metric(Metric),
    Menu(usize),
    Pick(usize, Option<String>),
    Reset,
    Page(i64),
    Day(NaiveDate),
    Refresh,
    MonitorWindow(monitor::WindowSize),
    ToggleMonitor,
    Copy(String),
    Back,
}

fn panel() -> Div {
    deck::card().flex_shrink_0()
}

fn number(value: u64) -> String {
    if value == 0 {
        "0".into()
    } else {
        compact(value)
    }
}

impl Workspace {
    pub(super) fn replace_buckets(&mut self, buckets: Vec<Bucket>) {
        self.buckets = buckets;
        self.obs.report.take();
    }

    pub(super) fn obs_action(&mut self, action: Action, cx: &mut Cx) {
        if matches!(
            action,
            Action::Period(_)
                | Action::Pick(..)
                | Action::Reset
                | Action::Day(_)
                | Action::Page(_)
                | Action::Back
        ) {
            self.obs.report.take();
        }
        let old = self.obs.menu.take();
        self.obs.copied = false;
        match action {
            Action::Period(k) => {
                self.obs.period = k;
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
            Action::MonitorWindow(size) => {
                self.obs.monitor.window = size;
                self.obs.monitor.cursor = None;
            }
            Action::ToggleMonitor => {
                self.obs.monitor.collapsed = !self.obs.monitor.collapsed;
                self.obs.monitor.cursor = None;
            }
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
            "1" | "2" | "3" | "4" | "5" | "6" => {
                Action::Period(Period::CHOICES[usize::from(key.as_bytes()[0] - b'1')].0)
            }
            "t" | "T" => Action::Metric(Metric::Tokens),
            "c" | "C" => Action::Metric(Metric::Cost),
            "s" | "S" => Action::Metric(Metric::Sessions),
            "r" | "R" => Action::Refresh,
            "escape" | "esc" => Action::Back,
            _ => return,
        };
        self.obs_action(a, cx);
    }

    fn obs_ticket(&self, r: &Report, cx: &Cx) -> Div {
        panel()
            .child(
                row()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(icon("logo", NAV_ACCENT, 16.))
                    .child(deck_title("年度用量报告"))
                    .child(grow())
                    .child(
                        self.page_secondary("copy-report", Act::Obs(Action::Copy(r.ticket())), cx)
                            .child(icon(
                                if self.obs.copied { "check" } else { "copy" },
                                NAV_ACCENT,
                                14.,
                            ))
                            .child(label(
                                if self.obs.copied {
                                    "已复制"
                                } else {
                                    "复制报告"
                                },
                                NAV_ACCENT,
                                Role::Body,
                            )),
                    ),
            )
            .child(
                row()
                    .gap(px(10.))
                    .flex_wrap()
                    .child(label(
                        tr!("{0} Token", number(r.year.tokens())),
                        MAIN,
                        Role::Metric,
                    ))
                    .child(label(r.year.cost(), SUB, Role::Number)),
            )
            .child(
                label(
                    tr!(
                        "近 365 天  ·  {0} 次会话  ·  {1} 个 Agent",
                        r.year.sessions(),
                        r.year.agents()
                    ),
                    SUB,
                    Role::Hint,
                )
                .whitespace_normal(),
            )
    }

    pub(super) fn observatory(&mut self, width: f32, _height: f32, cx: &Cx) -> AnyElement {
        // Scrubbing a live chart must not reaggregate the entire usage ledger.
        let today = Local::now().date_naive();
        if self.obs.report.get().is_some_and(|r| r.today != today) {
            self.obs.report.take();
        }
        let r = self
            .obs
            .report
            .get_or_init(|| Report::new(&self.buckets, &self.obs, today));
        let compact = deck::compact_tabs(width);
        let page = deck::page()
            .child(self.obs_header(r, compact, cx))
            .child(self.obs_periods(width, cx));
        let content_width = width - 2. * deck::INSET;
        let narrow = px(width) < (Role::Number.width_for(100) + px(180.)).max(px(960.));
        let mut body = deck::body("observatory-page")
            .child(self.obs_controls(r, content_width, compact, cx))
            .child(self.resource_monitor(content_width, cx));
        let usage = self.obs_usage(r, cx);
        let quotas = self.quota_list();
        body = if narrow {
            body.child(usage.flex_none()).child(
                quotas
                    .h(px(190.) + Role::Number.line_height() * 6.)
                    .flex_none(),
            )
        } else {
            body.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(deck::GAP))
                    .flex_shrink_0()
                    .child(usage.flex_1())
                    // The graph sets the row height. Scroll any extra accounts
                    // within the matching card instead of stretching the chart.
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .child(quotas.absolute().inset_0()),
                    ),
            )
        };
        body = body.child(self.heatmap(r, content_width, cx));
        if let Some(day) = self.obs.day {
            body = body.child(self.day_detail(r, day, cx));
        }
        body = if narrow {
            body.child(self.fleet_strip(cx))
                .child(self.obs_ticket(r, cx).flex_none())
        } else {
            body.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(deck::GAP))
                    .flex_shrink_0()
                    .child(self.fleet_strip(cx).flex_1().min_w_0())
                    .child(
                        self.obs_ticket(r, cx)
                            .flex_1()
                            .max_w(Role::Metric.width_for(23)),
                    ),
            )
        };
        page.child(body).into_any_element()
    }
}
