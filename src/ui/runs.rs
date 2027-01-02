//! Constellation view. Edits use the shared text field, and terminals are
//! projections of the same engine sessions used by the main cockpit.
use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::runs::{Control, Decision, Dispatch, Event, Mode, Request, Review, Run, Stage, Task};
use chrono::{DateTime, Local};
use deck::card;

mod commands;
mod editor;
mod header;
mod inbox;
mod monitors;
mod tasks;

#[cfg(test)]
mod tests;
#[derive(Default)]
pub(super) struct State {
    list: Vec<Run>,
    selected: Option<i64>,
    editing: bool,
    agent: Option<usize>,
    assistant: Option<i64>,
    slots: Option<usize>,
    goal: String,
    plan: String,
    focus: Option<String>,
    full: Option<i64>,
    review: Option<Review>,
    target: Option<i64>,
    cancel: bool,
}

impl State {
    fn current(&self) -> Option<&Run> {
        self.list
            .iter()
            .find(|r| Some(r.id) == self.selected)
            .or_else(|| self.list.first())
    }

    pub(super) fn needs(&self) -> usize {
        self.list
            .iter()
            .filter(|r| !r.terminal())
            .map(|r| {
                r.tasks
                    .iter()
                    .filter(|t| t.pending() || t.stage == Stage::Failed)
                    .count()
                    .max(usize::from(r.mode == Mode::Recovery))
            })
            .sum()
    }

    pub(super) fn visible(&self) -> Vec<i64> {
        if self.editing {
            return vec![];
        }
        let Some(r) = self.current() else {
            return vec![];
        };
        let mut tasks = r
            .tasks
            .iter()
            .filter(|t| t.session.is_some())
            .collect::<Vec<_>>();
        tasks.sort_by_key(|t| {
            (
                t.session != self.full,
                Some(&t.spec.id) != self.focus.as_ref(),
                !t.active(),
                t.coordinator(),
            )
        });
        tasks
            .into_iter()
            .filter_map(|t| t.session)
            .take(if self.full.is_some() { 1 } else { 2 })
            .collect()
    }

    pub(super) fn show_surface(&self) -> bool {
        !self.editing
            && self.full.is_none()
            && self
                .current()
                .is_some_and(|r| r.tasks.iter().any(|t| t.session.is_some()))
    }

    fn belongs(&self, session: i64) -> bool {
        self.current()
            .is_some_and(|r| r.tasks.iter().any(|t| t.session == Some(session)))
    }

    fn clear_selection(&mut self) {
        self.target = None;
        self.cancel = false;
        self.focus = None;
        self.full = None;
        self.review = None;
    }

    fn focus_task(&mut self, key: String) {
        self.focus = Some(key);
        self.full = None;
        self.review = None;
    }

    fn replace_runs(&mut self, list: Vec<Run>) {
        let previous = self.current().map(|r| r.id);
        self.list = list;
        if self
            .selected
            .is_some_and(|id| !self.list.iter().any(|r| r.id == id))
        {
            self.selected = None;
        }
        if previous != self.current().map(|r| r.id) {
            self.clear_selection();
        }
    }

