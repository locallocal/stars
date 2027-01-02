//! Pure GPUI test platform, no desktop, model or account access.
use super::{
    Act, Cmd, Dialog, InspectorTab, Link, Message, Session, Snapshot, Update, Workspace, chat,
    notes, settings,
};
use crate::session::Metrics;
use gpui::{AppContext, Entity, px, size};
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
    let (desktop, cx) = cx.add_window_view(|w, cx| {
        let workspace = cx.new(|cx| Workspace::new(send, updates, w, cx));
        super::background::Desktop::new(workspace, w, cx)
    });
    let view = desktop.read_with(cx, |d, _| d.workspace.clone());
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
fn background_project_update_preserves_navigation_and_pending_actions(cx: &mut TestAppContext) {
    let (view, cx, _commands) = fixture(cx);
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.busy = true;
            w.launcher.loading_project = true;
            w.inspector.pending = Some(("src/hello.rs".into(), false));
            w.inspector.expanded.insert("src".into());
            let mut project = w.project.as_deref().unwrap().clone();
            project.branch = "feature".into();
            project.files.push("src/new.rs".into());
            w.update(Update::Project(Arc::new(project), false), window, cx);
            let stale = Snapshot {
                root: "/other".into(),
                ..Default::default()
            };
            w.update(Update::Project(Arc::new(stale), false), window, cx);
            assert_eq!(w.project.as_ref().unwrap().branch, "feature");
            assert_eq!(w.inspector.tree.len(), 4);
            assert!(w.busy && w.launcher.loading_project);
            assert_eq!(w.library.current, Some(7));
            assert_eq!(w.inspector.pending, Some(("src/hello.rs".into(), false)));
        })
    });
}

