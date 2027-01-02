use crate::ui::{
    AGENTS, Act, Cmd, Dialog, Snapshot, Update,
    tests::{act, fixture},
    typography,
};
use gpui::{
    Bounds, Modifiers, Pixels, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext,
    point, px, size,
};
use std::{path::Path, sync::Arc};

fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("missing launcher control {name}"))
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let position = bounds(cx, name).center();
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn orbit_controls_stay_reachable_across_themes_and_window_sizes(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    act(&view, cx, Act::Modal(Dialog::Quick));
    for (width, height, theme, language, font) in [
        (1360., 860., 0, 0, typography::DEFAULT_SIZE),
        (720., 480., 8, 5, typography::MAX_SIZE),
    ] {
        let viewport = size(px(width), px(height));
        cx.simulate_resize(viewport);
        view.update(cx, |w, cx| {
            w.extensions.settings.choose_theme(theme);
            w.extensions.settings.choose_language(Some(language));
            w.extensions.settings.apply();
            w.change_prefs(cx, |p| p.ui_size = font);
            cx.notify();
        });
        cx.run_until_parked();

        let panel = bounds(cx, "quick-panel");
        assert!(panel.is_contained_within(&Bounds::new(Default::default(), viewport)));
        for name in [
            "quick-search-field",
            "quick-go",
            "quick-caption",
            "quick-close",
            "quick-account",
            "quick-project",
            "quick-page",
        ] {
            assert!(bounds(cx, name).is_contained_within(&panel), "{name}");
        }

        // Hit-test the actual controls. A correctly positioned orbit can still
        // be covered by a transparent layer or its neighbours' label boxes.
        for (name, id) in [
            ("quick-agent-agy", "agy"),
            ("quick-agent-codex", "codex"),
            ("quick-agent-claude", "claude"),
            ("quick-agent-kimi", "kimi"),
            ("quick-agent-grok", "grok"),
            ("quick-agent-mcode", "mcode"),
            ("quick-agent-zcode", "zcode"),
            ("quick-agent-qoder", "qoder"),
            ("quick-agent-traecli", "traecli"),
            ("quick-agent-pi", "pi"),
            ("quick-label-mcode", "mcode"),
            ("quick-label-claude", "claude"),
        ] {
            let target = bounds(cx, name);
            assert!(target.is_contained_within(&panel), "{name}");
            cx.simulate_mouse_move(target.center(), None, Modifiers::none());
            cx.run_until_parked();
            assert_eq!(
                view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
                id,
                "{name}"
            );
        }
        // Keeping the pointer over Claude must not undo keyboard navigation.
        cx.simulate_keystrokes("right");
        assert_eq!(
            view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
            "codex"
        );
        click(cx, "quick-page");
        for (name, id) in [
            ("quick-agent-opencode", "opencode"),
            ("quick-agent-cursor-agent", "cursor-agent"),
            ("quick-agent-qwen", "qwen"),
            ("quick-agent-dsh", "dsh"),
            ("quick-label-cursor-agent", "cursor-agent"),
            ("quick-label-dsh", "dsh"),
        ] {
            let target = bounds(cx, name);
            assert!(target.is_contained_within(&panel), "{name}");
            cx.simulate_mouse_move(target.center(), None, Modifiers::none());
            cx.run_until_parked();
            assert_eq!(
                view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
                id,
                "{name}"
            );
        }
        click(cx, "quick-page");
    }
}

#[gpui::test]
fn second_arc_keeps_search_and_launch_targets_in_sync(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, _| {
        w.launcher.available.extend(["cursor-agent", "dsh"])
    });
    act(&view, cx, Act::Modal(Dialog::Quick));
    cx.simulate_input("cursor");
    click(cx, "quick-page");
    click(cx, "quick-label-cursor-agent");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "cursor-agent"))
    );
    act(&view, cx, Act::Modal(Dialog::Quick));
    click(cx, "quick-page");
    click(cx, "quick-agent-dsh");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "dsh"))
    );
}

