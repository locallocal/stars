use super::{Act, Action, Cmd, Edit, Event, Fleet, Kind, PathBuf, Request};
use crate::ui::tests::{act, fixture};
use gpui::{Modifiers, MouseButton, TestAppContext, point, px, size};

fn fleet() -> Fleet {
    let mut data = Fleet::default();
    for (i, kind) in ["Ssh", "Starsd", "Docker", "Cloud"].into_iter().enumerate() {
        let target = match kind {
            "Docker" => "dev:image",
            "Cloud" => r#"["/opt/tools/sandbox","{agent}"]"#,
            _ => "work@devbox",
        };
        data.configs.push(
            serde_json::from_value(serde_json::json!({
                "id":i+1,"name":format!("worker-{i}"),"kind":kind,
                "root":"/test","target":target,"directory":"/srv/checkout",
                "session":if kind=="Starsd"{"work-a"}else{""},"network":false
            }))
            .unwrap(),
        );
    }
    for cfg in &mut data.configs {
        cfg.mappings
            .insert("/test".into(), (cfg.directory.clone(), cfg.session.clone()));
    }
    data.sessions.insert(7, Some(1));
    data
}

#[gpui::test]
fn locale_switch_translates_removed_targets_but_preserves_host_names(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let mut data = fleet();
    data.configs[0].name = "已移除环境".into();
    data.sessions.insert(8, None);
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(data), cx));
    for (language, removed) in [
        (2, "Environment removed"),
        (5, "Entfernte Umgebung"),
        (0, "已移除环境"),
    ] {
        crate::extensions::locale::activate(language, Default::default());
        view.read_with(cx, |w, _| {
            assert_eq!(w.hosts.name(7).unwrap().as_str(), "已移除环境");
            assert_eq!(w.hosts.name(8).unwrap().as_str(), removed);
            assert!(w.hosts.name(9).is_none());
        });
    }
}

#[gpui::test]
fn fleet_and_launcher_require_explicit_confirmation(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.update(|_, app| view.update(app, |w, cx| w.hosts_event(Event::Snapshot(fleet()), cx)));
    assert!(view.read_with(cx, |w, _| {
        w.hosts
            .name(7)
            .is_some_and(|name| name.as_str() == "worker-0")
            && w.host_results().len() == 4
    }));
    for (width, height) in [(1440., 900.), (760., 560.)] {
        cx.simulate_resize(size(px(width), px(height)));
        for id in [None, Some(1), Some(2), Some(3), Some(4)] {
            act(&view, cx, Act::Hosts(Action::Select(id)));
        }
        act(&view, cx, Act::Dashboard);
        act(&view, cx, Act::Dashboard);
    }
    act(&view, cx, Act::Hosts(Action::Select(Some(2))));
    act(&view, cx, Act::Hosts(Action::Launch(2, "codex")));
    act(&view, cx, Act::Hosts(Action::Cancel));
    act(&view, cx, Act::Hosts(Action::Watch(2)));
    act(&view, cx, Act::Hosts(Action::Cancel));
    assert!(
        !recv
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::OpenHost(..) | Cmd::Hosts(Request::Watch(..))))
    );
    act(&view, cx, Act::Hosts(Action::Launch(2, "codex")));
    act(&view, cx, Act::Hosts(Action::Confirm));
    assert!(
        recv.try_iter()
            .any(|cmd| matches!(cmd,Cmd::OpenHost(2,agent,root) if agent=="codex" && root==std::path::Path::new("/test")))
    );
}

