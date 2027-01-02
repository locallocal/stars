//! The planning and comparison pickers share tile geometry, but each tool
//! decides what a click on an unavailable Agent should do.
use super::*;

pub(in crate::ui) fn agent_grid(width: f32) -> Div {
    let gap = 8.;
    // Account for the page inset, card padding and border on both sides.
    let available = width - 2. * (INSET + CARD_INSET + 1.);
    let tile = f32::from(Role::Body.width_for(11)) + 74.;
    let cols = ((available + gap) / (tile + gap)).floor().clamp(2., 5.) as u16;
    div().grid().w_full().grid_cols(cols).gap(px(gap))
}

impl Workspace {
    pub(in crate::ui) fn execution_target(&self, key: &str) -> (Preset, String) {
        if let Some(id) = crate::bots::assistant_id(key) {
            if let Some(bot) = self.bots.assistants().find(|b| b.id == id) {
                return (preset(&bot.agent), format!("@{}", bot.name));
            }
            return (preset(key), key.to_string());
        }
        let agent = preset(key);
        (agent, agent.name.into())
    }

    pub(in crate::ui) fn target_available(&self, key: &str) -> bool {
        if let Some(id) = crate::bots::assistant_id(key) {
            return self.bots.assistants().any(|b| {
                b.id == id
                    && b.host.is_none()
                    && b.enabled
                    && self.launcher.available.contains(&b.agent.as_str())
            });
        }
        self.launcher.available.contains(&key)
    }