#[gpui::test]
fn detection_refresh_replaces_auto_paths_and_keeps_manual_failures_explicit(
    cx: &mut TestAppContext,
) {
    use super::{AGENTS, launcher::ProgramStatus};
    use crate::agents::Discovery;
    let (view, cx, commands) = fixture(cx);
    let path = format!("/{}bin/kimi-code", "long directory/".repeat(12));
    let detected = Update::Detected(
        vec!["kimi"],
        [("agy".into(), PathBuf::from("/stale/agy"))].into(),
        Discovery {
            resolved: [("kimi", PathBuf::from(&path))].into(),
            desktop_only: vec!["agy", "qoder"],
            invalid_env: vec!["grok"],
            ..Default::default()
        },
    );
    cx.update(|window, app| view.update(app, |w, cx| w.update(detected, window, cx)));
    act(&view, cx, Act::Modal(Dialog::Programs));
    view.read_with(cx, |w, _| {
        assert_eq!(w.launcher.status("kimi"), ProgramStatus::Ready);
        assert_eq!(w.launcher.program_hint("kimi").as_ref(), path);
        assert!(!w.launcher.launchers.contains_key("kimi"));
        assert_eq!(w.launcher.status("agy"), ProgramStatus::InvalidPath);
        assert_eq!(w.launcher.status("qoder"), ProgramStatus::DesktopOnly);
        assert_eq!(w.launcher.status("grok"), ProgramStatus::InvalidPath);
        assert!(w.launcher.program_hint("grok").contains("STARS_BIN_"));
        assert_eq!(w.launcher.status("codex"), ProgramStatus::Missing);
        for id in ["agy", "qoder", "codex"] {
            let index = AGENTS.iter().position(|p| p.id == id).unwrap();
            assert!(matches!(
                w.quick_action(index),
                Some(Act::Modal(Dialog::Programs))
            ));
        }
    });
    let location = cx.debug_bounds("program-location-kimi").unwrap();
    let file = cx.debug_bounds("program-file-kimi").unwrap();
    assert!(file.size.width > px(40.) && file.right() <= location.right());
    act(&view, cx, Act::Reset("agy"));
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Configure("agy", None)))
    );
    let refreshed = Update::Detected(
        vec!["agy"],
        Default::default(),
        Discovery {
            resolved: [("agy", PathBuf::from("/bin/agy"))].into(),
            desktop_only: vec!["kimi"],
            invalid_env: vec![],
            ..Default::default()
        },
    );
    cx.update(|window, app| view.update(app, |w, cx| w.update(refreshed, window, cx)));
    view.read_with(cx, |w, _| {
        assert_eq!(w.launcher.status("agy"), ProgramStatus::Ready);
        assert_eq!(w.launcher.program_hint("agy").as_ref(), "/bin/agy");
        assert!(w.launcher.launchers.is_empty());
        assert_eq!(w.launcher.status("kimi"), ProgramStatus::DesktopOnly);
        assert!(!w.launcher.discovery.resolved.contains_key("kimi"));
    });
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
        view.read_with(cx, |w, _| w.library.active().unwrap().pid),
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
            Dialog::Quick,
            Dialog::Address,
            Dialog::Metrics,
            Dialog::Branch("handoff"),
        ] {
            act(&view, cx, Act::Modal(dialog));
            act(&view, cx, Act::Dismiss);
        }
        for tab in [InspectorTab::Browser, InspectorTab::Prompts] {
            act(&view, cx, Act::Tab(tab));
        }
    }
    act(&view, cx, Act::Tab(InspectorTab::Diff));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.inspector.pending = Some(("src/hello.rs".into(), true));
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
    let input = cx.debug_bounds("note-text").unwrap();
    assert!(view.read_with(cx, |w, _| {
        input.contains(&w.inspector.note_ui.draft.viewport.caret.get().center())
    }));
    cx.simulate_input("一个回归测试");
    cx.simulate_keystrokes("home");
    cx.simulate_input("补");
    assert_eq!(
        view.read_with(cx, |w, _| w.inspector.note_ui.draft.text.clone()),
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
        assert_eq!(w.library.current, Some(7));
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
        session::Quota,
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
            assert_eq!(w.profile_label(2), "Work");
            assert_eq!(w.profile_label(9), tr!("已删除的账号 #{0}", 9));
            assert_ne!(w.profile_label(9), w.profile_label(0));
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
        w.dialog.active,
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
        for action in [
            Act::Deck(Some(Deck::Runs)),
            Act::Deck(Some(Deck::Race)),
            Act::Deck(Some(Deck::Bots)),
            Act::Deck(Some(Deck::Issues)),
            Act::Deck(Some(Deck::Hosts)),
            Act::Settings(settings::Action::Open(settings::Page::Remote)),
        ] {
            act(&view, cx, action);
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
        view.read_with(cx, |w, _| w.dialog.form.text.clone()),
        "检查多行\n审批"
    );
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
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
            let mut b = w.library.items[0].clone();
            b.id = 8;
            b.pid = Some(911);
            w.library.items.push(b);
            cx.notify();
        })
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-shift-d"
    } else {
        "ctrl-shift-d"
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.panes.multi() && w.library.current == Some(8)));
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd,Cmd::Visible(ids) if ids==vec![7,8]))
    );
    act(&view, cx, Act::Pane(Action::Split(true)));
    assert!(view.read_with(cx, |w, _| w.library.current.is_none()));
    act(&view, cx, Act::Pane(Action::Close));
    act(&view, cx, Act::Session(8));
    act(&view, cx, Act::Pane(Action::Zoom));
    act(&view, cx, Act::Pane(Action::Detach));
    let handle = view.read_with(cx, |w, _| w.panes.windows[&8]);
    assert_eq!(view.read_with(cx, |w, _| w.library.current), Some(7));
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
                assert_eq!(w.library.frame().cursor, Some((5, 1)));
                assert_eq!(w.library.active().unwrap().pid, Some(911));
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
        let text = &w.library.feeds[&7].editor.text;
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
            let mut second = w.library.items[0].clone();
            second.id = 8;
            second.pid = Some(124);
            second.link.chat = true;
            w.library.items.push(second);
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
        && w.inspector.preview.is_none()
        && w.inspector.pinned.contains_key(&7)));
    act(&view, cx, Act::Session(7));
    assert!(view.read_with(cx, |w, _| {
        w.inspector
            .preview
            .as_ref()
            .is_some_and(|v| v.diff && v.lines[2] == "+after")
    }));
    act(&view, cx, Act::Session(8));
    assert!(view.read_with(cx, |w, _| w.is_chat() && w.inspector.preview.is_none()));
}