#[gpui::test]
fn editor_uses_real_text_input_and_saves_without_connecting(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    act(&view, cx, Act::Hosts(Action::Select(None)));
    act(&view, cx, Act::Hosts(Action::New));
    for kind in [Kind::Docker, Kind::Cloud, Kind::Ssh, Kind::Starsd] {
        act(&view, cx, Act::Hosts(Action::Kind(kind)));
    }
    for (field, value) in [
        (Edit::Name, "测试机"),
        (Edit::Target, "dev@devbox"),
        (Edit::Session, "build-a"),
        (Edit::Directory, "/srv/project"),
    ] {
        act(&view, cx, Act::Hosts(Action::Edit(field)));
        cx.simulate_input(value);
        cx.simulate_keystrokes("enter");
    }
    act(&view, cx, Act::Hosts(Action::Save));
    let mut saved = false;
    for cmd in recv.try_iter() {
        match cmd {
            Cmd::Hosts(Request::Add(_, d)) => {
                assert_eq!(d.name, "测试机");
                assert_eq!(d.root, PathBuf::from("/test"));
                assert_eq!(d.session, "build-a");
                assert_eq!(d.directory, "/srv/project");
                saved = true;
            }
            Cmd::OpenHost(..) | Cmd::Hosts(Request::Watch(..)) => {
                panic!("editing a host connected it")
            }
            _ => (),
        }
    }
    assert!(saved);
}

fn click(cx: &mut gpui::VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn fleet_list_and_draft_scroll_below_the_fixed_actions(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(480.)));
    let mut data = fleet();
    for id in 5..25 {
        let mut config = data.configs[0].clone();
        config.id = id;
        data.configs.push(config);
    }
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(data), cx));
    act(&view, cx, Act::Hosts(Action::Select(None)));
    let header = cx.debug_bounds("tool-header").unwrap();
    let add = cx.debug_bounds("host-new").unwrap();
    let list = cx.debug_bounds("host-list-card").unwrap();
    let rows = cx.debug_bounds("host-list").unwrap();
    let detail = cx.debug_bounds("host-detail").unwrap();
    assert!(add.is_contained_within(&header));
    assert!(
        list.top() > header.bottom()
            && (list.left() - header.left() - (header.right() - add.right())).abs() <= px(1.)
    );
    assert!(list.right() < detail.left() && list.bottom() <= detail.bottom());
    assert!(rows.is_contained_within(&list));
    assert!(
        cx.debug_bounds("host-pick-0")
            .unwrap()
            .is_contained_within(&rows)
    );
    let x = rows.right() - super::scrollbars::TRACK / 2.;
    let end = point(x, rows.bottom() - px(1.));
    cx.simulate_mouse_down(
        point(x, rows.top() + px(6.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_some()));
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let last = cx.debug_bounds("host-pick-24").unwrap();
    assert!(last.is_contained_within(&rows));
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
    assert!(last.right() < x);
    assert!(view.read_with(cx, |w, _| w.hosts.selected.is_none()));
    click(cx, "host-new");
    act(&view, cx, Act::Hosts(Action::Edit(Edit::Directory)));
    assert!(view.read_with(cx, |w, _| w.hosts.form_scroll.offset().y < px(0.)));
    assert_eq!(cx.debug_bounds("host-new").unwrap(), add);
    assert_eq!(cx.debug_bounds("host-list-card").unwrap(), list);
    assert!(detail.contains(&cx.debug_bounds("host-text-Directory").unwrap().center()));
    let x = detail.right() - super::scrollbars::TRACK / 2.;
    cx.simulate_click(point(x, detail.top() + px(1.)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |w, _| w.hosts.form_scroll.offset().y),
        px(0.)
    );
    assert_eq!(cx.debug_bounds("host-pick-24").unwrap(), last);
    view.update(cx, |w, cx| {
        w.hosts_event(Event::Snapshot(Fleet::default()), cx)
    });
    cx.run_until_parked();
    let rows = cx.debug_bounds("host-list").unwrap();
    let local = cx.debug_bounds("host-pick-0").unwrap();
    assert!(local.is_contained_within(&rows));
    assert_eq!(rows.size.height, local.size.height);
}

