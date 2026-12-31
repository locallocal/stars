use crate::ui::{
    Act, Cmd, Deck, Frame, InspectorTab, settings,
    tests::{act, fixture},
};
use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, ScrollDelta,
    ScrollWheelEvent, TestAppContext, VisualTestContext, point, px, size,
};
use std::sync::Arc;

const LEFT: &str = "resize-sidebar";
const RIGHT: &str = "resize-drawer";
const NAVIGATION: [(&str, Option<Deck>); 7] = [
    ("nav-observatory", None),
    ("nav-runs", Some(Deck::Runs)),
    ("nav-race", Some(Deck::Race)),
    ("nav-bots", Some(Deck::Bots)),
    ("nav-issues", Some(Deck::Issues)),
    ("nav-hosts", Some(Deck::Hosts)),
    ("nav-phone", Some(Deck::Remote)),
];

fn resize(cx: &mut VisualTestContext, width: f32) {
    cx.simulate_resize(size(px(width), px(900.)));
    cx.run_until_parked();
}

fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("missing control {name}"))
}

fn sidebar(cx: &mut VisualTestContext) -> [Bounds<Pixels>; 4] {
    [
        "sidebar-logo",
        "sidebar-search",
        "sidebar-first",
        "sidebar-footer",
    ]
    .map(|name| bounds(cx, name))
}

fn drag(cx: &mut VisualTestContext, name: &'static str, dx: f32) {
    let from = bounds(cx, name).center();
    let to = point(from.x + px(dx), from.y);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    assert_eq!(bounds(cx, name).center().x, to.x, "live resize of {name}");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let position = bounds(cx, name).center();
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
}

fn double_click(cx: &mut VisualTestContext, name: &'static str) {
    let position = bounds(cx, name).center();
    cx.simulate_click(position, Modifiers::none());
    cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
}

#[gpui::test]
fn workspace_and_settings_keep_the_same_sidebar_geometry(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    let original = sidebar(cx);
    assert_eq!(original[2].size.height, px(38.));
    assert_eq!(original[2].left(), px(14.));
    act(&view, cx, settings::open());
    assert_eq!(sidebar(cx), original);

    drag(cx, LEFT, 72.);
    let wider = sidebar(cx);
    assert_eq!(wider[2].size.width, original[2].size.width + px(72.));
    cx.simulate_keystrokes("escape");
    assert_eq!(sidebar(cx), wider);
    drag(cx, LEFT, -72.);
    act(&view, cx, settings::open());
    assert_eq!(sidebar(cx), original);
}

#[gpui::test]
fn navigation_preserves_sidebar_width_and_manual_collapse(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    drag(cx, LEFT, 48.);
    let expanded = sidebar(cx);
    for wide in [true, false] {
        assert!(cx.debug_bounds("nav-extensions").is_none());
        for (name, deck) in NAVIGATION {
            click(cx, name);
            view.read_with(cx, |w, _| {
                assert_eq!(w.deck, deck, "{name}");
                assert_eq!(w.obs.visible, deck.is_none(), "{name}");
                assert_eq!(w.library.current, Some(7));
            });
            if wide {
                assert_eq!(sidebar(cx), expanded, "{name}");
            } else {
                assert!(bounds(cx, name).right() <= px(super::RAIL), "{name}");
            }
        }
        act(&view, cx, Act::ToggleSide);
    }
    assert_eq!(sidebar(cx), expanded);
    drag(cx, LEFT, 32.);
    let wider = sidebar(cx);
    click(cx, "sidebar-first");
    assert_eq!(sidebar(cx), wider);
}

#[gpui::test]
fn new_session_returns_from_each_page_without_sending_terminal_input(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    for (name, _) in NAVIGATION {
        act(&view, cx, Act::Session(7));
        click(cx, name);
        assert!(
            view.read_with(cx, |w, _| w.deck.is_some() || w.obs.visible),
            "{name}"
        );
        click(cx, "sidebar-first");
        view.read_with(cx, |w, _| {
            assert!(w.deck.is_none() && !w.obs.visible, "{name}");
            assert_eq!(w.library.current, None, "{name}");
        });
    }
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Start(..) | Cmd::Close(..)
    )));
}