#[gpui::test]
fn localized_search_routes_to_the_same_pages_and_inspectors(cx: &mut TestAppContext) {
    use super::{Deck, UiText};
    use crate::extensions::locale;
    let (view, cx, _rx) = fixture(cx);
    act(&view, cx, Act::Modal(Dialog::Jump));
    for (language, entry) in locale::LANGUAGES.iter().enumerate() {
        locale::activate(language, Default::default());
        cx.update(|_, app| {
            view.update(app, |w, _| {
                w.dialog.form.text.clear();
                let mut checked = 0;
                for (name, action) in w.results() {
                    let key = match action {
                        Act::Dashboard => "用量与监控",
                        Act::Deck(Some(Deck::Runs)) => "任务编排",
                        Act::Deck(Some(Deck::Race)) => "方案对比",
                        Act::Deck(Some(Deck::Bots)) => "助手",
                        Act::Deck(Some(Deck::Tasks)) => "任务面板",
                        Act::Deck(Some(Deck::ProjectBot)) => "项目 Bot",
                        Act::Deck(Some(Deck::Issues)) => "外部任务 · GitHub / Linear / Jira",
                        Act::Deck(Some(Deck::Hosts)) => "运行环境",
                        Act::Settings(settings::Action::Open(settings::Page::Remote)) => {
                            "移动端连接"
                        }
                        Act::Settings(settings::Action::Open(settings::Page::Accounts)) => {
                            "账号与配额"
                        }
                        Act::Tab(InspectorTab::Browser) => "浏览器",
                        Act::Tab(InspectorTab::Diff) => "变更",
                        Act::Tab(InspectorTab::Prompts) => "提示词历史",
                        Act::Tab(InspectorTab::Files) => "文件",
                        Act::Modal(Dialog::Create) => "新建工作树",
                        _ => continue,
                    };
                    assert_eq!(name, key.ui_text().as_str(), "{}", entry.code);
                    if language != 0 {
                        assert_ne!(name, key, "{}", entry.code);
                    }
                    checked += 1;
                }
                assert_eq!(checked, 15);
                w.dialog.form.text = "accounts".into();
                assert!(w.results().iter().any(|(_, a)| matches!(
                    a,
                    Act::Settings(settings::Action::Open(settings::Page::Accounts))
                )));
                for (query, tab) in [
                    ("diff", InspectorTab::Diff),
                    ("browser", InspectorTab::Browser),
                ] {
                    w.dialog.form.text = query.to_owned();
                    assert!(
                        w.results()
                            .iter()
                            .any(|(_, a)| matches!(a, Act::Tab(t) if *t == tab))
                    );
                }
            })
        });
    }
    locale::activate(0, Default::default());
}

#[gpui::test]
fn ga_jump_filters_hosts_sessions_bots_and_fuzzy_issues(cx: &mut TestAppContext) {
    use super::{Deck, UiText};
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
                        workspace: 1,
                        host: None,
                        root: Default::default(),
                        agent: "codex".into(),
                        profile: 0,
                        enabled: true,
                        template: String::new(),
                        goal: String::new(),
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
    assert!(view.read_with(cx, |w, _| w.dialog.jump_filter == 3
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
    act(&view, cx, Act::Modal(Dialog::Jump));
    cx.simulate_input("移动端连接".ui_text().as_str());
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.deck == Some(Deck::Settings)
        && w.dialog.active.is_none()
        && w.library.current == Some(7)));
    assert!(cx.debug_bounds("remote-power").is_some());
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

#[gpui::test]
fn quick_jump_opens_extension_settings_and_lists_only_enabled_tools(cx: &mut TestAppContext) {
    use super::{
        Deck, UiText,
        extensions::{Action, Page},
    };
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1120.), px(720.)));
    for (title, page) in [("管理扩展", Page::Installed), ("插件市场", Page::Market)] {
        act(&view, cx, Act::Modal(Dialog::Jump));
        cx.simulate_input(title.ui_text().as_str());
        assert!(view.read_with(cx, |w, _| matches!(
            w.results().first(),
            Some((_, Act::Extensions(Action::Open(target)))) if *target == page
        )));
        cx.simulate_keystrokes("enter");
        assert!(view.read_with(cx, |w, _| w.deck == Some(Deck::Settings)
            && w.dialog.active.is_none()
            && w.library.current == Some(7)));
        act(&view, cx, Act::Deck(None));
    }
    view.update(cx, |w, _| {
        let settings = &mut w.extensions.settings;
        for package in crate::extensions::catalog() {
            if matches!(
                package.id.as_str(),
                "stars.change-dock" | "stars.history" | "stars.ripgrep"
            ) {
                let digest = package.digest();
                settings.install(package, &digest).unwrap();
            }
        }
        settings.disable("stars.ripgrep");
    });
    act(&view, cx, Act::Modal(Dialog::Jump));
    view.read_with(cx, |w, _| {
        let results = w.results();
        assert!(matches!(results.first(), Some((_, Act::Open))));
        let tools = results
            .iter()
            .filter_map(|(_, a)| match a {
                Act::Extensions(Action::Run(id)) => Some(id.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(tools, ["stars.history"]);
    });
    cx.simulate_keystrokes("tab tab tab tab tab tab");
    cx.simulate_input("Git Timeline");
    assert!(view.read_with(cx, |w, _| matches!(
        w.results().as_slice(),
        [(title, Act::Extensions(Action::Run(id)))] if id == "stars.history" && title.contains(id)
    )));
    act(&view, cx, Act::Dismiss);
    act(
        &view,
        cx,
        Act::Extensions(Action::Disable("stars.history".into())),
    );
    act(&view, cx, Act::Modal(Dialog::Jump));
    cx.simulate_input("stars.history");
    assert!(view.read_with(cx, |w, _| w.results().is_empty()));
    assert!(!rx.try_iter().any(|c| matches!(
        c,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Start(..) | Cmd::Close(..)
    )));
}

#[gpui::test]
fn closing_the_selected_split_keeps_the_other_session_and_its_frame(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            let mut second = w.library.items[0].clone();
            second.id = 8;
            second.pid = Some(911);
            w.library.items.push(second);
            for id in [7, 8] {
                w.update(
                    Update::Frame(
                        id,
                        Arc::new(crate::vt::Frame {
                            cursor: Some((id as usize, 1)),
                            ..Default::default()
                        }),
                    ),
                    window,
                    cx,
                );
            }
            assert_eq!(w.library.next_running(), Some(8));
            w.apply(Act::Pane(super::panes::Action::Split(false)), window, cx);
            assert!(w.panes.multi());
            assert_eq!(w.library.frame().cursor, Some((8, 1)));
            assert_eq!(w.library.next_running(), Some(7));
            w.update(Update::Exited(7, 42), window, cx);
            let mut session = w.library.items[0].clone();
            session.exit = None;
            w.library.feeds.entry(8).or_default();
            w.update(
                Update::Library(vec![session.root.clone()], vec![session]),
                window,
                cx,
            );
            assert!(!w.panes.multi() && w.panes.contains(7));
            assert_eq!(w.library.current, Some(7));
            assert_eq!(w.library.frame().cursor, Some((7, 1)));
            assert_eq!(w.library.active().unwrap().exit, Some(42));
            assert!(w.library.next_running().is_none());
            assert!(!w.library.frames.contains_key(&8) && !w.library.feeds.contains_key(&8));
        })
    });
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(..) | Cmd::Close(..)))
    );
}

