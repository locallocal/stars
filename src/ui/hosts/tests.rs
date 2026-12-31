use super::{Act, Action, Cmd, Edit, Event, Fleet, Kind, PathBuf, Request};
use crate::ui::tests::{act, fixture};
use gpui::{TestAppContext, px, size};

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
    data.sessions.insert(7, Some(1));
    data
}

#[gpui::test]
fn locale_switch_translates_removed_targets_but_preserves_host_names(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let mut data = fleet();
    data.configs[0].name = "已移除目标".into();
    data.sessions.insert(8, None);
    view.update(cx, |w, cx| w.hosts_event(Event::Snapshot(data), cx));
    for (language, removed) in [
        (2, "Target removed"),
        (5, "Ziel entfernt"),
        (0, "已移除目标"),
    ] {
        act(
            &view,
            cx,
            Act::Extensions(crate::ui::extensions::Action::Language(language)),
        );
        view.read_with(cx, |w, _| {
            assert_eq!(w.hosts.name(7).unwrap().as_str(), "已移除目标");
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
            .any(|cmd| matches!(cmd,Cmd::OpenHost(2,agent) if agent=="codex"))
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
            Cmd::Hosts(Request::Add(d)) => {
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