#[gpui::test]
fn inline_editor_binds_a_project_and_resumes_by_id_without_a_directory(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1480.), px(960.)));
    let project = PathBuf::from("/other/test");
    click(cx, "nav-hosts");
    view.update(cx, |w, _| w.roots.push(project.clone()));
    click(cx, "host-new");
    cx.simulate_input(" 开发机 ");
    click(cx, "host-new");
    click(cx, "host-project");
    cx.simulate_keystrokes("down escape");
    assert_eq!(
        view.read_with(cx, |w, _| w.hosts.draft.as_ref().unwrap().root.clone()),
        PathBuf::from("/test")
    );
    click(cx, "host-project");
    click(cx, "host-root-1");
    click(cx, "host-text-Target");
    cx.simulate_input("dev@runner");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("/srv/source");
    click(cx, "host-kind-Starsd");
    click(cx, "host-text-Session");
    let with_directory = cx.debug_bounds("host-save").unwrap().top();
    cx.simulate_input(" 42 ");
    assert!(cx.debug_bounds("host-save").unwrap().top() + px(40.) < with_directory);
    cx.simulate_keystrokes("tab");
    view.read_with(cx, |w, _| {
        assert_eq!(w.hosts.input.focused(), Some(Edit::Name));
        assert!(w.dialog.active.is_none());
    });
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(
        view.read_with(cx, |w, _| w.hosts.input.focused()),
        Some(Edit::Session)
    );
    click(cx, "host-save");
    let mut saved = vec![];
    for command in rx.try_iter() {
        match command {
            Cmd::Hosts(Request::Add(_, draft)) => saved.push(draft),
            Cmd::Input(..) | Cmd::OpenHost(..) | Cmd::Hosts(Request::Watch(..)) => {
                panic!("unexpected terminal or network request")
            }
            _ => (),
        }
    }
    assert_eq!(
        saved,
        [super::Draft {
            name: "开发机".into(),
            target: "dev@runner".into(),
            kind: Kind::Starsd,
            root: project,
            session: "42".into(),
            ..Default::default()
        }]
    );
}

#[gpui::test]
fn validation_selects_the_missing_field_and_keeps_the_draft_until_saved(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(900.)));
    act(&view, cx, Act::Hosts(Action::Select(None)));
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(fleet()), cx));
    act(&view, cx, Act::Hosts(Action::New));
    cx.simulate_input("WORKER-0");
    for (field, value) in [
        (Edit::Name, "开发机"),
        (Edit::Target, "build-box"),
        (Edit::Directory, "/srv/project"),
    ] {
        click(cx, "host-save");
        view.read_with(cx, |w, _| {
            assert_eq!(w.hosts.invalid.map(|(f, _)| f), Some(field));
            assert_eq!(w.hosts.input.focused(), Some(field));
        });
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input(value);
    }
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Hosts(Request::Add(..))))
    );
    click(cx, "host-save");
    assert!(
        rx.try_iter()
            .any(|c| matches!(c, Cmd::Hosts(Request::Add(..))))
    );
    view.update(cx, |w, cx| {
        w.hosts_event(Event::Error("failure".into()), cx);
        assert_eq!(w.hosts.draft.as_ref().unwrap().name, "开发机");
        w.hosts_event(Event::Added(99, 100), cx);
        assert_eq!(w.hosts.draft.as_ref().unwrap().name, "开发机");
        w.hosts_event(Event::Added(w.workspace.catalog.active, 100), cx);
        assert!(w.hosts.draft.is_none());
        assert_eq!(w.hosts.selected, Some(100));
    });
}

#[gpui::test]
fn changing_environment_clears_incompatible_values_and_cancel_discards_only_the_copy(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(950.)));
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(fleet()), cx));
    act(&view, cx, Act::Hosts(Action::Select(Some(2))));
    act(&view, cx, Act::Hosts(Action::Duplicate(2)));
    click(cx, "host-kind-Docker");
    click(cx, "host-network");
    view.read_with(cx, |w, _| {
        let d = w.hosts.draft.as_ref().unwrap();
        assert!(d.network && d.session.is_empty() && d.directory.is_empty() && d.target.is_empty());
    });
    click(cx, "host-kind-Cloud");
    view.read_with(cx, |w, _| {
        let d = w.hosts.draft.as_ref().unwrap();
        assert_eq!(d.kind, Kind::Cloud);
        assert!(!d.network);
    });
    click(cx, "host-cancel");
    view.read_with(cx, |w, _| {
        assert!(w.hosts.draft.is_none());
        assert_eq!(w.hosts.selected, Some(2));
        assert_eq!(w.hosts.get(2).unwrap().session, "work-a");
    });
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Hosts(Request::Add(..)) | Cmd::OpenHost(..)))
    );
}