    fn select(&mut self, id: i64) {
        self.clear_selection();
        self.selected = Some(id);
        self.editing = false;
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Select(i64),
    New,
    Browse,
    EditGoal,
    EditPlan,
    Template,
    Clear,
    Agent(usize),
    Assistant(i64),
    Slots(usize),
    Start,
    Signal(i64, Control),
    Field(i64, Control),
    CancelConfirm,
    Refresh,
    Focus(String),
    Enlarge(i64),
    Inspect(i64, String),
    SurfaceTarget(i64),
    SurfaceAddress(i64),
    SurfaceClose,
    Annotate(crate::runs::Mark),
    Back,
    Open(i64, &'static str),
}

fn right_column(panel: Div, compact: bool) -> Div {
    panel
        .w(relative(0.37))
        .when(!compact, |d| d.min_w(px(360.)).flex_shrink_0())
}

fn small(s: impl Into<SharedString>) -> Div {
    label(s, SUB, Role::Hint).truncate()
}

fn clock(ts: i64) -> String {
    DateTime::from_timestamp(ts, 0).map_or_else(String::new, |dt| {
        dt.with_timezone(&Local).format("%H:%M:%S").to_string()
    })
}

impl Workspace {
    fn run_top(&self, width: f32, cx: &Cx) -> Div {
        let compact = deck::compact_tabs(width);
        let mut top = deck::header(
            "runs",
            "任务编排",
            "拆分目标、分配 Agent，跟踪任务进度和审批请求。",
        )
        .border_b_1()
        .border_color(rgb(BORDER))
        .when(!compact, |d| {
            d.child(tag(tr!("编排 {0}", self.runs.list.len())))
        })
        .child(self.page_refresh("run-refresh", Act::Runs(Action::Refresh), cx));
        if !self.runs.list.is_empty() {
            if self.runs.editing {
                top = top.child(
                    self.page_secondary("run-browse", Act::Runs(Action::Browse), cx)
                        .child(icon("back", SUB, 15.))
                        .child(label("返回当前编排", MAIN, Role::Body)),
                );
            } else {
                top = top
                    .child(
                        self.dropdown_button("run-list", dropdown::Kind::Runs, cx)
                            .debug_selector(|| "run-list".into())
                            .when(compact, |d| {
                                d.child(icon("clock", MAIN, 15.))
                                    .tooltip(layout::hint("切换编排".ui_text(), None))
                            })
                            .when(!compact, |d| d.child(label("切换编排", MAIN, Role::Body)))
                            .child(icon("down", SUB, 12.)),
                    )
                    .child(
                        self.page_primary("run-new", Act::Runs(Action::New), cx)
                            .h(deck::button_height() + px(4.))
                            .child(icon("plus", CANVAS, 16.))
                            .child(label(
                                if compact { "新建" } else { "新建编排" },
                                CANVAS,
                                Role::Emphasis,
                            )),
                    );
            }
        }
        top
    }

    pub(super) fn can_switch_runs(&self) -> bool {
        self.deck == Some(Deck::Runs) && !self.runs.list.is_empty() && !self.runs.editing
    }

    pub(super) fn run_choices(&mut self) -> Vec<dropdown::Choice> {
        self.runs.cancel = false;
        let current = self.runs.current().map(|r| r.id);
        self.runs
            .list
            .iter()
            .map(|r| {
                let (status, color) = phase(r);
                let mut item = dropdown::Choice::new(
                    format!("#{}  {}", r.id, r.goal),
                    current == Some(r.id),
                    Act::Runs(Action::Select(r.id)),
                );
                item.status = Some((status, color, clock(r.updated)));
                item
            })
            .collect()
    }

    pub(super) fn runs_view(&mut self, width: f32, cx: &mut Cx) -> AnyElement {
        let mut page = deck::body("runs-page");
        if let Some(r) = self.runs.current().filter(|_| !self.runs.editing) {
            let stacked =
                self.layout.compact_runs && px(width) < Role::Body.width_for(76) + px(192.);
            let tasks = self.run_tasks(r, cx);
            let inbox = self.run_inbox(r, cx);
            let middle = if stacked {
                col()
                    .flex_none()
                    .gap(px(deck::GAP))
                    .child(tasks.flex_none().h(px(327.)))
                    .child(inbox.h(px(232.)))
            } else {
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .h(px(327.))
                    .gap(px(deck::GAP))
                    .child(tasks)
                    .child(right_column(inbox, self.layout.compact_runs))
            };
            page = page
                .child(
                    self.run_header(r, cx)
                        .debug_selector(|| "run-summary".into()),
                )
                .child(middle)
                .child(self.run_terminals(r, stacked, cx));
        } else {
            page = self.run_editor(page, width, cx);
        }
        deck::page()
            .child(self.run_top(width, cx))
            .child(scrollbars::page_viewport(page, cx))
            .into_any_element()
    }
}

fn phase(run: &Run) -> (&'static str, u32) {
    match run.mode {
        Mode::Recovery => ("待恢复", GOLD),
        Mode::Cancelled => ("已停止调度", MUTED),
        Mode::Completed => ("已完成", GREEN),
        Mode::Paused => ("已暂停", GOLD),
        Mode::Live if run.blocked() => ("等待处理", GOLD),
        Mode::Live => ("运行中", GREEN),
    }
}
