//! Pure GPUI test platform, no desktop, model or account access.
use super::{Act, Cmd, Dialog, Link, Message, Session, Snapshot, Update, Workspace, chat, notes};
use crate::telemetry::Metrics;
use gpui::{Entity, px, size};
use gpui::{TestAppContext, VisualTestContext};
use std::{path::PathBuf, sync::Arc};
fn fixture(
    cx: &mut TestAppContext,
) -> (
    Entity<Workspace>,
    &mut VisualTestContext,
    std::sync::mpsc::Receiver<Cmd>,
) {
    let (send, recv) = std::sync::mpsc::sync_channel(512);
    let (events, updates) = async_channel::bounded(32);
    let (view, cx) = cx.add_window_view(|w, cx| Workspace::new(send, updates, w, cx));
    let root = PathBuf::from("/test");
    let project = Snapshot {
        root: root.clone(),
        is_git: true,
        branch: "main".into(),
        files: vec!["src/hello.rs".into(), "index.html".into()],
        ..Default::default()
    };
    let session = Session {
        id: 7,
        root: root.clone(),
        agent: "codex".into(),
        metrics: Metrics {
            context_pct: Some(81.),
            ..Default::default()
        },
        pid: Some(123),
        exit: None,
        link: Link::default(),
    };
    events
        .try_send(Update::Library(vec![root], vec![]))
        .unwrap();
    events
        .try_send(Update::Project(Arc::new(project), true))
        .unwrap();
    events
        .try_send(Update::Detected(
            vec!["codex", "claude"],
            Default::default(),
        ))
        .unwrap();
    events.try_send(Update::Started(session)).unwrap();
    events
        .try_send(Update::Messages(
            7,
            vec![
                Message {
                    role: "user".into(),
                    text: "测试".into(),
                    ..Default::default()
                },
                Message {
                    role: "assistant".into(),
                    text: "已完成".into(),
                    ..Default::default()
                },
            ],
        ))
        .unwrap();
    cx.run_until_parked();
    (view, cx, recv)
}
fn act(view: &Entity<Workspace>, cx: &mut VisualTestContext, a: Act) {
    cx.update(|win, app| view.update(app, |w, cx| w.apply(a, win, cx)));
    cx.run_until_parked();
}
#[gpui::test]
fn chat_and_review_are_bound_to_the_original_session(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(840.)));
    let toggle = if cfg!(target_os = "macos") {
        "cmd-shift-j"
    } else {
        "ctrl-shift-j"
    };
    cx.simulate_keystrokes(toggle);
    assert!(view.read_with(cx, |w, _| w.is_chat()));
    cx.simulate_input("你好");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second");
    cx.simulate_keystrokes(toggle);
    cx.simulate_keystrokes(toggle);
    assert_eq!(
        view.read_with(cx, |w, _| w.feed().unwrap().editor.text.clone()),
        "你好\nsecond"
    );
    cx.simulate_keystrokes("enter");
    assert!(
        recv.try_iter()
            .any(|cmd| matches!(cmd,Cmd::Deliver(7,text,None) if text=="你好\nsecond"))
    );
    act(&view, cx, Act::Chat(chat::Action::Split));
    act(&view, cx, Act::Modal(Dialog::Branch("review")));
    act(&view, cx, Act::Child("review", "claude"));
    assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Branch(_,agent,link,body) if agent=="claude"&&link.parent==Some(7)&&body.contains("独立审查"))));
    assert_eq!(
        view.read_with(cx, |w, _| w.active().unwrap().pid),
        Some(123)
    );
}
#[gpui::test]
fn dashboard_drawers_and_line_notes_route_input(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    for (w, h) in [(1440., 900.), (1160., 730.), (800., 620.)] {
        cx.simulate_resize(size(px(w), px(h)));
        act(&view, cx, Act::Dashboard);
        cx.simulate_keystrokes("1 5 t c s r escape");
        assert!(!view.read_with(cx, |w, _| w.obs.visible));
        for dialog in [
            Dialog::Profiles,
            Dialog::Quick,
            Dialog::Address,
            Dialog::Metrics,
            Dialog::Branch("handoff"),
        ] {
            act(&view, cx, Act::Modal(dialog));
            act(&view, cx, Act::Dismiss);
        }
        for tab in ["browser", "prompts"] {
            act(&view, cx, Act::Panel(tab));
        }
    }
    act(&view, cx, Act::Tab(true));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.pending = Some(("src/hello.rs".into(), true));
            w.update(
                Update::Preview(
                    "/test".into(),
                    "src/hello.rs".into(),
                    true,
                    "@@ -1 +1 @@\n-a\n+b".into(),
                ),
                win,
                cx,
            );
            cx.notify();
        })
    });
    for split in [true, false] {
        act(&view, cx, Act::Note(notes::Action::Split(split)));
    }
    act(&view, cx, Act::Note(notes::Action::New(2)));
    cx.simulate_input("补一个回归测试");
    assert_eq!(
        view.read_with(cx, |w, _| w.note_ui.draft.clone()),
        "补一个回归测试"
    );
    cx.simulate_keystrokes("enter");
    let commands: Vec<_> = recv.try_iter().collect();
    assert!(commands.iter().any(|c| matches!(c, Cmd::Notes(..))));
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn review_return_and_design_selection_never_submit_implicitly(cx: &mut TestAppContext) {
    let (view, cx, recv) = fixture(cx);
    let root = PathBuf::from("/test");
    let child = Session {
        id: 8,
        root: root.clone(),
        agent: "claude".into(),
        metrics: Metrics::default(),
        pid: Some(456),
        exit: None,
        link: Link {
            parent: Some(7),
            kind: "review".into(),
            chat: true,
            ..Default::default()
        },
    };
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.update(Update::Started(child), win, cx);
            w.update(
                Update::Messages(
                    8,
                    vec![Message {
                        role: "assistant".into(),
                        text: "发现一处边界错误".into(),
                        ..Default::default()
                    }],
                ),
                win,
                cx,
            );
            cx.notify();
        })
    });
    act(&view, cx, Act::Chat(chat::Action::Return));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.update(
                Update::Picked(PathBuf::from("/different"), "wrong project".into()),
                win,
                cx,
            );
            w.update(
                Update::Picked(root, "#confirm · display: flex".into()),
                win,
                cx,
            );
            cx.notify();
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |w, _| {
        assert_eq!(w.current, Some(7));
        assert!(w.is_chat());
        let draft = &w.feed().unwrap().editor.text;
        assert!(draft.contains("发现一处边界错误") && draft.contains("#confirm"));
        assert!(!draft.contains("wrong project"));
    });
    assert!(
        !recv
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn handoff_and_shortcuts_with_realistic_dashboard_rows(cx: &mut TestAppContext) {
    use crate::{
        ledger::{Bucket, Limits, Profile},
        telemetry::Quota,
    };
    let (view, cx, recv) = fixture(cx);
    let now = chrono::Local::now();
    let record = Bucket {
        run: 1,
        day: now.format("%Y-%m-%d").to_string(),
        profile: 2,
        agent: "codex".into(),
        root: "/test".into(),
        model: "test-model".into(),
        input: 123,
        output: 1000,
        read: 200,
        cost: Some(0.05),
        start: now.timestamp() - 12,
        stop: now.timestamp(),
        ..Default::default()
    };
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.update(
                Update::Profiles(
                    vec![Profile {
                        id: 2,
                        label: "Work".into(),
                        short: 0,
                        long: 0,
                    }],
                    2,
                ),
                win,
                cx,
            );
            w.update(
                Update::Limits(vec![Limits {
                    profile: 2,
                    agent: "codex".into(),
                    five: Some(Quota {
                        used_pct: 91.,
                        resets_at: now.timestamp() + 2000,
                    }),
                    ..Default::default()
                }]),
                win,
                cx,
            );
            w.update(Update::Buckets(vec![record]), win, cx);
            cx.notify();
        })
    });
    act(&view, cx, Act::Dashboard);
    for key in ["2", "3", "4", "c", "s", "6", "escape"] {
        cx.simulate_keystrokes(key);
    }
    let key = if cfg!(target_os = "macos") {
        "cmd-shift-h"
    } else {
        "ctrl-shift-h"
    };
    cx.simulate_keystrokes(key);
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog,
        Some(Dialog::Branch("handoff"))
    )));
    act(&view, cx, Act::Child("handoff", "codex"));
    assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Branch(_,_,link,text) if link.profile==2&&link.parent==Some(7)&&text.contains("已完成")&&text.contains("待验证"))));
}
