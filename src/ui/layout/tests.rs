use super::SidebarMode;
use crate::ui::{
    Act, Cmd, Deck, Dialog, Frame, InspectorTab, Update, settings,
    tests::{act, fixture},
};
use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, ScrollDelta,
    ScrollWheelEvent, TestAppContext, VisualTestContext, point, px, size,
};
use std::sync::Arc;

const LEFT: &str = "resize-sidebar";
const RIGHT: &str = "resize-drawer";
const FOOTER_ACTIONS: [&str; 3] = ["nav-observatory", "open-settings", "toggle-rail"];
const NAVIGATION: [(&str, Option<Deck>); 3] = [
    ("nav-observatory", None),
    ("nav-bots", Some(Deck::Bots)),
    ("nav-hosts", Some(Deck::Hosts)),
];

fn resize(cx: &mut VisualTestContext, width: f32) {
    cx.simulate_resize(size(px(width), px(900.)));
    cx.run_until_parked();
}

fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("missing control {name}"))
}

fn sidebar(cx: &mut VisualTestContext) -> [Bounds<Pixels>; 3] {
    ["sidebar-logo", "sidebar-first", "sidebar-footer"].map(|name| bounds(cx, name))
}

fn settings_sidebar(cx: &mut VisualTestContext) -> [Bounds<Pixels>; 3] {
    ["sidebar-logo", "sidebar-search", "sidebar-footer"].map(|name| bounds(cx, name))
}

fn workspace_rail(cx: &mut VisualTestContext) -> [Bounds<Pixels>; 6] {
    let [usage, settings, expand] = FOOTER_ACTIONS;
    let icons = [
        "nav-folder",
        "nav-bots",
        "nav-hosts",
        usage,
        settings,
        expand,
    ]
    .map(|name| bounds(cx, name));
    for pair in icons.windows(2) {
        assert_eq!(pair[0].size, pair[1].size);
        assert_eq!(pair[0].left(), pair[1].left());
        assert!(pair[0].bottom() < pair[1].top());
    }
    assert!(icons[0].left() >= px(0.) && icons[0].right() <= px(super::RAIL));
    // GPUI retains selector bounds from previous frames, including the
    // full sidebar. Only controls inside the current rail count here.
    let rail = bounds(cx, "compact-nav");
    assert!(icons.iter().all(|b| b.is_contained_within(&rail)));
    let footer = bounds(cx, "sidebar-footer");
    assert!(footer.is_contained_within(&rail));
    assert!(icons[3..].iter().all(|b| b.is_contained_within(&footer)));
    assert_eq!(footer.bottom(), rail.bottom() - px(13.));
    for name in [
        "sidebar-logo",
        "sidebar-search",
        "cycle-sessions",
        "new-temp-session",
        "nav-sparkle",
        "nav-grid",
        "rail-session-7",
    ] {
        assert!(
            cx.debug_bounds(name)
                .is_none_or(|old| !old.is_contained_within(&rail)),
            "unexpected rail control {name}"
        );
    }
    icons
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
fn project_disclosure_collapses_only_its_own_sessions(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(1200.)));
    view.update(cx, |w, cx| {
        w.roots.extend(["/other".into(), "/empty".into()]);
        let mut nested = w.library.items[0].clone();
        nested.id = 8;
        nested.link.parent = Some(7);
        let mut other = w.library.items[0].clone();
        other.id = 9;
        other.root = "/other".into();
        w.library.items.extend([nested, other]);
        cx.notify();
    });
    cx.run_until_parked();
    let first = bounds(cx, "sidebar-project-0");
    let second = bounds(cx, "sidebar-project-1");
    let other_height = bounds(cx, "sidebar-project-2").top() - second.top();
    let gap = px(super::navigation::SPACE);
    assert!(cx.debug_bounds("nav-sparkle").is_none());
    assert!(cx.debug_bounds("nav-grid").is_none());
    assert!(cx.debug_bounds("new-temp-session").is_none());
    assert!(cx.debug_bounds("toggle-project-2").is_none());
    assert_eq!(bounds(cx, "session-row-7").top(), first.bottom() + gap);
    assert!(bounds(cx, "session-row-8").bottom() < second.top());
    assert!(other_height > second.size.height + gap);

    click(cx, "toggle-project-0");
    let folded = bounds(cx, "sidebar-project-1");
    assert_eq!(folded.top(), first.bottom() + gap);
    assert_eq!(
        bounds(cx, "sidebar-project-2").top() - folded.top(),
        other_height
    );
    click(cx, "toggle-project-1");
    assert_eq!(bounds(cx, "sidebar-project-2").top(), folded.bottom() + gap);
    view.read_with(cx, |w, _| {
        assert_eq!(w.library.current, Some(7));
        assert_eq!(w.library.running(), 3);
        assert_eq!(w.layout.collapsed_projects.len(), 2);
    });
    click(cx, "toggle-project-0");
    assert_eq!(bounds(cx, "sidebar-project-1"), second);
    assert_eq!(bounds(cx, "sidebar-project-2").top(), second.bottom() + gap);
    click(cx, "toggle-project-1");
    assert_eq!(
        bounds(cx, "sidebar-project-2").top() - second.top(),
        other_height
    );
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Inspect(_) | Cmd::Close(_) | Cmd::Forget(_)))
    );
}