#[gpui::test]
fn launchpad_reserves_room_for_names_with_long_cli_paths_and_large_fonts(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    view.update(cx, |w, _| {
        w.launcher.discovery.resolved.insert(
            "codex",
            format!("/{}bin/codex", "long directory/".repeat(12)).into(),
        );
    });
    act(
        &view,
        cx,
        Act::Hosts(crate::ui::hosts::Action::OpenEnvironment(None)),
    );
    for (width, font, two_columns) in [
        (1560., typography::DEFAULT_SIZE, true),
        (1100., typography::MAX_SIZE, false),
    ] {
        cx.simulate_resize(size(px(width), px(980.)));
        view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = font));
        cx.run_until_parked();
        let first = bounds(cx, "launch-agent-agy");
        let second = bounds(cx, "launch-agent-codex");
        assert_eq!(first.top() == second.top(), two_columns);
        for (name, button, id) in [
            ("launch-name-codex", second, "codex"),
            ("launch-name-dsh", bounds(cx, "launch-agent-dsh"), "dsh"),
        ] {
            let label = bounds(cx, name);
            assert!(label.is_contained_within(&button));
            let agent = AGENTS.iter().find(|agent| agent.id == id).unwrap();
            assert!(label.size.width >= typography::Role::Body.width_for(agent.name.len()));
        }
    }
}

#[gpui::test]
fn launchpad_last_row_stays_aligned_and_scrolls_into_view(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, _| w.launcher.available.push("dsh"));
    cx.simulate_resize(size(px(1360.), px(480.)));
    act(
        &view,
        cx,
        Act::Hosts(crate::ui::hosts::Action::OpenEnvironment(None)),
    );
    let first = bounds(cx, "launch-agent-codex");
    let last = bounds(cx, "launch-agent-dsh");
    assert_eq!(first.left(), last.left());
    assert_eq!(first.size.width, last.size.width);
    assert!(last.bottom() > px(480.));
    cx.simulate_event(ScrollWheelEvent {
        position: first.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-900.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(bounds(cx, "launch-agent-dsh").bottom() <= px(480.));
    click(cx, "launch-agent-dsh");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "dsh"))
    );
}

#[gpui::test]
fn search_blocks_filtered_clicks_until_cleared(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    act(&view, cx, Act::Modal(Dialog::Quick));
    let codex = bounds(cx, "quick-agent-codex").center();
    click(cx, "quick-search-field");
    assert!(view.read_with(cx, |w, _| w.dialog.quick_search));
    let search = bounds(cx, "quick-search-field");
    assert!(view.read_with(cx, |w, _| {
        search.contains(&w.dialog.quick_caret.get().center())
    }));
    cx.simulate_input("claude");
    cx.simulate_click(codex, Modifiers::none());
    view.read_with(cx, |w, _| {
        assert_eq!(w.dialog.query, "claude");
        assert_eq!(AGENTS[w.dialog.index].id, "claude");
        assert!(matches!(w.dialog.active, Some(Dialog::Quick)));
    });
    cx.simulate_input("zzz");
    click(cx, "quick-go");
    assert!(view.read_with(cx, |w, _| matches!(w.dialog.active, Some(Dialog::Quick))));
    click(cx, "quick-clear");
    assert!(view.read_with(cx, |w, _| w.dialog.query.is_empty()));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Start(..)))
    );
    click(cx, "quick-agent-codex");
    assert!(
        rx.try_iter()
            .any(|c| matches!(c, Cmd::Start(_, id, ..) if id == "codex"))
    );
}

#[gpui::test]
fn star_and_caption_launch_the_hovered_agent_once_with_the_active_profile(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    view.update(cx, |w, _| w.profile = 42);
    for name in ["quick-go", "quick-caption"] {
        act(&view, cx, Act::Modal(Dialog::Quick));
        let claude = bounds(cx, "quick-agent-claude").center();
        cx.simulate_mouse_move(claude, None, Modifiers::none());
        click(cx, name);
        assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
        let mut starts = rx.try_iter().filter(|c| matches!(c, Cmd::Start(..)));
        assert!(matches!(
            starts.next(),
            Some(Cmd::Start(root, id, None, link))
                if root == Path::new("/test") && id == "claude" && link.profile == 42
        ));
        assert!(starts.next().is_none());
    }
}

