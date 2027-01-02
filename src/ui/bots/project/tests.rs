use super::{Act, Action, Change, Cmd, Deck, Event, Reference, Request};
use crate::ui::{
    bots::tests::{click, project_data},
    tests::{act, fixture},
};
use gpui::{Modifiers, MouseButton, TestAppContext, point, px, size};
use std::path::Path;

#[gpui::test]
fn launching_from_a_project_keeps_the_bot_draft(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(900.)));
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "project-input");
    cx.simulate_input("保留这段草稿");
    for shortcut in ["secondary-n", "alt-space"] {
        cx.simulate_keystrokes(shortcut);
        assert!(view.read_with(cx, |w, _| matches!(
            w.dialog.active,
            Some(crate::ui::Dialog::Quick)
        )));
        cx.simulate_keystrokes("escape");
        click(cx, "project-input");
        view.read_with(cx, |w, _| {
            assert_eq!(w.deck, Some(Deck::ProjectHome));
            assert_eq!(w.dialog.form.text, "保留这段草稿");
        });
    }
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Start(..) | Cmd::OpenHost(..) | Cmd::Bots(Request::Change(_))
    )));
}

#[gpui::test]
fn expanding_and_resizing_chat_keeps_the_composer_pinned(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(1480.), px(860.)));
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    assert!(cx.debug_bounds("project-thread").is_none());
    let base = cx.debug_bounds("submit-project-message").unwrap();
    click(cx, "toggle-project-chat");
    let panel = cx.debug_bounds("project-chat").unwrap();
    assert!(cx.debug_bounds("project-turn-10").is_some());
    assert!(cx.debug_bounds("project-turn-12").is_none());
    assert!(cx.debug_bounds("project-step-12").is_some());
    let handle = cx.debug_bounds("resize-project-chat").unwrap().center();
    cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
    for dy in [12., 56., 105.] {
        cx.simulate_mouse_move(
            handle - point(px(0.), px(dy)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(
        handle - point(px(0.), px(105.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let taller = cx.debug_bounds("project-chat").unwrap();
    assert!(
        taller.size.height > panel.size.height + px(50.),
        "{taller:?} {panel:?}"
    );
    assert_eq!(
        base.bottom(),
        cx.debug_bounds("submit-project-message").unwrap().bottom()
    );
    click(cx, "toggle-project-chat");
    assert!(cx.debug_bounds("project-chat").unwrap().size.height < panel.size.height);
}

#[gpui::test]
fn conversation_references_are_scoped_and_sent_only_to_the_project_bot(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1480.), px(860.)));
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "project-input");
    cx.simulate_input("检查进度");
    click(cx, "project-cite-task");
    click(cx, "bot-option-0");
    click(cx, "project-mention");
    click(cx, "bot-option-1");
    act(&view, cx, Act::Bots(Action::CiteTask(12)));
    act(&view, cx, Act::Bots(Action::CiteTask(13))); // Foreign project
    act(&view, cx, Act::Bots(Action::CiteTask(10))); // Coordinator turn
    view.update(cx, |w, cx| {
        w.add_project_reference(20, Reference::File("/test/one file.md".into()));
        assert_eq!(w.workspace.project_drafts[&20].references.len(), 3);
        assert_eq!(w.dialog.form.text, "检查进度");
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "project-reference-1");
    assert!(view.read_with(cx, |w, _| w.project_composing()
        && w.dialog.form.text == "检查进度"));
    click(cx, "submit-project-message");
    let commands: Vec<_> = rx
        .try_iter()
        .filter_map(|cmd| match cmd {
            Cmd::Bots(Request::Change(change)) => Some(change),
            _ => None,
        })
        .collect();
    assert!(matches!(commands.as_slice(), [Change::Run(20,text,root)]
        if root==Path::new("/test") && text.starts_with("#12  ") && text.ends_with("\"/test/one file.md\"\n检查进度") && !text.contains("@Atlas")));
    assert!(
        view.read_with(cx, |w, _| w.bots.conversation.expanded == Some(20)
            && w.workspace.project_drafts.is_empty())
    );
}

#[gpui::test]
fn local_files_cannot_be_forwarded_to_a_remote_bot_after_reconfiguration(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    view.update(cx, |w, cx| w.bots_event(project_data(), cx));
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    view.update(cx, |w, cx| {
        w.add_project_reference(20, Reference::File("/test/doc.txt".into()));
        let Event::Snapshot(mut data) = project_data() else {
            unreachable!()
        };
        data.bots.iter_mut().find(|bot| bot.id == 20).unwrap().host = Some(42);
        w.bots_event(Event::Snapshot(data), cx);
    });
    cx.simulate_input("检查此文档");
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.bots.notice.is_some()
        && w.dialog.form.text == "检查此文档"
        && w.project_composing()));
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, Cmd::Bots(Request::Change(_))))
    );
}

