use super::{AGENTS, Act, Action, Feed, Message, Workspace};
use crate::{
    session::Phase,
    transcript::Chat,
    ui::tests::{act, fixture},
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use serde_json::json;

fn message(role: &str, text: &str) -> Message {
    Message {
        role: role.into(),
        text: text.into(),
        ..Default::default()
    }
}

fn read_feed(
    cx: &mut TestAppContext,
    log: Vec<Message>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (view, cx, _receivers) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(850.)));
    view.update(cx, |w, _| {
        w.library.feeds.entry(7).or_default().receive(log)
    });
    act(&view, cx, Act::Chat(Action::Chat));
    (view, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} not found"))
        .center();
    cx.simulate_click(at, Modifiers::none());
}

#[gpui::test]
fn codex_approval_and_tool_result_update_the_same_turn(cx: &mut TestAppContext) {
    let mut chat = Chat::default();
    for row in [
        json!({"timestamp":100,"payload":{"type":"user_message","message":"test"}}),
        json!({"timestamp":101,"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"test"}]}}),
        json!({"timestamp":140,"payload":{"type":"agent_message","message":"working"}}),
        json!({"timestamp":160,"payload":{"type":"function_call","name":"Bash","call_id":"a","arguments":{"cmd":"cargo test"}}}),
        json!({"timestamp":170,"payload":{"type":"exec_approval_request","call_id":"a","command":["cargo","test"]}}),
    ] {
        chat.apply(&row);
    }
    let (view, cx) = read_feed(cx, chat.messages());
    assert!(cx.debug_bounds("approve-3").is_some());
    assert!(cx.debug_bounds("step-1").is_none());
    let editor = cx.debug_bounds("compose-lines").unwrap();
    chat.apply(&json!({"timestamp":260,"payload":{"type":"function_call_output","call_id":"a","output":"ok"}}));
    view.update(cx, |w, cx| {
        let f = w.library.feeds.get_mut(&7).unwrap();
        f.receive(chat.messages());
        assert_eq!(f.turns.len(), 1);
        assert_eq!(f.turns[0].steps, [1, 2, 3]);
        assert_eq!(f.turns[0].result, Some(2));
        assert_eq!(f.previews().count(), 2);
        assert_eq!(f.cards().count(), 4);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("approve-3").is_none());
    let reply = cx.debug_bounds("reply-0").unwrap();
    assert!(cx.debug_bounds("prompt-0").unwrap().bottom() < reply.top());
    assert!(cx.debug_bounds("step-2").is_none());
    click(cx, "process-0");
    let open = cx.debug_bounds("reply-0").unwrap();
    assert!(open.size.height > reply.size.height);
    for (step, reply) in [
        ("step-1", "reply-1"),
        ("step-2", "reply-2"),
        ("step-3", "reply-3"),
    ] {
        let step = cx.debug_bounds(step).unwrap();
        assert!(open.contains(&step.center()));
        assert!(cx.debug_bounds(reply).is_none());
    }
    click(cx, "expand-msg-2");
    assert!(cx.debug_bounds("output-2-line-2").is_some());
    click(cx, "process-0");
    // GPUI retains old selectors across frames. Verify the actual layout.
    assert_eq!(cx.debug_bounds("reply-0").unwrap(), reply);
    assert_eq!(editor, cx.debug_bounds("compose-lines").unwrap());
}

#[gpui::test]
fn every_preset_shows_one_reply_and_copies_only_its_answer(cx: &mut TestAppContext) {
    let (view, cx) = read_feed(
        cx,
        vec![
            message("user", "fix"),
            message("assistant", "checking"),
            message("tool", "check"),
            message("assistant", "Result"),
            message("diff", "-before\n+after"),
            message("assistant", "Details"),
        ],
    );
    for (i, agent) in AGENTS.iter().enumerate() {
        view.update(cx, |w, cx| {
            w.library.items[0].agent = agent.id.to_owned();
            crate::extensions::themes::activate(crate::extensions::themes::THEMES[i].1);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("reply-0").is_some(), "{}", agent.name);
        assert!(cx.debug_bounds("chat-text-1").is_none());
        assert!(cx.debug_bounds("chat-text-3").is_some());
        assert!(cx.debug_bounds("chat-text-5").is_some());
        assert!(cx.debug_bounds("step-4").is_none());
        click(cx, "copy-answer-0");
        let text = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(text.as_deref(), Some("Result\n\nDetails"));
    }
    crate::extensions::themes::activate(crate::extensions::themes::THEMES[0].1);
    click(cx, "process-0");
    click(cx, "expand-msg-4");
    assert!(cx.debug_bounds("output-4-line-1").is_some());
}

#[gpui::test]
fn streaming_preserves_disclosure_and_failures_reopen_it(cx: &mut TestAppContext) {
    let mut log = vec![message("user", "test"), message("tool", "test")];
    let (view, cx) = read_feed(cx, log.clone());
    click(cx, "expand-msg-1");
    let update = |cx: &mut VisualTestContext, log: &[Message]| {
        view.update(cx, |w, cx| {
            w.library.feeds.get_mut(&7).unwrap().receive(log.to_vec());
            cx.notify();
        });
        cx.run_until_parked();
    };
    log.push(message("tool", "retry"));
    update(cx, &log);
    assert!(cx.debug_bounds("step-2").is_some());
    let before = cx.debug_bounds("reply-0").unwrap().size.height;
    click(cx, "process-0");
    assert!(cx.debug_bounds("reply-0").unwrap().size.height < before);
    log[2].text.push_str("\n\nerror");
    log[2].failed = true;
    update(cx, &log);
    assert!(cx.debug_bounds("output-2-line-2").is_some());
    log.push(message("assistant", "recovered"));
    update(cx, &log);
    assert!(cx.debug_bounds("chat-text-3").is_some());
    view.read_with(cx, |w, _| {
        assert_eq!(
            w.feed().unwrap().previews().next_back().unwrap().text,
            "recovered"
        );
    });
}

#[test]
fn repeated_prompts_and_hooks_keep_their_turn_across_log_rotation() {
    let mut f = Feed::default();
    let ask = || message("user", "test");
    f.receive(vec![
        ask(),
        message("assistant", "A"),
        ask(),
        message("assistant", "B"),
    ]);
    f.add_prompt("test".into());
    f.hook(message("tool", "command"));
    f.receive(vec![
        ask(),
        message("assistant", "B"),
        ask(),
        message("assistant", "C"),
    ]);
    assert_eq!(f.turns.len(), 2);
    assert_eq!(f.turns[0].id, 2);
    assert_eq!(f.turns[1].id, 4);
    assert_eq!(f.turns[1].steps, [3]);
    assert_eq!(
        f.cards().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["test", "B", "test", "command", "C"]
    );
    f.add_prompt("second".into());
    f.receive(vec![
        ask(),
        message("assistant", "B"),
        ask(),
        message("assistant", "C"),
        message("user", "second"),
        message("assistant", "D"),
    ]);
    assert_eq!(f.turns[1].steps, [3]);
    assert!(f.turns[2].steps.is_empty());
}

#[test]
fn explicit_boundaries_without_prompt_and_multiple_progress_updates() {
    let mut f = Feed::default();
    let progress = |text| Message {
        phase: Some(Phase::Progress),
        ..message("assistant", text)
    };
    f.receive(vec![
        message("assistant", "first"),
        Message {
            turn_start: true,
            ..progress("working")
        },
        progress("reading"),
    ]);
    assert_eq!(f.turns.len(), 2);
    assert_eq!(f.turns[1].result, Some(2));
    assert_eq!(f.previews().count(), 2);
}

#[test]
fn hook_only_sessions_keep_actions_visible_and_bound_history() {
    let mut f = Feed::default();
    f.add_prompt("first".into());
    for i in 0..1000 {
        f.hook(Message {
            title: "heartbeat".into(),
            ..message("system", &i.to_string())
        });
    }
    assert_eq!(f.cards().count(), 2);
    f.hook(Message {
        title: "question".into(),
        ..message("system", "continue?")
    });
    assert_eq!(f.turns[0].approvals, [2]);
    f.hook(Message {
        title: "worker_done".into(),
        ..message("system", "result")
    });
    assert_eq!(f.turns[0].answer, [3]);
    assert!(f.turns[0].approvals.is_empty());
    f.add_prompt("second".into());
    f.hook(message("tool", "run"));
    assert_eq!(f.turns.len(), 2);
    assert_eq!(f.turns[1].steps, [5]);
}

#[test]
fn long_prompt_uses_the_same_clipping_as_the_native_echo() {
    let mut f = Feed::default();
    let prompt = "中文🌟用例".repeat(3000);
    f.add_prompt(prompt.clone());
    f.receive(vec![
        message("user", &crate::transcript::prompt_preview(&prompt)),
        message("assistant", "ok"),
    ]);
    assert_eq!(f.turns.len(), 1);
    assert_eq!(f.cards().count(), 2);
}

#[gpui::test]
fn approval_keeps_draft_away_from_the_terminal_until_resolved(cx: &mut TestAppContext) {
    let (view, cx) = read_feed(
        cx,
        vec![
            message("user", "test"),
            message("approval", "check command"),
        ],
    );
    view.update(cx, |w, _| {
        w.library.feeds.get_mut(&7).unwrap().editor.insert("draft")
    });
    act(&view, cx, Act::Chat(Action::Send));
    view.read_with(cx, |w, _| {
        let f = w.feed().unwrap();
        assert_eq!(f.editor.text, "draft");
        assert!(!f.sending);
        assert!(w.error.is_some());
    });
    click(cx, "approve-1");
    assert!(view.read_with(cx, |w, _| !w.is_chat()));
}

#[gpui::test]
fn many_steps_do_not_build_collapsed_rows_or_duplicate_terminal_output(cx: &mut TestAppContext) {
    let mut log = vec![message("user", "test")];
    log.extend((1..159).map(|n| message("tool", &format!("step-{n}\n\n{}", "ok\n".repeat(400)))));
    log.push(message("assistant", "result"));
    let (view, cx) = read_feed(cx, log);
    view.update(cx, |w, cx| {
        w.library.items[0].metrics.status = "等待输入".into();
        let f = w.feed().unwrap();
        assert!(f.has_transcript);
        assert_eq!(f.turns.len(), 1);
        assert_eq!(f.turns[0].steps.len(), 158);
        assert!(f.expanded.is_empty());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("step-158").is_none());
    assert!(cx.debug_bounds("chat-text-159").is_some());
    assert!(cx.debug_bounds("reply-0").unwrap().size.height < px(180.));
    assert!(cx.debug_bounds("page-scrollbar").is_none());
}

#[test]
fn delayed_answer_does_not_attach_to_the_next_queued_prompt() {
    let mut f = Feed::default();
    f.add_prompt("first".into());
    f.hook(message("tool", "check first"));
    f.add_prompt("next".into());
    f.hook(message("tool", "check next"));
    let mut native = vec![message("user", "first"), message("assistant", "A")];
    f.receive(native.clone());
    assert_eq!(f.turns[0].answer, [2]);
    assert_eq!(f.turns[1].steps, [4]);
    assert!(f.turns[1].answer.is_empty());
    native.extend([message("user", "next"), message("assistant", "B")]);
    f.receive(native);
    assert_eq!(f.turns.len(), 2);
    assert_eq!(f.turns[1].answer, [5]);
    assert_eq!(
        f.previews().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["first", "A", "next", "B"]
    );
}

#[test]
fn local_hook_before_promptless_native_turn_stays_with_its_prompt() {
    let mut f = Feed::default();
    let prev = message("assistant", "earlier");
    f.receive(vec![prev.clone()]);
    f.add_prompt("next".into());
    f.hook(message("tool", "check"));
    f.receive(vec![
        prev,
        Message {
            turn_start: true,
            ..message("assistant", "answer")
        },
    ]);
    assert_eq!(f.turns.len(), 2);
    assert_eq!(f.turns[1].prompt, Some(1));
    assert_eq!(f.turns[1].steps, [2]);
    assert_eq!(f.turns[1].answer, [3]);
}