#[gpui::test]
fn browser_selection_survives_project_changes_and_full_drafts(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            let source = PathBuf::from("/test");
            let mut second = w.library.items[0].clone();
            second.id = 8;
            second.root = "/other".into();
            w.library.items.push(second);
            w.switch(Some(8));
            w.update(Update::Picked(source, ".selector".into()), window, cx);
            w.apply(Act::Chat(chat::Action::UseSelection), window, cx);
            assert_eq!(w.inspector.picked.as_deref(), Some(".selector"));
            assert!(
                w.library
                    .feeds
                    .get(&8)
                    .is_none_or(|f| f.editor.text.is_empty())
            );
            w.switch(Some(7));
            w.library
                .feeds
                .get_mut(&7)
                .unwrap()
                .editor
                .insert(&"x".repeat(128 * 1024));
            w.apply(Act::Chat(chat::Action::UseSelection), window, cx);
            assert_eq!(w.inspector.picked.as_deref(), Some(".selector"));
            w.library.feeds.get_mut(&7).unwrap().editor = Default::default();
            w.apply(Act::Chat(chat::Action::UseSelection), window, cx);
            assert!(w.inspector.picked.is_none());
            assert_eq!(w.library.feeds[&7].editor.text, ".selector");
        })
    });
}

#[gpui::test]
fn queue_backpressure_only_releases_the_rejected_operation(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.update(|_, app| {
        view.update(app, |w, _| {
            let (tx, _full) = std::sync::mpsc::sync_channel(0);
            w.tx = tx;
            w.inspector.pending = Some(("main.rs".into(), true));
            w.library.feeds.get_mut(&7).unwrap().sending = true;
            w.checking = true;
            w.send(Cmd::Position([0.; 4]));
            w.send(Cmd::Preview("/test".into(), "main.rs".into(), false));
            assert!(w.inspector.pending.is_some() && w.library.feeds[&7].sending && w.checking);
            w.send(Cmd::Preview("/test".into(), "main.rs".into(), true));
            assert!(w.inspector.pending.is_none());
            w.send(Cmd::Check(None));
            w.send(Cmd::Deliver(7, "test".into(), None));
            assert!(!w.checking && !w.library.feeds[&7].sending);
        })
    });
}