#[gpui::test]
fn quick_footer_preserves_search_and_profile(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    view.update(cx, |w, _| w.profile = 12);
    act(&view, cx, Act::Modal(Dialog::Quick));
    cx.simulate_input("cla");
    for name in ["quick-account", "quick-project"] {
        click(cx, name);
        assert!(
            view.read_with(cx, |w, _| matches!(w.dialog.active, Some(Dialog::Quick))
                && w.dialog.query == "cla"
                && w.profile == 12)
        );
    }
    let root = Path::new("/test");
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Start(..) | Cmd::Inspect(_)))
    );
    cx.simulate_keystrokes("enter");
    assert!(rx.try_iter().any(|c| matches!(c,
        Cmd::Start(path, id, None, link) if path == root && id == "claude" && link.profile == 12)));
}

#[gpui::test]
fn project_launcher_account_picker_keeps_the_selected_agent(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    view.update(cx, |w, _| {
        w.profiles = [0, 8]
            .into_iter()
            .map(|id| crate::ledger::Profile {
                id,
                label: format!("account-{id}"),
                short: 0,
                long: 0,
            })
            .collect();
    });
    act(&view, cx, Act::Deck(Some(crate::ui::Deck::ProjectHome)));
    cx.simulate_keystrokes("secondary-n");
    cx.simulate_input("cla");
    click(cx, "quick-account");
    click(cx, "launcher-account-option-1");
    assert!(rx.try_iter().any(|event| matches!(event, Cmd::Profile(8))));
    view.read_with(cx, |w, _| {
        assert!(matches!(w.dialog.active, Some(Dialog::Quick)));
        assert_eq!(w.dialog.query, "cla");
        assert_eq!(AGENTS[w.dialog.index].id, "claude");
    });
}

#[gpui::test]
fn quick_launch_waits_until_a_project_switch_finishes(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let root = Path::new("/next-project");
    act(&view, cx, Act::Inspect(root.into()));
    act(&view, cx, Act::Modal(Dialog::Quick));
    cx.simulate_input("cla");
    cx.simulate_keystrokes("enter");
    assert!(!rx.try_iter().any(|c| matches!(c, Cmd::Start(..))));
    let project = Snapshot {
        root: root.into(),
        ..Default::default()
    };
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(Update::Project(Arc::new(project), true), window, cx);
            cx.notify();
        })
    });
    cx.simulate_keystrokes("enter");
    assert!(rx.try_iter().any(|c| matches!(c,
        Cmd::Start(path, id, None, _) if path == root && id == "claude")));
}

#[gpui::test]
fn footer_buttons_follow_the_same_order_as_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    act(&view, cx, Act::Modal(Dialog::Quick));
    click(cx, "quick-next");
    assert_eq!(view.read_with(cx, |w, _| AGENTS[w.dialog.index].id), "agy");
    click(cx, "quick-previous");
    assert_eq!(
        view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
        "codex"
    );
    click(cx, "quick-escape");
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
}

#[gpui::test]
fn outside_click_dismisses_without_forwarding_input(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    act(&view, cx, Act::Modal(Dialog::Quick));
    let panel = bounds(cx, "quick-panel");
    cx.simulate_click(
        panel.origin - gpui::point(px(4.), px(4.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Start(..) | Cmd::Input(..)))
    );
}

#[gpui::test]
fn unavailable_agents_and_footer_open_their_tools_without_starting_a_session(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    for (name, expected) in [
        ("quick-label-kimi", Some(Dialog::Programs)),
        ("quick-close", None),
    ] {
        act(&view, cx, Act::Modal(Dialog::Quick));
        click(cx, name);
        view.read_with(cx, |w, _| {
            assert_eq!(
                w.dialog.active.as_ref().map(std::mem::discriminant),
                expected.as_ref().map(std::mem::discriminant),
                "{name}"
            );
        });
    }
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Start(..)))
    );
}
