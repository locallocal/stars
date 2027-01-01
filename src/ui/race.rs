//! Active comparisons are snapshots. Clicking an adoption method only opens a
//! confirmation, whose payload is pinned to the exact diff that was displayed.
use super::*;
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

    fn race_history(&self, cx: &Cx) -> Stateful<Div> {
        let r = &self.race;
        let mut strip = row()
            .id("race-history")
            .h(px(42.))
            .flex_shrink_0()
            .gap(px(5.))
            .px(px(16.))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                self.button("race-new", Act::Race(Action::Select(None)), cx)
                    .when(r.board.is_none(), |b| b.bg(rgb(0x39291c)))
                    .child(icon("plus", GOLD, 14.))
                    .child(label("新建竞速", GOLD, Role::Emphasis)),
            );
        for s in &r.recent {
            let active = r.board.as_ref().is_some_and(|b| b.summary.id == s.id);
            strip = strip.child(
                self.button(
                    ("race", s.id as usize),
                    Act::Race(Action::Select(Some(s.id))),
                    cx,
                )
                .when(active, |d| d.bg(rgb(RAISED)))
                .child(label(
                    format!("#{}", s.id),
                    if active { GOLD } else { SUB },
                    Role::Key,
                ))
                .child(label(
                    cut(&name(&s.root), 22),
                    if active { MAIN } else { SUB },
                    Role::Body,
                ))
                .when(s.winner.is_some(), |b| b.child(icon("check", GREEN, 12.))),
            );
        }
        strip
    }

    fn race_header(&self, cx: &Cx) -> Div {
        row()
            .w_full()
            .px(px(16.))
            .h(px(50.))
            .flex_shrink_0()
            .gap(px(8.))
            .bg(self.background_options().surface(SIDE))
            .child(self.glyph("back-race", "back", Act::Race(Action::Back), cx))
            .child(icon("grid", GOLD, 16.))
            .child(label("Race · 竞速", MAIN, Role::Page))
            .child(grow())
            .when(self.race.loading, |d| {
                d.child(label("处理中…", BLUE, Role::Badge))
            })
            .child(
                self.button("race-refresh", Act::Race(Action::Refresh), cx)
                    .child(icon("reload", SUB, 13.))
                    .child(label("刷新", SUB, Role::Body)),
            )
    }

    pub(super) fn race_view(&mut self, cx: &mut Cx) -> AnyElement {
        let r = &self.race;
        let mut panel = col()
            .relative()
            .size_full()
            .min_h_0()
            .flex_1()
            .child(self.race_header(cx))
            .child(self.race_history(cx));
        if let Some(text) = &r.notice {
            panel = panel.child(
                self.button("race-notice", Act::Race(Action::Dismiss), cx)
                    .bg(rgb(0x12252d))
                    .h_auto()
                    .py(px(7.))
                    .rounded_none()
                    .child(icon("info", BLUE, 14.))
                    .child(
                        div()
                            .flex_1()
                            .typography(Role::Hint)
                            .text_color(rgb(MAIN))
                            .child(text.clone()),
                    )
                    .child(icon("x", SUB, 13.)),
            );
        }
        panel = panel.child(match &r.board {
            None => self.race_form(cx),
            Some(b) => self.race_board(b, cx),
        });
        if let Some(pending) = &r.pending {
            panel = panel.child(self.race_confirm(pending, cx));
        }
        panel.into_any_element()
    }
}