#[gpui::test]
fn host_layout_keeps_long_paths_on_one_line_and_reflows_cards_across_themes(
    cx: &mut TestAppContext,
) {
    use crate::{
        extensions::{locale, themes},
        ui::{Role, typography},
    };
    let (view, cx, _rx) = fixture(cx);
    act(&view, cx, Act::Hosts(Action::Select(None)));
    act(&view, cx, Act::Hosts(Action::New));
    let long = PathBuf::from("/project/目录".repeat(40));
    view.update(cx, |w, cx| {
        w.roots.push(long.clone());
        w.hosts_action(Action::Bind(long), cx);
    });
    for (index, (name, palette)) in themes::THEMES.into_iter().enumerate() {
        let narrow = index % 2 == 1;
        let (width, height) = if narrow { (720., 480.) } else { (1440., 900.) };
        cx.simulate_resize(size(px(width), px(height)));
        view.update(cx, |w, cx| {
            themes::activate(palette);
            locale::activate(index % locale::LANGUAGES.len(), Default::default());
            typography::activate(if narrow { 19 } else { 13 }, "", &w.settings.fonts);
            cx.notify();
        });
        cx.run_until_parked();
        let [
            page,
            ssh,
            docker,
            cloud,
            target_name,
            project,
            path,
            target,
            directory,
            cancel,
            save,
        ] = [
            "tool-content",
            "host-kind-Ssh",
            "host-kind-Docker",
            "host-kind-Cloud",
            "host-field-Name",
            "host-project",
            "host-project-path",
            "host-field-Target",
            "host-field-Directory",
            "host-cancel",
            "host-save",
        ]
        .map(|id| {
            cx.debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id}"))
        });
        assert_eq!(ssh.top() < docker.top(), narrow, "{name}");
        assert!(docker.right() < cloud.left() && cloud.right() <= page.right());
        assert_eq!(target_name.top() < project.top(), narrow, "{name}");
        assert!(target_name.bottom() <= project.top() || target_name.right() < project.left());
        assert!(
            project.bottom() <= path.top() && path.bottom() < target.top(),
            "{name}"
        );
        assert_eq!(path.size.height, Role::Code.line_height(), "{name}");
        assert!(target.bottom() < directory.top() && directory.bottom() < cancel.top());
        assert!(
            cancel.right() < save.left() && save.right() <= page.right(),
            "{name}"
        );
        assert!(
            themes::contrast(themes::color(super::NAV_ACCENT), themes::color(super::CODE)) >= 4.5,
            "{name}"
        );
    }
}

#[gpui::test]
fn standalone_connection_and_rebinding_a_removed_project(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1380.), px(920.)));
    act(&view, cx, Act::Hosts(Action::Select(None)));
    view.update(cx, |w, _| {
        w.project = None;
        w.roots.clear();
    });
    click(cx, "host-new");
    assert!(view.read_with(cx, |w, _| {
        w.hosts.draft.as_ref().unwrap().root.as_os_str().is_empty()
    }));
    cx.simulate_input("standalone");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("devbox");
    click(cx, "host-save");
    assert!(rx.try_iter().any(|c| matches!(c,Cmd::Hosts(Request::Add(_,d)) if d.name=="standalone" && d.root.as_os_str().is_empty() && d.directory.is_empty())));
    click(cx, "host-cancel");
    view.update(cx, |w, _| w.roots.push("/old".into()));
    click(cx, "host-new");
    cx.simulate_input("test");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("devbox");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("/srv/test");
    view.update(cx, |w, _| w.roots = vec!["/next".into(), "/other".into()]);
    click(cx, "host-save");
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Hosts(Request::Add(..))))
    );
    click(cx, "host-project");
    cx.simulate_keystrokes("down enter");
    click(cx, "host-save");
    assert!(rx.try_iter().any(|c| matches!(c, Cmd::Hosts(Request::Add(_,d)) if d.root == std::path::Path::new("/other") && d.name == "test")));
}

