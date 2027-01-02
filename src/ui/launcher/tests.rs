use super::{Act, Cmd, ProgramStatus, hosts::Action};
use crate::{
    hosts::{Event, Fleet, Request},
    ui::tests::{act, fixture},
};
use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};

fn fleet() -> Event {
    let mut fleet = Fleet::default();
    for (id, kind) in [(1, "Ssh"), (2, "Ssh"), (3, "Cloud")] {
        fleet.configs.push(
            serde_json::from_value(serde_json::json!({
                "id":id, "name":format!("dev-{id}"), "kind":kind,
                "target":"dev@host", "network":false
            }))
            .unwrap(),
        );
    }
    fleet.configs[0]
        .mappings
        .insert("/test".into(), ("/srv/test".into(), String::new()));
    Event::Snapshot(fleet)
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn environment_inventory_is_scoped_to_the_selected_target(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1450.), px(920.)));
    view.update(cx, |w, cx| w.hosts_event(fleet(), cx));
    act(&view, cx, Act::Hosts(Action::OpenEnvironment(Some(1))));
    assert!(cx.debug_bounds("profile-launch").is_none());
    assert!(cx.debug_bounds("launch-agent-codex").is_some());
    view.read_with(cx, |w, _| {
        assert_eq!(w.launch_inventory(w.launch_target()).status("codex"), None);
    });
    click(cx, "launch-detect");
    assert!(view.read_with(cx, |w, _| w.hosts.overlay_open()));
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Hosts(Request::Detect(_))))
    );
    act(&view, cx, Act::Hosts(Action::Confirm));
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Hosts(Request::Detect(1))))
    );
    view.update(cx, |w, cx| {
        w.hosts_event(Event::Detected(1, Ok(vec!["claude"])), cx)
    });
    act(&view, cx, Act::Hosts(Action::OpenEnvironment(Some(1))));
    view.read_with(cx, |w, _| {
        let remote = w.launch_inventory(w.launch_target());
        assert_eq!(remote.status("codex"), Some(ProgramStatus::Missing));
        assert_eq!(remote.status("claude"), Some(ProgramStatus::Ready));
        assert_eq!(w.launch_inventory(Some(2)).status("claude"), None);
        assert_eq!(
            w.launch_inventory(None).status("codex"),
            Some(ProgramStatus::Ready)
        );
    });
    click(cx, "launch-shell");
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(..) | Cmd::OpenHost(..)))
    );
    act(&view, cx, Act::Hosts(Action::Confirm));
    assert!(rx.try_iter().any(|cmd| matches!(cmd, Cmd::OpenHost(1, agent, root) if agent=="shell" && root==std::path::Path::new("/test"))));
}

#[gpui::test]
fn unmapped_environment_opens_directory_setup_before_any_terminal(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    view.update(cx, |w, cx| w.hosts_event(fleet(), cx));
    act(&view, cx, Act::Hosts(Action::OpenEnvironment(Some(2))));
    assert!(cx.debug_bounds("launch-unmapped").is_some());
    click(cx, "launch-shell");
    assert!(cx.debug_bounds("host-field-Directory").is_some());
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(..) | Cmd::OpenHost(..)))
    );
}

#[gpui::test]
fn environment_without_project_keeps_inventory_and_configuration_accessible(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(830.)));
    view.update(cx, |w, cx| {
        w.project = None;
        w.roots.clear();
        w.hosts_event(fleet(), cx);
    });
    // Check the absent scan control before GPUI caches any matching bounds.
    for target in [Some(3), Some(1), None] {
        act(&view, cx, Act::Hosts(Action::OpenEnvironment(target)));
        assert_eq!(view.read_with(cx, |w, _| w.launch_target()), target);
        assert!(cx.debug_bounds("launch-open-project").is_some());
        assert!(cx.debug_bounds("launch-shell").is_none());
        assert!(cx.debug_bounds("launch-agent-codex").is_some());
        assert!(cx.debug_bounds("launch-config").is_some());
        assert_eq!(
            cx.debug_bounds("launch-detect").is_some(),
            target != Some(3)
        );
    }
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Start(..) | Cmd::OpenHost(..) | Cmd::Hosts(Request::Detect(_))
    )));
}

#[gpui::test]
fn remote_controls_fit_long_environment_names_in_each_language(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let Event::Snapshot(mut data) = fleet() else {
        unreachable!()
    };
    data.configs[0].name = "Remote machine for the shared workspace".into();
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(data), cx));
    for (index, language) in crate::extensions::locale::LANGUAGES.iter().enumerate() {
        cx.simulate_resize(size(px(1100.), px(760.)));
        view.update(cx, |w, cx| {
            w.extensions.settings.choose_language(Some(index));
            w.extensions.settings.apply();
            w.change_prefs(cx, |p| p.ui_size = crate::ui::typography::MAX_SIZE);
        });
        act(&view, cx, Act::Hosts(Action::OpenEnvironment(Some(1))));
        let panel = cx.debug_bounds("launch-shell").unwrap();
        let host = cx.debug_bounds("launch-host-name").unwrap();
        let summary = cx.debug_bounds("launch-summary").unwrap();
        let value = view.read_with(cx, |w, _| w.launch_inventory(w.launch_target()).summary());
        let measured = cx.update(|window, _| super::Role::Caption.text_width(&value, window));
        let config = cx.debug_bounds("launch-config").unwrap();
        let scan = cx.debug_bounds("launch-detect").unwrap();
        assert!(
            host.size.width >= px(48.)
                && summary.size.width + px(1.) >= measured
                && host.left() >= panel.left()
                && summary.left() > host.right()
                && config.left() > summary.right()
                && scan.left() > config.right()
                && scan.right() <= panel.right(),
            "{} {host:?} {value} {measured:?} {summary:?} {config:?} {scan:?} {panel:?}",
            language.code
        );
    }
}