#[gpui::test]
fn project_options_appear_on_hover_and_remove_only_through_confirmation(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    view.update(cx, |w, cx| {
        w.roots.push("/other".into());
        cx.notify();
    });
    cx.run_until_parked();
    // The invisible trigger reserves space. Only its visible child is painted.
    assert!(cx.debug_bounds("project-dots-0").is_none());
    assert!(cx.debug_bounds("project-dots-1").is_none());
    let row = bounds(cx, "sidebar-project-1");
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.run_until_parked();
    let menu = bounds(cx, "project-options-1");
    assert!(bounds(cx, "project-dots-1").is_contained_within(&menu));
    assert!(cx.debug_bounds("project-dots-0").is_none());
    assert!(menu.is_contained_within(&row));
    assert_eq!(menu.right(), row.right());
    assert!(cx.debug_bounds("remove-project-1").is_none());
    cx.simulate_mouse_move(menu.center(), None, Modifiers::none());
    click(cx, "project-options-1");
    assert!(view.read_with(cx, |w, _| w.dropdown.is_some() && w.dialog.active.is_none()));
    cx.simulate_keystrokes("end enter");
    assert!(view.read_with(cx, |w, _| matches!(
        &w.dialog.active, Some(Dialog::Remove(path)) if path == &w.roots[1]
    )));
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Inspect(_) | Cmd::Forget(_)))
    );
    act(&view, cx, Act::Dismiss);
    let current = bounds(cx, "sidebar-project-0");
    cx.simulate_mouse_move(current.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert!(bounds(cx, "project-dots-0").is_contained_within(&current));
    click(cx, "sidebar-project-0");
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Inspect(path) if path == std::path::Path::new("/test")))
    );
}

#[gpui::test]
fn only_the_last_clicked_project_can_open_its_home(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    view.update(cx, |w, cx| {
        w.roots.push("/other".into());
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "sidebar-project-1");
    click(cx, "sidebar-project-0");
    let inspected = rx
        .try_iter()
        .filter_map(|cmd| match cmd {
            Cmd::Inspect(path) => Some(path),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        inspected,
        [
            std::path::Path::new("/other"),
            std::path::Path::new("/test")
        ]
    );
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            let current = w.project.clone().unwrap();
            let earlier = crate::projects::Snapshot {
                root: "/other".into(),
                ..Default::default()
            };
            w.update(Update::Project(Arc::new(earlier), true), window, cx);
            assert!(w.busy && w.workspace.pending.is_some());
            assert_eq!(w.root().as_ref(), Some(&current.root));
            w.update(Update::Project(current, true), window, cx);
            assert_eq!(w.deck, Some(Deck::ProjectHome));
            assert_eq!(w.library.current, Some(7));
            assert!(!w.busy && w.workspace.pending.is_none());
        })
    });
}

#[gpui::test]
fn new_session_shortcut_preserves_the_selected_session(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    rx.try_iter().for_each(drop);
    cx.simulate_keystrokes("secondary-n");
    assert!(cx.debug_bounds("quick-agent-codex").is_some());
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |w, _| {
        assert_eq!(w.library.current, Some(7));
        assert!(w.dialog.active.is_none() && w.on_workspace());
    });
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Start(..) | Cmd::Close(..) | Cmd::Select(_) | Cmd::Input(..)
    )));
}