#[gpui::test]
fn temporary_session_uses_workspace_connection_and_confirms_current_mapping(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1480.), px(980.)));
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(fleet()), cx));
    act(&view, cx, Act::Hosts(Action::OpenEnvironment(None)));
    click(cx, "launch-host");
    click(cx, "launcher-host-option-1");
    assert_eq!(view.read_with(cx, |w, _| w.launch_target()), Some(1));
    click(cx, "launch-agent-codex");
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Start(..) | Cmd::OpenHost(..)))
    );
    act(&view, cx, Act::Hosts(Action::Confirm));
    assert!(rx.try_iter().any(|c|matches!(c,Cmd::OpenHost(1,agent,root) if agent=="codex" && root==std::path::Path::new("/test"))));
    act(&view, cx, Act::Hosts(Action::Detect(1)));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Hosts(Request::Detect(_))))
    );
    act(&view, cx, Act::Hosts(Action::Confirm));
    assert!(
        rx.try_iter()
            .any(|c| matches!(c, Cmd::Hosts(Request::Detect(1))))
    );
    view.update(cx, |w, cx| {
        w.hosts_event(Event::Detected(1, Ok(vec!["claude"])), cx)
    });
    view.read_with(cx, |w, _| {
        assert_eq!(w.hosts.detected.get(&1).unwrap(), &["claude"])
    });
}

#[gpui::test]
fn quick_launch_keeps_the_picker_open_and_requires_target_confirmation(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(900.)));
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(fleet()), cx));
    cx.simulate_keystrokes("alt-space");
    click(cx, "quick-host");
    click(cx, "launcher-host-option-1");
    view.read_with(cx, |w, _| {
        assert!(matches!(w.dialog.active, Some(crate::ui::Dialog::Quick)));
        assert_eq!(w.launch_target(), Some(1));
    });
    click(cx, "quick-label-codex");
    assert!(view.read_with(cx, |w, _| w.hosts.pending.is_some()));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Start(..) | Cmd::OpenHost(..)))
    );
    act(&view, cx, Act::Hosts(Action::Confirm));
    assert!(rx.try_iter().any(|c|matches!(c,Cmd::OpenHost(1,agent,root) if agent=="codex" && root==std::path::Path::new("/test"))));
    act(&view, cx, Act::Hosts(Action::Select(None)));
    assert_eq!(view.read_with(cx, |w, _| w.launch_target()), Some(1));
    act(&view, cx, Act::Hosts(Action::OpenEnvironment(None)));
    assert_eq!(view.read_with(cx, |w, _| w.launch_target()), None);
}

#[gpui::test]
fn quick_launch_without_a_project_only_offers_to_open_a_project(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    view.update(cx, |w, cx| {
        w.project = None;
        w.roots.clear();
        w.hosts_event(Event::Snapshot(fleet()), cx);
    });
    cx.simulate_keystrokes("alt-space");
    assert!(cx.debug_bounds("quick-host").is_none());
    view.read_with(cx, |w, _| {
        assert!(matches!(w.quick_action(w.dialog.index), Some(Act::Open)));
    });
}

#[gpui::test]
fn mapping_a_second_project_keeps_connection_and_does_not_auto_connect(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let second = PathBuf::from("/second");
    view.update(cx, |w, cx| {
        w.roots.push(second.clone());
        w.hosts_event(Event::Snapshot(fleet()), cx);
    });
    act(&view, cx, Act::Hosts(Action::Select(Some(1))));
    act(&view, cx, Act::Hosts(Action::Map(1)));
    act(&view, cx, Act::Hosts(Action::Bind(second.clone())));
    act(&view, cx, Act::Hosts(Action::Edit(Edit::Directory)));
    cx.simulate_input("/srv/second");
    act(&view, cx, Act::Hosts(Action::Save));
    let mut mapped = false;
    for command in rx.try_iter() {
        match command {
            Cmd::Hosts(Request::Bind(1, d)) => {
                assert_eq!(d.root, second);
                assert_eq!(d.directory, "/srv/second");
                mapped = true;
            }
            Cmd::OpenHost(..)
            | Cmd::Start(..)
            | Cmd::Hosts(Request::Add(..) | Request::Detect(_)) => {
                panic!("unexpected launch or connection creation")
            }
            _ => (),
        }
    }
    assert!(mapped);
}