    pub(in crate::ui) fn assistant_tiles(
        &self,
        mut grid: Div,
        choice: impl Fn(i64) -> (Act, bool),
        cx: &Cx,
    ) -> Div {
        for bot in self
            .bots
            .assistants()
            .filter(|b| b.enabled && b.host.is_none())
        {
            let (action, selected) = choice(bot.id);
            let ready = self.launcher.available.contains(&bot.agent.as_str());
            let color = if selected {
                NAV_ACCENT
            } else if ready {
                MAIN
            } else {
                MUTED
            };
            grid = grid.child(
                layout::Sidebar::interactive(
                    self.plain_button(("delegate", bot.id as usize), action, cx),
                    selected,
                )
                .min_w_0()
                .h(Role::Body.line_height() + px(24.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if selected { NAV_ACCENT } else { BORDER }))
                .when(!selected, |d| d.bg(rgb(CODE)))
                .child(preset(&bot.agent).icon(17.))
                .child(
                    label(format!("@{}", bot.name), color, Role::Body)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .when(selected, |d| d.child(icon("check", NAV_ACCENT, 14.))),
            );
        }
        grid
    }

    pub(in crate::ui) fn page_agent(
        &self,
        id: impl Into<ElementId>,
        action: Act,
        agent: Preset,
        selected: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        let ready = self.launcher.available.contains(&agent.id);
        let ink = if selected {
            NAV_ACCENT
        } else if ready {
            MAIN
        } else {
            MUTED
        };
        layout::Sidebar::interactive(self.plain_button(id, action, cx), selected)
            .debug_selector(move || format!("page-agent-{}", agent.id))
            .min_w_0()
            .h(Role::Body.line_height() + px(24.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if selected { NAV_ACCENT } else { BORDER }))
            .when(!selected, |d| d.bg(rgb(CODE)))
            .child(agent.icon(17.).when(!ready, |logo| logo.opacity(0.55)))
            .child(
                label(agent.name, ink, Role::Body)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .when(selected, |d| d.child(icon("check", NAV_ACCENT, 14.)))
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::{
        Act, Deck, Dialog, Field, race, runs,
        tests::{act, fixture},
    };
    use gpui::{
        Bounds, Modifiers, Pixels, ScrollDelta, ScrollWheelEvent, TestAppContext,
        VisualTestContext, point, px, size,
    };

    fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(name)
            .unwrap_or_else(|| panic!("missing {name}"))
    }

    #[gpui::test]
    fn named_assistant_uses_its_own_identity_in_both_project_tools(cx: &mut TestAppContext) {
        use crate::bots::{Bot, Data, Event};
        use crate::ui::Cmd;
        let (view, cx, rx) = fixture(cx);
        cx.update(|_, app| {
            view.update(app, |w, cx| {
                let bot = Bot {
                    id: 12,
                    name: "Reviewer".into(),
                    workspace: 1,
                    host: None,
                    root: Default::default(),
                    enabled: true,
                    agent: "codex".into(),
                    profile: 3,
                    template: String::new(),
                    goal: String::new(),
                    home: "/test".into(),
                };
                let mut project = bot.clone();
                project.id = 13;
                project.root = "/test".into();
                let mut remote = bot.clone();
                remote.id = 14;
                remote.host = Some(2);
                w.bots_event(
                    Event::Snapshot(Box::new(Data {
                        bots: vec![bot, project, remote],
                        ..Default::default()
                    })),
                    cx,
                );
                assert!(w.target_available("bot-12"));
                assert!(!w.target_available("bot-13") && !w.target_available("bot-14"));
                assert_eq!(w.execution_target("bot-12").1, "@Reviewer");
            })
        });
        act(&view, cx, Act::Deck(Some(Deck::Runs)));
        act(&view, cx, Act::Runs(runs::Action::EditGoal));
        cx.simulate_input("Review");
        cx.simulate_keystrokes("enter");
        act(&view, cx, Act::Runs(runs::Action::Template));
        act(&view, cx, Act::Runs(runs::Action::Assistant(12)));
        act(&view, cx, Act::Runs(runs::Action::Start));
        assert!(rx.try_iter().any(
            |c| matches!(c,Cmd::Runs(crate::runs::Request::Dispatch(d)) if d.agent=="bot-12")
        ));
        act(&view, cx, Act::Deck(Some(Deck::Race)));
        for key in ["bot-12", "claude"] {
            act(&view, cx, Act::Race(race::Action::Toggle(key.into())));
        }
        act(&view, cx, Act::Race(race::Action::Prompt));
        cx.simulate_input("Review");
        cx.simulate_keystrokes("enter");
        act(&view, cx, Act::Race(race::Action::Create));
        act(&view, cx, Act::Race(race::Action::Confirm));
        assert!(rx.try_iter().any(|c|matches!(c,Cmd::Race(crate::race::Request::New{agents,..}) if agents==["bot-12","claude"])));
    }

    #[gpui::test]
    fn setup_grids_match_and_keep_actions_reachable_below_the_fold(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(1360.), px(880.)));
        let mut previous = None;
        for deck in [Deck::Runs, Deck::Race] {
            act(&view, cx, Act::Deck(Some(deck)));
            let first = bounds(cx, "page-agent-agy");
            let end = bounds(cx, "page-agent-grok");
            let last = bounds(cx, "page-agent-dsh");
            assert_eq!(first.top(), end.top());
            // The final row has four entries in this five-column layout.
            let above = bounds(cx, "page-agent-kimi");
            assert_eq!(above.left(), last.left());
            assert_eq!(above.size, last.size);
            assert!(last.top() > first.bottom());
            if let Some(other) = previous {
                assert_eq!((first.left(), first.size, last.right()), other);
            }
            previous = Some((first.left(), first.size, last.right()));
        }
        for name in ["page-agent-codex", "page-agent-claude"] {
            let p = bounds(cx, name).center();
            cx.simulate_click(p, Modifiers::none());
        }
        cx.simulate_resize(size(px(760.), px(490.)));
        view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = 19));
        for (deck, submit) in [(Deck::Race, "race-submit"), (Deck::Runs, "run-create")] {
            act(&view, cx, Act::Deck(Some(deck)));
            let header = bounds(cx, "tool-header");
            let body = bounds(cx, "tool-body");
            assert!(bounds(cx, submit).top() > body.bottom());
            assert!(bounds(cx, "page-agent-claude").top() > bounds(cx, "page-agent-agy").bottom());
            cx.simulate_event(ScrollWheelEvent {
                position: body.center(),
                delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
                ..Default::default()
            });
            cx.run_until_parked();
            assert_eq!(header, bounds(cx, "tool-header"));
            let action = bounds(cx, submit);
            assert!(action.is_contained_within(&body));
            cx.simulate_click(action.center(), Modifiers::none());
            assert!(view.read_with(cx, |w, _| matches!(
                (deck, &w.dialog.active),
                (
                    Deck::Runs,
                    Some(Dialog::Field(_, Field::Runs(runs::Action::EditGoal)))
                ) | (
                    Deck::Race,
                    Some(Dialog::Field(_, Field::Race(race::Action::Prompt)))
                )
            )));
            act(&view, cx, Act::Dismiss);
        }
    }
}