#[gpui::test]
fn inactive_project_menu_launches_only_after_the_target_is_ready(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    let other = std::path::PathBuf::from("/other");
    view.update(cx, |w, cx| {
        w.roots.push(other.clone());
        cx.notify();
    });
    cx.run_until_parked();
    let menu = bounds(cx, "project-options-1");
    cx.simulate_mouse_move(menu.center(), None, Modifiers::none());
    cx.run_until_parked();
    click(cx, "project-options-1");
    click(cx, "space-pick-0");
    assert!(cx.debug_bounds("quick-agent-codex").is_none());
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Inspect(root) if root == other))
    );
    assert_eq!(view.read_with(cx, |w, _| w.library.current), Some(7));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            // An earlier inspection can finish after the menu action.
            let previous = w.project.clone().unwrap();
            w.update(Update::Project(previous, true), window, cx);
            assert!(w.busy && w.launcher.loading_project);
            assert_eq!(w.library.current, Some(7));
            let snapshot = crate::projects::Snapshot {
                root: other.clone(),
                ..Default::default()
            };
            w.update(Update::Project(Arc::new(snapshot), true), window, cx);
            assert!(!w.busy && !w.launcher.loading_project);
            assert_eq!(w.deck, Some(Deck::ProjectHome));
            assert!(matches!(w.dialog.active, Some(Dialog::Quick)));
            assert_eq!(w.root(), Some(other.clone()));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(..) | Cmd::OpenHost(..)))
    );
    click(cx, "quick-agent-codex");
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd,Cmd::Start(path, agent,_,_) if path==other && agent=="codex"))
    );
}

#[gpui::test]
fn project_disclosure_survives_refresh_and_reordering_but_not_removal(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    click(cx, "toggle-project-0");
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            let project = w.project.clone().unwrap();
            w.update(Update::Project(project.clone(), false), window, cx);
            let roots = vec!["/other".into(), project.root.clone(), "/third".into()];
            w.update(Update::Library(roots, w.library.items.clone()), window, cx);
            assert!(w.layout.collapsed_projects.contains(&project.root));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        bounds(cx, "sidebar-project-2").top(),
        bounds(cx, "sidebar-project-1").bottom() + px(super::navigation::SPACE)
    );
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(Update::Library(vec![], vec![]), window, cx);
            assert!(w.layout.collapsed_projects.is_empty());
        })
    });
}

#[gpui::test]
fn environment_scrollbar_stays_within_the_center_pane(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(1200.), px(480.)));
    act(
        &view,
        cx,
        Act::Hosts(crate::ui::hosts::Action::OpenEnvironment(None)),
    );
    let track = bounds(cx, "page-scrollbar");
    let agent = bounds(cx, "launch-agent-codex");
    let footer = bounds(cx, "sidebar-footer");
    assert!(track.left() > agent.right() && track.top() > px(super::HEADER));
    cx.simulate_click(
        point(track.center().x, track.bottom() - px(2.)),
        Modifiers::none(),
    );
    assert!(bounds(cx, "launch-agent-codex").top() < agent.top());
    assert_eq!(bounds(cx, "sidebar-footer"), footer);
    cx.simulate_click(
        point(track.center().x, track.top() + px(2.)),
        Modifiers::none(),
    );
    assert_eq!(bounds(cx, "launch-agent-codex"), agent);
}

#[gpui::test]
fn project_scrollbar_reaches_the_last_project_without_resizing_the_sidebar(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    view.update(cx, |w, cx| {
        w.roots
            .extend((1..60).map(|i| format!("/example-{i}").into()));
        cx.notify();
    });
    for height in [900., 540.] {
        cx.simulate_resize(size(px(1280.), px(height)));
        cx.run_until_parked();
        let scroll = view.read_with(cx, |w, _| {
            if height >= 780. {
                w.layout.project_scroll.clone()
            } else {
                w.layout.navigation_scroll.clone()
            }
        });
        let track = bounds(cx, "sidebar-scrollbar");
        let grip = bounds(cx, LEFT);
        let footer = bounds(cx, "sidebar-footer");
        let search = bounds(cx, "header-search");
        assert_eq!(track.left(), scroll.bounds().right());
        assert_eq!(track.size.height, scroll.bounds().size.height);
        assert!(track.right() < grip.left() && track.bottom() < footer.top());
        assert!(scroll.max_offset().height > track.size.height);

        let start = point(track.center().x, track.top() + px(6.));
        let end = point(start.x, track.bottom() - px(1.));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_some()));
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
        assert!((scroll.offset().y + scroll.max_offset().height).abs() <= px(1.));
        assert!(bounds(cx, "sidebar-project-59").is_contained_within(&scroll.bounds()));
        assert_eq!(bounds(cx, LEFT), grip);
        assert_eq!(bounds(cx, "sidebar-footer"), footer);
        assert_eq!(bounds(cx, "header-search"), search);
        assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));

        cx.simulate_click(start, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(scroll.offset().y, px(0.));
        for position in [scroll.bounds().center(), track.center()] {
            let previous = scroll.offset().y;
            cx.simulate_event(ScrollWheelEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(-80.))),
                ..Default::default()
            });
            cx.run_until_parked();
            assert!(scroll.offset().y < previous);
        }
    }
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Inspect(_) | Cmd::Close(_)))
    );
}

