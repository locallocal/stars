use crate::ui::{
    Act, Cmd, Frame, InspectorTab, settings,
    tests::{act, fixture},
};
use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, TestAppContext,
    VisualTestContext, point, px, size,
};
use std::sync::Arc;

const LEFT: &str = "resize-sidebar";
const RIGHT: &str = "resize-drawer";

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
