//! Active comparisons are snapshots. Clicking an adoption method only opens a
//! confirmation, whose payload is pinned to the exact diff that was displayed.
use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::race::{Approval, Board, Card, Event, Method, Request, Summary};

mod board;
mod candidate;
mod commands;
mod confirm;
mod form;

#[cfg(test)]
mod tests;
#[derive(Default)]
pub(super) struct State {
    recent: Vec<Summary>,
    board: Option<Box<Board>>,
    diff_scrolls: HashMap<i64, UniformListScrollHandle>,
    selected: Vec<String>,
    prompt: String,
    check: String,
    pending: Option<Confirmation>,
    notice: Option<String>,
    loading: bool,
}

struct Confirmation {
    title: String,
    description: String,
    submit: &'static str,
    request: Request,
}

#[derive(Clone)]
pub(super) enum Action {
    Back,
    Select(Option<i64>),
    Refresh,
    Toggle(String),
    Prompt,
    Command,
    Create,
    Check,
    Choose(i64, Method),
    Cleanup,
    Confirm,
    Cancel,
    Session(i64),
    Folder(PathBuf),
    Dismiss,
}

impl Workspace {
    pub(super) fn race_confirming(&self) -> bool {
        self.deck == Some(Deck::Race) && self.race.pending.is_some()
    }

    fn race_history(&self, width: f32, cx: &Cx) -> Stateful<Div> {
        let r = &self.race;
        let mut strip = deck::tabs("race-history", width);
        for s in &r.recent {
            let active = r.board.as_ref().is_some_and(|b| b.summary.id == s.id);
            strip = strip.child(
                self.page_tab(
                    ("race", s.id as usize),
                    Act::Race(Action::Select(Some(s.id))),
                    active,
                    cx,
                )
                .child(label(
                    format!("#{}", s.id),
                    if active { NAV_ACCENT } else { SUB },
                    Role::Key,
                ))
                .child(deck::tab_label(cut(&name(&s.root), 22), active))
                .when(s.winner.is_some(), |b| b.child(icon("check", GREEN, 12.))),
            );
        }
        strip
    }

    fn race_header(&self, width: f32, cx: &Cx) -> Div {
        deck::header(
            "race",
            "方案对比",
            "让多个 Agent 独立完成同一任务，对比代码变更和验证结果。",
        )
        .when(self.race.recent.is_empty(), |d| {
            d.border_b_1().border_color(rgb(BORDER))
        })
        .when(self.race.loading, |d| {
            d.child(label("处理中…", BLUE, Role::Badge))
        })
        .child(
            self.nav_glyph("back-race", "back", Act::Race(Action::Back), cx)
                .tooltip(layout::hint("返回工作区".ui_text(), Some("Esc".into()))),
        )
        .child(self.page_refresh("race-refresh", Act::Race(Action::Refresh), cx))
        .when(self.race.board.is_some(), |d| {
            d.child(
                self.page_primary("race-new", Act::Race(Action::Select(None)), cx)
                    .h(deck::button_height() + px(4.))
                    .child(icon("plus", CANVAS, 16.))
                    .child(label(
                        if deck::compact_tabs(width) {
                            "新建"
                        } else {
                            "新建对比"
                        },
                        CANVAS,
                        Role::Emphasis,
                    )),
            )
        })
    }

    pub(super) fn race_view(&mut self, width: f32, cx: &mut Cx) -> AnyElement {
        let r = &self.race;
        let mut panel = deck::page()
            .child(self.race_header(width, cx))
            .when(!r.recent.is_empty(), |d| {
                d.child(self.race_history(width, cx))
            });
        if let Some(text) = &r.notice {
            panel = panel.child(
                self.button("race-notice", Act::Race(Action::Dismiss), cx)
                    .bg(Hsla::from(rgb(BLUE)).opacity(0.08))
                    .h_auto()
                    .px(px(deck::INSET))
                    .py(px(6.))
                    .rounded_none()
                    .child(icon("info", BLUE, 15.))
                    .child(deck_text(text.clone(), MAIN).min_w_0().flex_1())
                    .child(icon("x", SUB, 15.)),
            );
        }
        let body = match &r.board {
            None => self.race_form(width, cx),
            Some(b) => self.race_board(b, cx),
        };
        panel = panel.child(scrollbars::page_viewport(body, cx));
        if let Some(pending) = &r.pending {
            panel = panel.child(self.race_confirm(pending, cx));
        }
        panel.into_any_element()
    }
}