#[gpui::test]
fn project_scrollbar_is_inactive_when_the_list_fits(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    let track = bounds(cx, "sidebar-scrollbar");
    let scroll = view.read_with(cx, |w, _| w.layout.project_scroll.clone());
    assert_eq!(scroll.max_offset().height, px(0.));
    cx.simulate_mouse_down(track.center(), MouseButton::Left, Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
    cx.simulate_mouse_up(track.center(), MouseButton::Left, Modifiers::none());
    drag(cx, LEFT, 40.);
    assert_eq!(
        bounds(cx, "sidebar-scrollbar").right(),
        track.right() + px(40.)
    );
}

#[gpui::test]
fn workspace_projects_use_the_space_occupied_by_search_in_settings(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    let original = sidebar(cx);
    assert!(cx.debug_bounds("sidebar-search").is_none());
    assert_eq!(original[1].size.height, px(38.));
    assert_eq!(original[1].left(), px(14.));
    act(&view, cx, settings::open());
    assert_eq!(settings_sidebar(cx), original);
    assert!(bounds(cx, "sidebar-first").top() > original[1].bottom());

    drag(cx, LEFT, 72.);
    let wider = settings_sidebar(cx);
    assert_eq!(wider[1].size.width, original[1].size.width + px(72.));
    cx.simulate_keystrokes("escape");
    assert_eq!(sidebar(cx), wider);
    drag(cx, LEFT, -72.);
    act(&view, cx, settings::open());
    assert_eq!(settings_sidebar(cx), original);
}

#[gpui::test]
fn header_search_opens_quick_search_in_all_sidebar_modes(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    let search = bounds(cx, "header-search");
    for mode in [SidebarMode::Full, SidebarMode::Rail, SidebarMode::Immersive] {
        match mode {
            SidebarMode::Full => (),
            SidebarMode::Rail => click(cx, "toggle-rail"),
            SidebarMode::Immersive => click(cx, "toggle-left"),
        }
        assert_eq!(bounds(cx, "header-search"), search);
        click(cx, "header-search");
        cx.simulate_input("codex");
        view.read_with(cx, |w, _| {
            assert!(matches!(w.dialog.active, Some(Dialog::Jump)));
            assert_eq!(w.dialog.form.text, "codex");
        });
        cx.simulate_keystrokes("escape");
        view.read_with(cx, |w, _| {
            assert!(w.dialog.active.is_none());
            assert_eq!(w.layout.mode(), mode);
            assert_eq!(w.library.current, Some(7));
        });
    }
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn navigation_preserves_sidebar_width_and_manual_collapse(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    drag(cx, LEFT, 48.);
    let expanded = sidebar(cx);
    for wide in [true, false] {
        assert!(cx.debug_bounds("nav-extensions").is_none());
        assert!(cx.debug_bounds("nav-phone").is_none());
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
        click(cx, "open-settings");
        click(cx, "settings-remote");
        assert!(cx.debug_bounds("remote-power").is_some());
        assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Settings));
        cx.simulate_keystrokes("escape");
        assert!(view.read_with(cx, |w, _| w.on_workspace() && w.library.current == Some(7)));
        click(cx, if wide { "toggle-rail" } else { "nav-folder" });
    }
    assert_eq!(sidebar(cx), expanded);
    drag(cx, LEFT, 32.);
    let wider = sidebar(cx);
    click(cx, "workspace-host-0");
    assert!(cx.debug_bounds("launch-agent-codex").is_some());
    assert_eq!(sidebar(cx), wider);
}

#[gpui::test]
fn tool_pages_share_the_assistant_header_and_content_geometry(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    for (width, font, lang, theme) in [(1360., 13, 0, 0), (720., 19, 5, 8)] {
        resize(cx, width);
        view.update(cx, |w, cx| {
            w.extensions.settings.choose_theme(theme);
            w.extensions.settings.choose_language(Some(lang));
            w.extensions.settings.apply();
            w.change_prefs(cx, |p| p.ui_size = font);
            cx.notify();
        });
        cx.run_until_parked();
        let mut origin = None;
        for (name, deck) in NAVIGATION {
            if width == 720. {
                act(
                    &view,
                    cx,
                    deck.map_or(Act::Dashboard, |d| Act::Deck(Some(d))),
                );
            } else {
                click(cx, name);
            }
            assert_eq!(view.read_with(cx, |w, _| w.deck), deck, "{name}");
            let page = bounds(cx, "tool-content");
            let header = bounds(cx, "tool-header");
            let heading = bounds(cx, "tool-heading");
            let refresh = bounds(
                cx,
                if deck == Some(Deck::Bots) {
                    "bots-add"
                } else {
                    "tool-refresh"
                },
            );
            let body = bounds(cx, "tool-body");
            assert_eq!(header.origin, page.origin, "{name}");
            assert_eq!(header.right(), page.right(), "{name}");
            assert_eq!(
                heading.origin,
                *origin.get_or_insert(heading.origin),
                "{name}"
            );
            assert!(refresh.is_contained_within(&header), "{name}");
            assert!(heading.right() < refresh.left(), "{name}");
            if deck.is_none() {
                let tabs = bounds(cx, "tool-tabs");
                assert_eq!(tabs.top(), header.bottom(), "{name}");
                assert_eq!(tabs.bottom(), body.top(), "{name}");
            } else {
                assert_eq!(body.top(), header.bottom(), "{name}");
            }
            assert_eq!(body.bottom(), page.bottom(), "{name}");
            assert_eq!(body.size.width, page.size.width, "{name}");
        }
    }
}