#[gpui::test]
fn replying_to_a_waiting_coordinator_does_not_enqueue_a_second_turn(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    view.update(cx, |w, cx| {
        let Event::Snapshot(mut data) = project_data() else {
            unreachable!()
        };
        let job = data.jobs.iter_mut().find(|job| job.id == 10).unwrap();
        job.state = "waiting".into();
        job.detail = "需要哪个版本？".into();
        job.session = Some(7);
        w.bots_event(Event::Snapshot(data), cx)
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "project-input");
    cx.simulate_input("v1.0");
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(
        cx,
        |w, _| matches!(&w.bots.pending,Some(Change::Reply(10,msg)) if msg=="v1.0")
    ));
    act(&view, cx, Act::Bots(Action::Cancel));
    assert!(view.read_with(cx, |w, _| w.workspace.project_drafts[&20].text == "v1.0"));
    click(cx, "submit-project-message");
    click(cx, "bot-confirm");
    let messages: Vec<_> = rx
        .try_iter()
        .filter_map(|cmd| match cmd {
            Cmd::Bots(Request::Change(change)) => Some(change),
            _ => None,
        })
        .collect();
    assert!(matches!(messages.as_slice(),[Change::Reply(10,text)] if text=="v1.0"));
    assert!(view.read_with(cx, |w, _| w.workspace.project_drafts.is_empty()));
}

#[gpui::test]
fn expanded_chat_remains_usable_with_large_type_and_long_drafts(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(760.), px(520.)));
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.ui_size = 18);
        w.bots_event(project_data(), cx)
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "toggle-project-chat");
    act(&view, cx, Act::Bots(Action::CiteTask(12)));
    cx.simulate_input(&"Long draft\n".repeat(50));
    cx.run_until_parked();
    let panel = cx.debug_bounds("project-chat").unwrap();
    for key in [
        "project-message",
        "project-reference-0",
        "submit-project-message",
        "toggle-project-chat",
        "project-thread",
    ] {
        let bounds = cx.debug_bounds(key).unwrap();
        assert!(
            bounds.is_contained_within(&panel) && bounds.size.height > px(0.),
            "{key} {bounds:?} in {panel:?}"
        );
    }
}

#[gpui::test]
fn project_agent_reuses_its_own_pty_and_keeps_the_ordinary_session_parked(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(900.)));
    view.update(cx, |w, cx| {
        w.bots_event(project_data(), cx);
        // Neither session has a job in the current history. The newer one
        // runs the same agent in the same repository for a different bot.
        let mut session = w.library.items[0].clone();
        session.id = 98;
        session.agent = "claude".into();
        session.link.kind = "bot".into();
        session.bot_id = Some(20);
        w.library.items.push(session.clone());
        session.id = 99;
        session.bot_id = Some(1);
        w.library.items.push(session);
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    act(&view, cx, Act::Bots(Action::CiteTask(12)));
    cx.simulate_input("保存这条草稿");
    click(cx, "project-open-agent");
    view.read_with(cx, |w, _| {
        assert_eq!(w.deck, Some(Deck::ProjectAgent));
        assert_eq!(w.library.current, Some(7));
        assert_eq!(w.terminal_session().unwrap().id, 98);
        assert!(
            !w.results()
                .iter()
                .any(|(_, a)| matches!(a, Act::Pane(_) | Act::Modal(crate::ui::Dialog::Branch(_))))
        );
    });
    assert!(cx.debug_bounds("project-agent-terminal").is_some());
    cx.simulate_input("x");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("secondary-shift-h secondary-shift-r secondary-shift-d secondary-alt-shift-d secondary-shift-w");
    view.read_with(cx, |w, _| {
        assert!(w.dialog.active.is_none());
        assert!(!w.panes.multi());
        assert!(w.project_terminal_visible());
    });
    click(cx, "chat-tab");
    assert!(view.read_with(cx, |w, _| w.terminal_session().is_none()));
    assert!(cx.debug_bounds("project-thread").is_some());
    cx.simulate_keystrokes("secondary-shift-j");
    assert!(view.read_with(cx, |w, _| w.project_terminal_visible()));
    click(cx, "project-agent-back");
    view.read_with(cx, |w, _| {
        assert_eq!(w.deck, Some(Deck::ProjectHome));
        let draft = &w.workspace.project_drafts[&20];
        assert_eq!(draft.text, "保存这条草稿");
        assert_eq!(draft.references.len(), 1);
        assert_eq!(w.library.current, Some(7));
    });
    click(cx, "project-open-agent");
    cx.simulate_keystrokes("secondary-w");
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::ProjectHome));
    let mut subscribed = false;
    let mut input = vec![];
    for cmd in rx.try_iter() {
        match cmd {
            Cmd::Visible(ids) => subscribed |= ids == [98],
            Cmd::Input(id, _) => input.push(id),
            Cmd::Close(..) | Cmd::Start(..) | Cmd::Deliver(..) | Cmd::Bots(Request::Change(_)) => {
                panic!("viewing the coordinator must not start, stop or dispatch a task")
            }
            _ => (),
        }
    }
    assert!(subscribed);
    assert_eq!(input, [98, 98]);
    act(&view, cx, Act::Session(7));
    assert!(view.read_with(cx, |w, _| {
        w.results().iter().any(|(_, a)| matches!(a, Act::Pane(_)))
    }));
}

