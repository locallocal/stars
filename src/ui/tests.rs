//! Pure GPUI test platform, no desktop, model or account access.
use super::{Act, Cmd, Dialog, Link, Message, Session, Snapshot, Update, Workspace, chat, notes};
use crate::telemetry::Metrics;
use gpui::{Entity, px, size};
use gpui::{TestAppContext, VisualTestContext};
use std::{path::PathBuf, sync::Arc};
pub(super) fn fixture(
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
pub(super) fn act(view: &Entity<Workspace>, cx: &mut VisualTestContext, a: Act) {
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

#[gpui::test]
fn rc_decks_fields_and_shortcuts_do_not_type_into_hidden_terminals(cx: &mut TestAppContext) {
    use super::{Deck, race};
    let (view, cx, rx) = fixture(cx);
    for (width, height) in [(1440., 860.), (760., 490.)] {
        cx.simulate_resize(size(px(width), px(height)));
        for d in [
            Deck::Runs,
            Deck::Race,
            Deck::Bots,
            Deck::Issues,
            Deck::Hosts,
            Deck::Remote,
            Deck::Extensions,
        ] {
            act(&view, cx, Act::Deck(Some(d)));
            cx.simulate_input("只在界面按键");
            assert!(
                !rx.try_iter()
                    .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
            );
        }
    }
    act(&view, cx, Act::Deck(Some(Deck::Race)));
    act(&view, cx, Act::Race(race::Action::Prompt));
    cx.simulate_input("检查多行");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("审批");
    assert_eq!(
        view.read_with(cx, |w, _| w.form.text.clone()),
        "检查多行\n审批"
    );
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.dialog.is_none()));
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-m"
    } else {
        "ctrl-m"
    });
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Runs));
}

#[gpui::test]
fn split_rebind_detach_type_and_return_preserve_session(cx: &mut TestAppContext) {
    use super::panes::Action;
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1380.), px(850.)));
    cx.update(|_, app| {
        view.update(app, |w, cx| {
            let mut b = w.sessions[0].clone();
            b.id = 8;
            b.pid = Some(911);
            w.sessions.push(b);
            cx.notify();
        })
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-shift-d"
    } else {
        "ctrl-shift-d"
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.panes.multi() && w.current == Some(8)));
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd,Cmd::Visible(ids) if ids==vec![7,8]))
    );
    act(&view, cx, Act::Pane(Action::Split(true)));
    assert!(view.read_with(cx, |w, _| w.current.is_none()));
    act(&view, cx, Act::Pane(Action::Close));
    act(&view, cx, Act::Session(8));
    act(&view, cx, Act::Pane(Action::Zoom));
    act(&view, cx, Act::Pane(Action::Detach));
    let handle = view.read_with(cx, |w, _| w.panes.windows[&8]);
    assert_eq!(view.read_with(cx, |w, _| w.current), Some(7));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(
                Update::Frame(
                    8,
                    Arc::new(crate::vt::Frame {
                        cursor: Some((5, 1)),
                        ..Default::default()
                    }),
                ),
                window,
                cx,
            );
        })
    });
    cx.update(|_, app| {
        handle
            .update(app, |w, win, cx| {
                assert_eq!(w.frame.cursor, Some((5, 1)));
                assert_eq!(w.active().unwrap().pid, Some(911));
                w.input(crate::vt::Input::Text("side".into()));
                w.apply(Act::Pane(Action::Dock), win, cx);
            })
            .unwrap()
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.panes.windows.is_empty() && w.panes.multi()));
    cx.simulate_input("main");
    let mut ids = vec![];
    for cmd in rx.try_iter() {
        match cmd {
            Cmd::Input(id, _) => ids.push(id),
            Cmd::Shutdown | Cmd::Close(..) | Cmd::Start(..) => {
                panic!("a pane change must not affect the process")
            }
            _ => (),
        }
    }
    assert_eq!(ids, vec![8, 7, 7, 7, 7]);
}