#[gpui::test]
fn new_session_opens_quick_launch_and_preserves_the_underlying_page(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    for (name, _) in NAVIGATION {
        act(&view, cx, Act::Session(7));
        click(cx, name);
        assert!(
            view.read_with(cx, |w, _| w.deck.is_some() || w.obs.visible),
            "{name}"
        );
        let before = view.read_with(cx, |w, _| (w.deck, w.obs.visible, w.library.current));
        let project = bounds(cx, "sidebar-project-0");
        cx.simulate_mouse_move(project.center(), None, Modifiers::none());
        cx.run_until_parked();
        click(cx, "project-options-0");
        click(cx, "space-pick-0");
        assert!(cx.debug_bounds("quick-agent-codex").is_some());
        cx.simulate_keystrokes("escape");
        view.read_with(cx, |w, _| {
            assert!(w.dialog.active.is_none(), "{name}");
            assert_eq!((w.deck, w.obs.visible, w.library.current), before, "{name}");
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
    act(&view, cx, Act::Dashboard);
    assert_eq!(bounds(cx, "tool-content").right(), px(720.));
    cx.simulate_keystrokes(toggle);
    assert_eq!(bounds(cx, "tool-content").left(), px(0.));
    assert!(view.read_with(cx, |w, _| w.layout.immersive()));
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
    click(cx, "nav-hosts");
    assert_eq!(bounds(cx, "tool-content").left(), initial.left());
    click(cx, "back-workspace");
    assert!(view.read_with(cx, |w, _| w.on_workspace() && w.library.current == Some(7)));
    assert_eq!(sidebar(cx), expanded);
    click(cx, "nav-bots");
    click(cx, "toggle-rail");
    assert!(bounds(cx, "nav-bots").right() <= px(super::RAIL));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.on_workspace()));
    assert!(bounds(cx, "nav-bots").right() <= px(super::RAIL));
}

#[gpui::test]
fn narrow_footer_preserves_all_three_buttons_at_maximum_font_size(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    drag(cx, LEFT, -60.);
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.ui_size = crate::ui::typography::MAX_SIZE)
    });
    cx.run_until_parked();
    assert_eq!(bounds(cx, LEFT).center().x, px(200.));
    let footer = bounds(cx, "sidebar-footer");
    let side = px(super::navigation::GLYPH_BUTTON);
    let mut previous = bounds(cx, "cycle-sessions");
    assert!(previous.size.width >= side);
    // The label takes all remaining space when the keycap is omitted.
    assert!(previous.right() - bounds(cx, "cycle-label").right() < px(10.));
    for name in FOOTER_ACTIONS {
        let button = bounds(cx, name);
        assert_eq!(button.size, size(side, side), "{name}");
        assert!(button.is_contained_within(&footer));
        assert!(previous.right() < button.left());
        previous = button;
    }
    assert!(cx.debug_bounds("accounts").is_none());
}

#[gpui::test]
fn rail_footer_expands_to_saved_width_without_leaving_dashboard(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    drag(cx, LEFT, 50.);
    let expanded = sidebar(cx);
    let toggle = bounds(cx, "toggle-left");
    click(cx, "toggle-rail");
    let icons = workspace_rail(cx);
    click(cx, "nav-observatory");
    assert!(view.read_with(cx, |w, _| w.obs.visible));
    assert_eq!(workspace_rail(cx), icons);
    assert_eq!(bounds(cx, "toggle-left"), toggle);
    click(cx, "toggle-rail");
    assert_eq!(sidebar(cx), expanded);
    assert!(view.read_with(cx, |w, _| w.obs.visible
        && w.layout.mode() == SidebarMode::Full));
}

