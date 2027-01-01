use crate::ui::{
    AGENTS, Act, Cmd, Dialog, panes,
    tests::{act, fixture},
};
use gpui::{ClipboardItem, EntityInputHandler, TestAppContext};

#[gpui::test]
fn command_aliases_keep_the_same_agent_in_quick_launch_and_jump(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    view.update(cx, |w, _| {
        w.launcher.available = AGENTS.iter().map(|p| p.id).collect()
    });
    for (query, id) in [
        ("KiMi-CoDe", "kimi"),
        ("QoderCLI", "qoder"),
        ("qodercn", "qoder"),
        ("qoderclicn", "qoder"),
        ("qoder-cn", "qoder"),
        ("agy", "agy"),
        ("Gemini", "gemini"),
        ("OpenCode", "opencode"),
        ("Cursor", "cursor-agent"),
        ("Cursor-Agent", "cursor-agent"),
        ("QWEN", "qwen"),
        ("DeepSeek", "dsh"),
        ("dsh", "dsh"),
    ] {
        cx.simulate_keystrokes("alt-space");
        cx.simulate_input(query);
        view.read_with(cx, |w, _| {
            assert!(
                matches!(w.quick_action(w.dialog.index), Some(Act::Start(agent)) if agent == id)
            );
            assert!(
                w.results()
                    .iter()
                    .any(|(_, a)| matches!(a, Act::Start(agent) if *agent == id))
            );
        });
        cx.simulate_keystrokes("escape");
    }
}

#[gpui::test]
fn number_keys_keep_preset_identity_and_launch_context(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, _| {
        w.profile = 42;
        w.launcher.available = AGENTS.iter().map(|p| p.id).collect();
    });
    for (digit, preset) in "1234567890".chars().zip(AGENTS) {
        cx.simulate_keystrokes("alt-space");
        cx.simulate_keystrokes(&digit.to_string());
        assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
        assert!(commands.try_iter().any(|cmd| {
            matches!(cmd, Cmd::Start(root, id, None, link)
                if id == preset.id && root.to_str() == Some("/test") && link.profile == 42)
        }));
    }
}

#[gpui::test]
fn alternate_layout_characters_do_not_trigger_shortcuts(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_keystrokes("alt-space secondary-2 alt-2 2->é ctrl-alt-u->€");
    view.read_with(cx, |w, _| {
        assert!(matches!(w.dialog.active, Some(Dialog::Quick)));
        assert_eq!(w.dialog.query, "é€");
    });
    cx.simulate_keystrokes("secondary-backspace é->2");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "codex"))
    );
}

#[gpui::test]
fn arrows_follow_the_arc_and_skip_filtered_agents(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_keystrokes("alt-space");
    for expected in [
        "codex",
        "agy",
        "kimi",
        "grok",
        "mcode",
        "traecli",
        "pi",
        "gemini",
        "opencode",
        "cursor-agent",
        "qwen",
        "dsh",
        "qoder",
        "zcode",
        "claude",
    ] {
        assert_eq!(
            view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
            expected
        );
        cx.simulate_keystrokes("right");
    }
    cx.simulate_input("code");
    cx.simulate_keystrokes("down");
    assert_eq!(view.read_with(cx, |w, _| AGENTS[w.dialog.index].id), "kimi");
    cx.simulate_keystrokes("up left enter");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "claude"))
    );
}

#[gpui::test]
fn changing_quick_pages_never_reassigns_number_keys_or_ignores_search(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    view.update(cx, |w, _| w.launcher.available.push("gemini"));
    cx.simulate_keystrokes("alt-space pagedown");
    assert_eq!(
        view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
        "gemini"
    );
    cx.simulate_keystrokes("2");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "codex"))
    );
    cx.simulate_keystrokes("alt-space");
    cx.simulate_input("gemini");
    cx.simulate_keystrokes("pageup");
    assert_eq!(
        view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
        "gemini"
    );
    cx.simulate_keystrokes("enter");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "gemini"))
    );
}

#[gpui::test]
fn search_digits_and_empty_results_never_launch_or_reach_the_terminal(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_keystrokes("alt-space secondary-k 2 right enter");
    view.read_with(cx, |w, _| {
        assert!(matches!(w.dialog.active, Some(Dialog::Quick)));
        assert_eq!(w.dialog.query, "2");
        assert!(w.quick_action(w.dialog.index).is_none());
    });
    cx.simulate_keystrokes("backspace");
    view.update(cx, |w, cx| {
        assert!(!w.dialog.quick_search);
        cx.write_to_clipboard(ClipboardItem::new_string("  mCoDe\r\n".into()));
    });
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(
        view.read_with(cx, |w, _| AGENTS[w.dialog.index].id),
        "mcode"
    );
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| matches!(w.dialog.active, Some(Dialog::Programs))));
    cx.simulate_keystrokes("escape");
    assert!(
        view.read_with(cx, |w, _| matches!(w.dialog.active, Some(Dialog::Quick))
            && w.dialog.query.trim() == "mCoDe")
    );
    cx.simulate_keystrokes("ctrl-u");
    cx.simulate_input("不会发送给终端");
    cx.simulate_keystrokes("enter ctrl-u escape");
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()
        && w.library.current == Some(7)));
    assert!(
        !commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(..) | Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn composing_text_is_committed_before_launch(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_keystrokes("alt-space");
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.replace_and_mark_text_in_range(None, "cla", None, window, cx);
            assert!(w.dialog.quick_search && w.dialog.query.is_empty());
        })
    });
    act(&view, cx, Act::Submit);
    assert!(view.read_with(cx, |w, _| !w.marked.is_empty()
        && matches!(w.dialog.active, Some(Dialog::Quick))));
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| matches!(w.dialog.active, Some(Dialog::Quick))));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.replace_text_in_range(None, "CLAUDE Code", window, cx);
            assert!(w.marked.is_empty());
        })
    });
    cx.simulate_keystrokes("enter");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Start(_, id, ..) if id == "claude"))
    );
}

#[gpui::test]
fn split_without_a_session_opens_a_fresh_launcher(cx: &mut TestAppContext) {
    let (view, cx, _commands) = fixture(cx);
    cx.simulate_keystrokes("alt-space k i escape");
    view.update(cx, |w, _| {
        w.library.current = None;
        w.launcher.available = vec!["claude"];
    });
    act(&view, cx, Act::Pane(panes::Action::Split(false)));
    view.read_with(cx, |w, _| {
        assert!(matches!(w.dialog.active, Some(Dialog::Quick)));
        assert!(!w.dialog.quick_search && w.dialog.query.is_empty());
        assert!(matches!(
            w.quick_action(w.dialog.index),
            Some(Act::Start("claude"))
        ));
    });
}