#[gpui::test]
fn imported_issue_stays_in_the_named_session_draft(cx: &mut TestAppContext) {
    use super::{Deck, issues::Action};
    use crate::integrations::{Event, Item, Request, Source};
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1220.), px(720.)));
    act(&view, cx, Act::Deck(Some(Deck::Issues)));
    act(&view, cx, Act::Issues(Action::Load(Source::Jira)));
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Issues(Request::Load(_, Source::Jira))))
    );
    cx.update(|win, app| {
        view.update(app, |ws, cx| {
            ws.update(
                Update::Issues(Event(
                    "/test".into(),
                    Source::Jira,
                    Ok(vec![Item {
                        id: "ST-109".into(),
                        title: "输入法切换".into(),
                        body: "输入中文后再按回车".into(),
                        url: "https://example.invalid/ST-109".into(),
                    }]),
                )),
                win,
                cx,
            )
        })
    });
    cx.simulate_resize(size(px(760.), px(490.)));
    act(&view, cx, Act::Issues(Action::Draft));
    view.read_with(cx, |w, _| {
        let text = &w.feeds[&7].editor.text;
        assert!(text.contains("ST-109") && text.contains("输入中文后再按回车"));
        assert!(w.deck.is_none() && w.is_chat());
    });
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Launch(_)))
    );
}

#[gpui::test]
fn split_retains_file_and_chat_when_focus_moves(cx: &mut TestAppContext) {
    use super::panes::Action;
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(860.)));
    act(&view, cx, Act::File("src/hello.rs".into(), true));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            let mut second = w.sessions[0].clone();
            second.id = 8;
            second.pid = Some(124);
            second.link.chat = true;
            w.sessions.push(second);
            w.update(
                Update::Messages(
                    8,
                    vec![Message {
                        role: "assistant".into(),
                        text: "结论".into(),
                        ..Default::default()
                    }],
                ),
                win,
                cx,
            );
            w.update(
                Update::Preview(
                    "/test".into(),
                    "src/hello.rs".into(),
                    true,
                    "@@ -1 +1 @@\n-before\n+after".into(),
                ),
                win,
                cx,
            );
        })
    });
    act(&view, cx, Act::Pane(Action::Split(false)));
    assert!(view.read_with(cx, |w, _| w.is_chat()
        && w.preview.is_none()
        && w.pinned.contains_key(&7)));
    act(&view, cx, Act::Session(7));
    assert!(view.read_with(cx, |w, _| {
        w.preview
            .as_ref()
            .is_some_and(|v| v.diff && v.lines[2] == "+after")
    }));
    act(&view, cx, Act::Session(8));
    assert!(view.read_with(cx, |w, _| w.is_chat() && w.preview.is_none()));
}

#[gpui::test]
fn ga_jump_filters_hosts_sessions_bots_and_fuzzy_issues(cx: &mut TestAppContext) {
    use super::Deck;
    use crate::integrations::{Item, Source};
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(880.), px(540.)));
    cx.update(|_, app| {
        view.update(app, |w, cx| {
            for src in [Source::Linear, Source::Github] {
                w.issue_cache.insert(
                    ("/test".into(), src),
                    vec![Item {
                        id: "ENG-101".into(),
                        title: "Restore checkout".into(),
                        body: String::new(),
                        url: String::new(),
                    }],
                );
            }
            w.bots_event(
                crate::bots::Event::Snapshot(Box::new(crate::bots::Data {
                    bots: vec![crate::bots::Bot {
                        id: 3,
                        name: "Reviewer".into(),
                        root: "/test".into(),
                        agent: "codex".into(),
                        profile: 0,
                        enabled: true,
                        home: "/test".into(),
                    }],
                    ..Default::default()
                })),
                cx,
            );
        })
    });
    act(&view, cx, Act::Modal(Dialog::Jump));
    cx.simulate_keystrokes("tab tab tab");
    assert!(view.read_with(cx, |w, _| w.jump_filter == 3
        && matches!(w.results().as_slice(), [(_, Act::Session(7))])));
    cx.simulate_keystrokes("escape");
    act(&view, cx, Act::Modal(Dialog::Jump));
    cx.simulate_input("@rvwr");
    assert!(view.read_with(cx, |w, _| matches!(
        w.results().as_slice(),
        [(_, Act::Bots(super::bots::Action::Run(3)))]
    )));
    cx.simulate_keystrokes("escape");
    act(&view, cx, Act::Modal(Dialog::Jump));
    cx.simulate_input("rschkt");
    assert_eq!(view.read_with(cx, |w, _| w.results().len()), 2);
    cx.simulate_keystrokes("down enter");
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Issues));
    act(&view, cx, Act::Deck(Some(Deck::Remote)));
    assert!(!rx.try_iter().any(|r| matches!(
        r,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Remote(..) | Cmd::OpenHost(..)
    )));
    act(&view, cx, Act::Remote(crate::remote::Request::Pair));
    assert!(
        rx.try_iter()
            .any(|r| matches!(r, Cmd::Remote(crate::remote::Request::Pair)))
    );
}