#[gpui::test]
fn switches_are_independent_and_immersive_mode_survives_settings(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    drag(cx, LEFT, 78.);
    let expanded = sidebar(cx);
    assert!(bounds(cx, "cycle-shortcut").is_contained_within(&bounds(cx, "cycle-sessions")));
    let drawer = bounds(cx, RIGHT);
    let full = view.read_with(cx, |w, _| w.terminal.bounds.get());
    click(cx, "toggle-rail");
    let rail = view.read_with(cx, |w, _| w.terminal.bounds.get());
    assert_eq!(full.left() - rail.left(), px(338. - super::RAIL));
    workspace_rail(cx);
    assert!(bounds(cx, "open-settings").is_contained_within(&bounds(cx, "sidebar-footer")));
    assert!(cx.debug_bounds("accounts").is_none());
    click(cx, "toggle-left");
    let immersive = view.read_with(cx, |w, _| w.terminal.bounds.get());
    assert_eq!(rail.left() - immersive.left(), px(super::RAIL));
    assert_eq!(bounds(cx, RIGHT), drawer);
    assert!(view.read_with(cx, |w, _| w.layout.immersive()));
    assert!(bounds(cx, "open-settings").is_contained_within(&bounds(cx, "telemetry-tools")));
    click(cx, "open-settings");
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Settings));
    assert_eq!(settings_sidebar(cx), expanded);
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.layout.immersive()));
    click(cx, "toggle-left");
    assert_eq!(sidebar(cx), expanded);
    assert_eq!(view.read_with(cx, |w, _| w.terminal.bounds.get()), full);
}

#[gpui::test]
fn rail_keeps_workspace_sections_and_footer_even_with_many_sessions(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(480.)));
    view.update(cx, |w, cx| {
        let first = w.library.items[0].clone();
        w.library
            .items
            .extend((8..=206).map(|id| crate::ui::Session {
                id,
                ..first.clone()
            }));
        cx.notify();
    });
    cx.run_until_parked();
    let icons = workspace_rail(cx);
    assert!(icons[5].bottom() <= px(480.));
    assert!(cx.debug_bounds("rail-session-206").is_none());
    act(&view, cx, Act::Session(206));
    for (name, page) in [("nav-bots", Deck::Bots), ("nav-hosts", Deck::Hosts)] {
        click(cx, name);
        view.read_with(cx, |w, _| {
            assert_eq!(w.deck, Some(page));
            assert_eq!(w.library.current, Some(206));
            assert_eq!(w.layout.mode(), SidebarMode::Rail);
        });
        assert_eq!(workspace_rail(cx), icons);
        assert!(cx.debug_bounds("rail-session-206").is_none());
    }
    act(&view, cx, Act::Session(7));
    view.update(cx, |w, cx| {
        w.library.items.truncate(1);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(workspace_rail(cx), icons);
    click(cx, "nav-folder");
    assert_eq!(
        view.read_with(cx, |w, _| w.layout.mode()),
        SidebarMode::Full
    );
    assert!(cx.debug_bounds("sidebar-project-0").is_some());
    click(cx, "nav-folder");
    assert!(view.read_with(cx, |w, _| !w.workspace.open(1)));
    click(cx, "toggle-rail");
    assert_eq!(workspace_rail(cx), icons);
    click(cx, "nav-folder");
    assert!(view.read_with(cx, |w, _| w.workspace.open(1)));
    assert!(cx.debug_bounds("sidebar-project-0").is_some());
    assert_eq!(view.read_with(cx, |w, _| w.library.current), Some(7));
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Input(..) | Cmd::Start(..)))
    );
}

#[gpui::test]
fn reduced_motion_switches_immediately_and_losing_focus_dismisses_peek(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1200.);
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.background.reduced_motion = true)
    });
    rx.try_iter().for_each(drop);
    click(cx, "toggle-left");
    assert!(view.read_with(cx, |w, _| w.layout.immersive() && !w.layout.sliding()));
    click(cx, "session-edge");
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |w, _| w.layout.peek.is_open()));
    click(cx, "session-edge");
    assert!(view.read_with(cx, |w, _| w.layout.peek.is_open()));
    cx.deactivate_window();
    assert!(view.read_with(cx, |w, _| w.layout.immersive() && !w.layout.peek.is_open()));
    assert_eq!(
        rx.try_iter()
            .filter(|cmd| matches!(cmd, Cmd::Size(7, ..)))
            .count(),
        1
    );
}