#[gpui::test]
fn narrow_tools_scroll_separately_and_keep_the_sidebar_reachable(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 720.);
    let toggle = if cfg!(target_os = "macos") {
        "cmd-\\"
    } else {
        "ctrl-\\"
    };
    click(cx, "nav-observatory");
    assert_eq!(bounds(cx, "tool-content").right(), px(720.));
    cx.simulate_keystrokes(toggle);
    let expanded = sidebar(cx);
    let initial = bounds(cx, "tool-content");
    assert_eq!(initial.left(), px(260.));
    for (dx, dy) in [(0., -80.), (-80., 0.)] {
        cx.simulate_event(ScrollWheelEvent {
            position: point(px(430.), px(310.)),
            delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(bounds(cx, "tool-content").left(), initial.left() + px(dx));
        assert_eq!(sidebar(cx), expanded);
    }
    click(cx, "nav-runs");
    assert_eq!(bounds(cx, "tool-content").left(), initial.left());
    click(cx, "back-workspace");
    assert!(view.read_with(cx, |w, _| w.on_workspace() && w.library.current == Some(7)));
    assert_eq!(sidebar(cx), expanded);
    click(cx, "nav-bots");
    cx.simulate_keystrokes(toggle);
    assert!(bounds(cx, "nav-bots").right() <= px(super::RAIL));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.on_workspace()));
    assert!(bounds(cx, "nav-bots").right() <= px(super::RAIL));
}

#[gpui::test]
fn resizing_and_resetting_one_side_preserves_the_other(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    let left = bounds(cx, LEFT);
    let right = bounds(cx, RIGHT);
    drag(cx, LEFT, 60.);
    drag(cx, RIGHT, -90.);
    let wider_left = bounds(cx, LEFT);
    let wider_right = bounds(cx, RIGHT);
    assert_eq!(
        view.read_with(cx, |w, _| (w.layout.sidebar_width, w.layout.drawer_width)),
        (320., 430.)
    );
    for tab in [
        InspectorTab::Diff,
        InspectorTab::Prompts,
        InspectorTab::Browser,
        InspectorTab::Files,
    ] {
        act(&view, cx, Act::Tab(tab));
        assert_eq!(bounds(cx, RIGHT), wider_right);
    }

    resize(cx, 760.);
    resize(cx, 1440.);
    for toggle in [Act::ToggleSide, Act::ToggleDrawer] {
        act(&view, cx, toggle.clone());
        act(&view, cx, toggle);
    }
    assert_eq!(bounds(cx, LEFT), wider_left);
    assert_eq!(bounds(cx, RIGHT), wider_right);
    double_click(cx, RIGHT);
    assert_eq!(bounds(cx, RIGHT), right);
    assert_eq!(bounds(cx, LEFT), wider_left);
    double_click(cx, LEFT);
    assert_eq!(bounds(cx, LEFT), left);
    assert_eq!(bounds(cx, RIGHT), right);
}

#[gpui::test]
fn resizing_over_a_mouse_aware_terminal_only_changes_its_size(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    view.update(cx, |w, _| {
        w.library.frames.insert(
            7,
            Arc::new(Frame {
                mouse: true,
                ..Default::default()
            }),
        );
    });
    let before = view.read_with(cx, |w, _| w.terminal.last_size.get());
    let from = bounds(cx, LEFT).center();
    let to = point(from.x + px(90.), from.y);
    assert!(view.read_with(cx, |w, _| w.terminal.bounds.get().contains(&to)));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    let during = view.read_with(cx, |w, _| w.terminal.last_size.get());
    assert!(during.0 < before.0 && during.1 == before.1);
    cx.simulate_mouse_up(point(to.x, px(-5.)), MouseButton::Left, Modifiers::none());

    // A subsequent drag outside the grip must not pick up the old gesture.
    cx.simulate_mouse_move(
        point(px(90.), px(90.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    assert_eq!(bounds(cx, LEFT).center().x, to.x);
    drag(cx, RIGHT, -64.);
    double_click(cx, RIGHT);
    double_click(cx, LEFT);
    assert_eq!(view.read_with(cx, |w, _| w.library.current), Some(7));
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Start(..) | Cmd::Close(..)
    )));
}