#[gpui::test]
fn project_agent_without_a_live_binding_uses_the_scheduler_and_rejects_stale_input(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(850.)));
    view.update(cx, |w, cx| {
        w.bots_event(project_data(), cx);
        let mut session = w.library.items[0].clone();
        session.id = 98;
        session.agent = "claude".into();
        session.link.kind = "bot".into();
        session.bot_id = Some(20);
        session.link.profile = 123;
        w.library.items.push(session);
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "project-open-agent");
    assert!(cx.debug_bounds("project-thread").is_some());
    assert!(view.read_with(cx, |w, _| w.terminal_session().is_none()));
    cx.simulate_input("ignored");
    assert!(!rx.try_iter().any(|c| matches!(
        c,
        Cmd::Start(..) | Cmd::Input(..) | Cmd::Bots(Request::Change(_))
    )));
    click(cx, "project-input");
    cx.simulate_input("检查构建");
    click(cx, "submit-project-message");
    let mut sent = 0;
    for cmd in rx.try_iter() {
        match cmd {
            Cmd::Bots(Request::Change(Change::Run(20, message, root))) => {
                assert_eq!(message, "检查构建");
                assert_eq!(root, Path::new("/test"));
                sent += 1;
            }
            Cmd::Start(..) | Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Bots(Request::Change(_)) => {
                panic!("only the project bot can receive this message")
            }
            _ => (),
        }
    }
    assert_eq!(sent, 1);
    view.update(cx, |w, cx| {
        w.library.items[1].link.profile = 0;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.project_terminal_visible()));
    view.update(cx, |w, cx| {
        w.dialog.active = Some(crate::ui::Dialog::Paste(98, "late".into()));
        w.library.items[1].pid = None;
        w.library.items[1].exit = Some(0);
        cx.notify();
    });
    act(&view, cx, Act::ConfirmPaste);
    assert!(view.read_with(cx, |w, _| w.terminal_session().is_none()));
    assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Input(..))));
    // The scheduler restarts a stopped project agent using the original id.
    view.update(cx, |w, cx| {
        let mut snapshot = w.library.items.clone();
        snapshot[1].pid = Some(456);
        snapshot[1].exit = None;
        w.library.replace(snapshot);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.project_terminal_visible()));
    click(cx, "chat-tab");
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::ProjectHome));
}

#[gpui::test]
fn project_turns_wrap_across_the_bubble_in_both_views(cx: &mut TestAppContext) {
    use crate::ui::Role;
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(1560.), px(980.)));
    let Event::Snapshot(mut data) = project_data() else {
        unreachable!()
    };
    let short = "看一下当前项目的整体架构是否合理";
    let turn = data.jobs.iter_mut().find(|turn| turn.id == 10).unwrap();
    turn.goal = short.into();
    turn.state = "done".into();
    turn.detail = "可以先检查任务调度。".into();
    let mut long = turn.clone();
    long.id = 14;
    long.goal = short.repeat(18);
    let mut multi = turn.clone();
    multi.id = 15;
    multi.goal = format!("第一行\n{short}");
    data.jobs.insert(0, long);
    data.jobs.insert(0, multi);
    view.update(cx, |w, cx| {
        w.layout.sidebar_width = 307.;
        w.layout.drawer = Some(false);
        w.bots_event(Event::Snapshot(data), cx);
    });
    act(&view, cx, Act::Deck(Some(Deck::ProjectHome)));
    click(cx, "toggle-project-chat");
    for mode in ["home", "agent", "drawer", "large"] {
        match mode {
            "agent" => click(cx, "project-open-agent"),
            "drawer" => act(&view, cx, Act::ToggleDrawer),
            "large" => {
                cx.simulate_resize(size(px(1280.), px(820.)));
                view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = 19));
                cx.run_until_parked();
            }
            _ => (),
        }
        let natural = cx.update(|win, _| Role::Body.text_width(short, win));
        let line = Role::Body.line_height();
        for (key, lines) in [("project-question-10", 1.), ("project-question-15", 2.)] {
            let bubble = cx.debug_bounds(key).unwrap();
            assert!(bubble.size.width >= natural + px(20.), "{mode} {bubble:?}");
            assert!(
                (bubble.size.height - line * lines - px(20.)).abs() <= px(1.),
                "{mode} {bubble:?}"
            );
        }
        let bubble = cx.debug_bounds("project-question-14").unwrap();
        let time = cx.debug_bounds("project-timestamp-14").unwrap();
        let turn = cx.debug_bounds("project-turn-14").unwrap();
        assert!(bubble.right() < time.left() && time.right() <= turn.right() + px(1.));
        assert!(
            bubble.size.width > turn.size.width * 0.66 && bubble.size.height > line + px(20.),
            "{mode} {bubble:?}"
        );
    }
}