#[gpui::test]
fn immersive_peek_switches_live_sessions_without_resizing_or_typing(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1220.);
    view.update(cx, |w, cx| {
        for (id, status) in [(8, "等待输入"), (9, "空闲"), (10, "已退出")] {
            let mut session = w.library.items[0].clone();
            session.id = id;
            session.metrics.status = status.into();
            session.metrics.context_pct = None;
            if id == 10 {
                session.pid = None;
                session.exit = Some(0);
            }
            w.library.items.push(session);
        }
        cx.notify();
    });
    click(cx, "toggle-left");
    let before = view.read_with(cx, |w, _| w.terminal.bounds.get());
    let edge = bounds(cx, "session-edge");
    for strip in ["edge-running", "edge-attention", "edge-done"] {
        assert!(edge.contains(&bounds(cx, strip).center()));
    }
    assert!(edge.right() <= before.left());
    rx.try_iter().for_each(drop);
    cx.simulate_mouse_move(edge.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.layout.peek.is_open()));
    let panel = bounds(cx, "session-peek");
    assert!(panel.left() >= edge.right());
    assert!(cx.debug_bounds("peek-session-10").is_none());
    assert!(panel.contains(&bounds(cx, "peek-session-8").center()));
    cx.simulate_mouse_move(panel.center(), None, Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.layout.peek.is_open()));
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |w, _| w.layout.peek.is_open()));
    click(cx, "session-edge");
    assert!(view.read_with(cx, |w, _| w.layout.peek.is_open()));
    click(cx, "peek-session-7");
    assert!(!view.read_with(cx, |w, _| w.layout.peek.is_open()));
    click(cx, "session-edge");
    cx.simulate_mouse_move(point(px(770.), px(330.)), None, Modifiers::none());
    assert!(!view.read_with(cx, |w, _| w.layout.peek.is_open()));
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Input(..) | Cmd::Size(..) | Cmd::Select(..)))
    );
    click(cx, "session-edge");
    click(cx, "peek-session-8");
    view.read_with(cx, |w, _| {
        assert_eq!(w.library.current, Some(8));
        assert!(w.layout.immersive() && !w.layout.peek.is_open());
        assert_eq!(w.terminal.bounds.get(), before);
    });
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Start(..) | Cmd::Close(..)
    )));
    click(cx, "session-edge");
    click(cx, "peek-expand");
    assert_eq!(
        view.read_with(cx, |w, _| w.layout.mode()),
        SidebarMode::Full
    );
    assert_eq!(bounds(cx, LEFT).center().x, px(260.));
}

#[gpui::test]
fn immersive_survives_split_and_peek_closes_as_last_session_exits(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    click(cx, "toggle-left");
    act(&view, cx, Act::Pane(crate::ui::panes::Action::Split(false)));
    assert!(view.read_with(cx, |w, _| w.layout.immersive() && w.panes.multi()));
    click(cx, "session-edge");
    assert!(view.read_with(cx, |w, _| w.layout.peek.is_open()));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(crate::ui::Update::Exited(7, 0), window, cx);
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.layout.immersive() && !w.layout.peek.is_open()));
    assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Start(..))));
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
    let narrow = state.measure(720., false);
    assert!(state.compact && narrow.mode == SidebarMode::Rail);
    assert_eq!(
        (narrow.sidebar, narrow.drawer, narrow.center),
        (56., 0., 664.)
    );
    let normal = state.measure(1100., false);
    assert!(normal.mode == SidebarMode::Full && !normal.overlay);
    assert_eq!(
        (normal.sidebar, normal.drawer, normal.center),
        (260., 340., 500.)
    );

    state.sidebar_mode = Some(SidebarMode::Full);
    state.drawer = Some(true);
    state.drawer_width = 600.;
    state.sidebar_width = 400.;
    for width in [720., 800., 960., 1000., 1020., 1100., 1280., 1360., 1440.] {
        let columns = state.measure(width, false);
        assert_eq!(columns.sidebar, state.expanded_width(width));
        assert!((200.0..=400.).contains(&columns.sidebar));
        assert!((260.0..=600.).contains(&columns.drawer));
        assert!(columns.center >= 360.);
        assert_eq!(columns.overlay, width - columns.sidebar < 620.);
        assert!(columns.sidebar + columns.drawer <= width);
    }
    let wide = state.measure(1440., false);
    assert_eq!((wide.sidebar, wide.drawer, wide.center), (400., 600., 440.));
}

