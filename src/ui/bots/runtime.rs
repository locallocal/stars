//! Model names come from the agent's telemetry, not an inferred model for the CLI.
use super::*;

pub(super) fn model_name(session: Option<&Session>) -> SharedString {
    let Some(session) = session else {
        return "默认模型".ui_text();
    };
    match session.metrics.model.trim() {
        "" => "模型未上报".ui_text(),
        name => name.to_owned().into(),
    }
}

pub(super) fn agent_title(agent: &str, session: Option<&Session>) -> String {
    format!("{} · {}", preset(agent).name, model_name(session))
}

impl Workspace {
    fn matches_bot_runtime(&self, bot: &Bot, session: &Session) -> bool {
        session.agent == bot.agent
            && session.link.profile == bot.profile
            && self.hosts.belongs(session.id, bot.host)
    }

    pub(super) fn bot_session(&self, bot: &Bot) -> Option<&Session> {
        // Only the newest binding is authoritative. A config change must not
        // make an unrelated or previously superseded terminal visible.
        self.library
            .items
            .iter()
            .filter(|s| {
                s.bot_id == Some(bot.id)
                    && s.link.kind == "bot"
                    && (!bot.is_project() || s.root == bot.root)
            })
            .max_by_key(|s| s.id)
            .filter(|s| self.matches_bot_runtime(bot, s))
    }

    pub(super) fn bot_agent_title(&self, bot: &Bot) -> String {
        agent_title(&bot.agent, self.bot_session(bot))
    }

    // One pass over sessions for the entire assistant list or search, including
    // sessions whose original tasks have fallen out of the scheduler snapshot.
    pub(super) fn assistant_titles(&self) -> impl Fn(&Bot) -> String + '_ {
        let mut latest: HashMap<i64, &Session> = HashMap::new();
        for session in &self.library.items {
            if let Some(id) = session.bot_id
                && session.link.kind == "bot"
            {
                let current = latest.entry(id).or_insert(session);
                if session.id > current.id {
                    *current = session;
                }
            }
        }
        move |bot| {
            let session = latest
                .get(&bot.id)
                .copied()
                .filter(|s| self.matches_bot_runtime(bot, s));
            agent_title(&bot.agent, session)
        }
    }

    pub(in crate::ui) fn jump_bots(&self) -> Vec<(String, Act)> {
        let title = self.assistant_titles();
        self.bots
            .assistants()
            .map(|b| {
                (
                    format!("@{}  ·  {}", b.name, title(b)),
                    Act::Bots(Action::Detail(b.id)),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{AGENTS, Act, Action, Bot, Deck, UiText, agent_title};
    use crate::ui::{
        bots::tests::{click, project_data},
        tests::{act, fixture},
    };
    use gpui::{Modifiers, MouseButton, TestAppContext, point, px, size};

    #[gpui::test]
    fn models_follow_the_bound_bot_and_runtime_even_for_shared_agents(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        view.update(cx, |w, cx| {
            w.bots_event(project_data(), cx);
            w.library.items[0].metrics.model = "ordinary-model".into();
            let mut run = w.library.items[0].clone();
            run.link.kind = "bot".into();
            run.agent = "claude".into();
            for (id, bot, model) in [(101, 2, "worker"), (100, 2, "old"), (102, 20, "planner")] {
                run.id = id;
                run.bot_id = Some(bot);
                run.metrics.model = model.into();
                w.library.items.push(run.clone());
            }
            let assistant = w.bots.data.bot(2).unwrap();
            let coordinator = w.bots.data.bot(20).unwrap();
            assert!(w.bot_agent_title(coordinator).ends_with(" · planner"));
            assert!(w.bot_agent_title(assistant).ends_with(" · worker"));
            let titles = w.assistant_titles();
            assert_eq!(titles(assistant), w.bot_agent_title(assistant));
            assert_eq!(
                titles(w.bots.data.bot(1).unwrap()),
                agent_title("codex", None)
            );
            assert!(
                w.jump_bots()
                    .iter()
                    .any(|(name, _)| name.ends_with(" · worker"))
            );
            for (host, profile) in [(Some(1), 0), (None, 1)] {
                let changed = Bot {
                    host,
                    profile,
                    ..assistant.clone()
                };
                assert_eq!(titles(&changed), agent_title("claude", None));
                assert!(w.bot_session(&changed).is_none());
            }
        });
        act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
        assert!(cx.debug_bounds("project-bot-runtime").is_some());
        act(&view, cx, Act::Bots(Action::Home));
        assert!(cx.debug_bounds("assistant-runtime-2").is_some());
        click(cx, "bot-card-2");
        assert!(cx.debug_bounds("assistant-runtime-2").is_some());
        view.update(cx, |w, _| {
            let mut run = w.library.items[1].clone();
            run.id = 103;
            run.metrics.model.clear();
            w.library.items.push(run);
            let assistant = w.bots.data.bot(2).unwrap();
            assert!(
                w.bot_agent_title(assistant)
                    .ends_with("模型未上报".ui_text().as_str())
            );
        });
    }

    #[gpui::test]
    fn runtime_editor_fits_agents_and_scrolls_only_its_fields_in_a_short_window(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(1360.), px(910.)));
        view.update(cx, |w, cx| {
            w.bots_event(project_data(), cx);
            w.launcher.available = AGENTS.iter().map(|a| a.id).collect();
        });
        act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
        click(cx, "project-config");
        let panel = cx.debug_bounds("bot-editor").unwrap();
        assert!(panel.size.height > px(540.));
        assert!(cx.debug_bounds("bot-editor-model").is_some());
        let scroll = view.read_with(cx, |w, _| w.dialog.form_scroll.clone());
        assert_eq!(scroll.max_offset().height, px(0.));
        let last = "bot-agent-dsh";
        assert!(
            cx.debug_bounds(last)
                .unwrap()
                .is_contained_within(&scroll.bounds())
        );

        cx.simulate_resize(size(px(760.), px(480.)));
        view.update(cx, |w, cx| {
            w.change_prefs(cx, |p| p.ui_size = 19);
            cx.notify();
        });
        cx.run_until_parked();
        let submit = cx.debug_bounds("bot-create-submit").unwrap();
        let track = cx.debug_bounds("page-scrollbar").unwrap();
        assert!(scroll.max_offset().height > px(0.));
        assert!(track.is_contained_within(&scroll.bounds()));
        let down = point(track.center().x, track.top() + px(3.));
        let up = point(track.center().x, track.bottom() - px(2.));
        cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::none());
        assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_some()));
        cx.simulate_mouse_move(up, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(up, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
        assert!((scroll.offset().y + scroll.max_offset().height).abs() < px(1.));
        assert!(
            cx.debug_bounds(last)
                .unwrap()
                .is_contained_within(&scroll.bounds())
        );
        assert_eq!(submit, cx.debug_bounds("bot-create-submit").unwrap());
    }
}