#[test]
fn narrow_windows_only_limit_the_rendered_widths() {
    let mut state = super::State::default();
    let narrow = state.measure(720.);
    assert!(state.compact && !narrow.expanded);
    assert_eq!(
        (narrow.sidebar, narrow.drawer, narrow.center),
        (56., 0., 664.)
    );
    let normal = state.measure(1100.);
    assert!(normal.expanded && !normal.overlay);
    assert_eq!(
        (normal.sidebar, normal.drawer, normal.center),
        (260., 340., 500.)
    );

    state.sidebar = Some(true);
    state.drawer = Some(true);
    state.drawer_width = 600.;
    state.sidebar_width = 400.;
    for width in [720., 800., 960., 1000., 1020., 1100., 1280., 1360., 1440.] {
        let columns = state.measure(width);
        assert_eq!(columns.sidebar, state.expanded_width(width));
        assert!((200.0..=400.).contains(&columns.sidebar));
        assert!((260.0..=600.).contains(&columns.drawer));
        assert!(columns.center >= 360.);
        assert_eq!(columns.overlay, width - columns.sidebar < 620.);
        assert!(columns.sidebar + columns.drawer <= width);
    }
    let wide = state.measure(1440.);
    assert_eq!((wide.sidebar, wide.drawer, wide.center), (400., 600., 440.));
}

#[gpui::test]
fn constrained_drawer_remains_resizable_without_losing_split_focus(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    act(&view, cx, Act::Chat(crate::ui::chat::Action::Split));
    act(&view, cx, Act::Chat(crate::ui::chat::Action::Focus(false)));
    view.update(cx, |w, _| {
        w.layout.sidebar = Some(true);
        w.layout.drawer = Some(true);
    });
    resize(cx, 720.);
    drag(cx, RIGHT, 56.);
    drag(cx, LEFT, -48.);
    assert!(!view.read_with(cx, |w, _| w.composing()));
    act(&view, cx, settings::open());
    cx.simulate_keystrokes("escape");
    resize(cx, 1440.);
    view.read_with(cx, |w, _| {
        assert!(w.split && !w.chat_focus);
        assert_eq!(
            (w.layout.sidebar_width, w.layout.drawer_width),
            (212., 284.)
        );
    });
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn activity_aligns_with_nested_sessions_and_survives_rail_and_font_changes(
    cx: &mut TestAppContext,
) {
    let (view, cx, _rx) = fixture(cx);
    view.update(cx, |w, cx| {
        let mut second = w.library.items[0].clone();
        second.id = 8;
        second.link.parent = Some(7);
        second.link.kind = "review".into();
        second.metrics.status = "等待输入".into();
        w.library.items.push(second);
        cx.notify();
    });
    for (width, font) in [(1440., 13), (960., 19), (720., 19)] {
        cx.simulate_resize(size(px(width), px(1120.)));
        view.update(cx, |w, cx| {
            w.layout.sidebar = Some(true);
            w.change_prefs(cx, |p| p.ui_size = font);
            cx.notify();
        });
        cx.run_until_parked();
        let pill = bounds(cx, "telemetry-pill");
        let signal = bounds(cx, "header-activity");
        let tree = bounds(cx, "project-tree-0");
        let first = bounds(cx, "session-row-7");
        let second = bounds(cx, "session-row-8");
        let tools = bounds(cx, "telemetry-tools");
        assert_eq!(signal.size.width, px(14.));
        assert!(pill.contains(&signal.center()) && pill.right() <= tools.left());
        assert!(tools.right() <= px(width));
        assert_eq!(second.left() - first.left(), px(9.));
        assert_eq!(second.top() - first.bottom(), px(super::navigation::SPACE));
        assert_eq!(tree.bottom(), second.bottom());
        assert_eq!(first.size.height, super::connections::row_height());
        act(&view, cx, Act::Session(8));
        assert_eq!(bounds(cx, "telemetry-pill"), pill);
        act(&view, cx, Act::ToggleSide);
        assert!(bounds(cx, "nav-observatory").right() <= px(super::RAIL));
        assert!(bounds(cx, "rail-status-8").right() <= px(super::RAIL));
        act(&view, cx, Act::Session(7));
    }
    click(cx, "telemetry-pill");
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog.active,
        Some(crate::ui::Dialog::Metrics)
    )));
}