#[gpui::test]
fn constrained_drawer_remains_resizable_without_losing_split_focus(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    act(&view, cx, Act::Chat(crate::ui::chat::Action::Split));
    act(&view, cx, Act::Chat(crate::ui::chat::Action::Focus(false)));
    view.update(cx, |w, _| {
        w.layout.sidebar_mode = Some(SidebarMode::Full);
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
            w.layout.sidebar_mode = Some(SidebarMode::Full);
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
        let toggle = bounds(cx, "toggle-left");
        let search = bounds(cx, "header-search");
        let workspace = bounds(cx, "workspace-switch");
        assert!(toggle.left() >= px(0.) && toggle.right() < search.left());
        assert_eq!(search.size, toggle.size);
        assert_eq!(search.center().y, toggle.center().y);
        assert!(search.right() < workspace.left());
        assert_eq!(toggle.center().y, workspace.center().y);
        assert!(workspace.right() <= pill.left());
        assert_eq!(signal.size.width, px(14.));
        assert!(pill.contains(&signal.center()) && pill.right() <= tools.left());
        assert!(tools.right() <= px(width));
        assert_eq!(second.left() - first.left(), px(9.));
        assert_eq!(second.top() - first.bottom(), px(super::navigation::SPACE));
        assert_eq!(tree.bottom(), second.bottom());
        assert_eq!(first.size.height, super::connections::row_height());
        act(&view, cx, Act::Session(8));
        assert_eq!(bounds(cx, "telemetry-pill"), pill);
        act(&view, cx, Act::ToggleRail);
        workspace_rail(cx);
        assert!(cx.debug_bounds("rail-status-8").is_none());
        assert!(bounds(cx, "telemetry-pill").contains(&bounds(cx, "header-activity").center()));
        act(&view, cx, Act::Session(7));
    }
    click(cx, "telemetry-pill");
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog.active,
        Some(crate::ui::Dialog::Metrics)
    )));
}

#[gpui::test]
fn project_drawer_resizes_in_place_and_uses_overlay_only_when_needed(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    resize(cx, 1440.);
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    let right = bounds(cx, "inspector");
    assert_eq!(right.right(), px(1440.));
    assert_eq!(right.left(), bounds(cx, "tool-content").right());
    drag(cx, RIGHT, -60.);
    let wider = bounds(cx, "inspector");
    assert_eq!(wider.left(), right.left() - px(60.));
    click(cx, "toggle-right");
    assert_eq!(bounds(cx, "tool-content").right(), px(1440.));
    assert!(!view.read_with(cx, |w, _| w.layout.drawer_open));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-d"
    } else {
        "ctrl-d"
    });
    assert_eq!(bounds(cx, "inspector"), wider);
    resize(cx, 760.);
    let overlay = bounds(cx, "inspector");
    assert_eq!(overlay.right(), px(760.));
    assert_eq!(bounds(cx, "tool-content").right(), overlay.right());
    assert_eq!(overlay.left(), bounds(cx, RIGHT).center().x);
    for (key, tab) in [
        ("inspector-diff", InspectorTab::Diff),
        ("inspector-prompts", InspectorTab::Prompts),
        ("inspector-browser", InspectorTab::Browser),
        ("inspector-files", InspectorTab::Files),
    ] {
        click(cx, key);
        view.read_with(cx, |w, _| {
            assert_eq!(w.inspector.tab, tab);
            assert_eq!(w.deck, Some(Deck::ProjectHome));
            assert_eq!(w.library.current, Some(7));
        });
    }
    resize(cx, 1440.);
    assert_eq!(bounds(cx, "inspector"), wider);
    click(cx, "inspector-entry-1");
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd,Cmd::Preview(root, file, false)
        if root == std::path::Path::new("/test") && file == "index.html"))
    );
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(
                Update::Preview("/test".into(), "index.html".into(), false, "<body>".into()),
                window,
                cx,
            );
        })
    });
    cx.run_until_parked();
    assert!(bounds(cx, "close-preview").right() <= wider.left());
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |w, _| {
        assert!(w.inspector.preview.is_none());
        assert_eq!(w.deck, Some(Deck::ProjectHome));
    });
    assert_eq!(bounds(cx, "tool-content").right(), wider.left());
}

#[gpui::test]
fn project_switch_preserves_the_previous_page_until_the_target_is_ready(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    resize(cx, 1440.);
    view.update(cx, |w, cx| {
        w.roots.push("/other".into());
        w.switch(None);
        cx.notify();
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    for fail in [true, false] {
        click(cx, "sidebar-project-1");
        view.read_with(cx, |w, _| {
            assert!(w.launcher.loading_project);
            assert!(!w.environment_visible());
            assert_eq!(w.deck, Some(Deck::ProjectHome));
            assert_eq!(w.root(), Some("/test".into()));
        });
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                let event = if fail {
                    Update::Error("无法读取目录".into())
                } else {
                    Update::Project(
                        Arc::new(crate::projects::Snapshot {
                            root: "/other".into(),
                            ..Default::default()
                        }),
                        true,
                    )
                };
                w.update(event, window, cx);
                assert!(!w.launcher.loading_project && !w.environment_visible());
                assert_eq!(w.deck, Some(Deck::ProjectHome));
                assert_eq!(w.root(), Some(if fail { "/test" } else { "/other" }.into()));
                cx.notify();
            })
        });
        cx.run_until_parked();
    }
}
