use super::{
    Act, Action, BLUE, Document, GREEN, Mark, Message, RED, Role, Selection, State, Syntax,
    needs_expand, themes,
};
use crate::ui::tests::{act, fixture};
use gpui::{Modifiers, MouseButton, TestAppContext, point, px, size};
use std::rc::Rc;

fn message(text: &str) -> Message {
    Message {
        role: "assistant".into(),
        text: text.to_string(),
        ..Default::default()
    }
}

#[test]
fn paragraphs_keep_unicode_emphasis_and_isolate_fence_grammars() {
    let m = message(
        "# 结果\n- **正常** `--all`\n```rust\n\tlet x = 42;\n```\n~~~diff\n-foo\n+bar\n~~~\n*结束*",
    );
    let (doc, blocks) = Document::parse(&m, true);
    assert_eq!(
        doc.text,
        "结果\n• 正常 --all\n\tlet x = 42;\n-foo\n+bar\n结束"
    );
    assert_eq!(doc.lines[0].role, Role::Heading);
    let row = &doc.lines[1];
    let text = &doc.text[row.bytes.clone()];
    assert_eq!(&text[row.marks[0].0.clone()], "正常");
    assert_eq!(row.marks[1].1, Mark::Code);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].0, 2);
    let syntax = Syntax::fence(&blocks[0].1, blocks[0].2.iter().map(String::as_str));
    assert!(
        syntax
            .spans(0)
            .iter()
            .any(|(bytes, _)| &blocks[0].2[0][bytes.clone()] == "let")
    );
    assert_eq!(doc.lines[3].tint, RED);
    assert_eq!(doc.lines[4].tint, GREEN);
    assert_eq!(doc.lines[5].marks[0].1, Mark::Italic);
}

#[test]
fn folded_body_is_bounded_and_tool_text_remains_literal() {
    let mut m = message(&"🗂".repeat(2_000));
    assert!(needs_expand(&m));
    let (doc, _) = Document::parse(&m, false);
    assert_eq!(doc.text.chars().count(), 1_401);
    assert!(doc.text.ends_with('…'));
    m.text = "plain\n".repeat(800);
    assert_eq!(Document::parse(&m, false).0.lines.len(), 32);
    m.role = "tool".into();
    m.text = "echo '**test**'\n```\n\t-~".to_string();
    let (doc, _) = Document::parse(&m, true);
    assert_eq!(doc.text, m.text);
    assert!(doc.lines.iter().all(|r| r.role == Role::Code));
}

#[test]
fn inline_code_uses_the_current_readable_ink_without_reparsing() {
    let (doc, _) = Document::parse(&message("`cargo test`"), false);
    let code = &doc.lines[0].marks[0].1;
    for (_, palette) in themes::THEMES {
        themes::activate(palette);
        let source = themes::source();
        let ink = source.ink(BLUE);
        assert_eq!(code.style().color, Some(gpui::rgb(ink).into()));
        assert!(themes::contrast(ink, source.selection) >= 4.5);
    }
    themes::activate(themes::THEMES[0].1);
}

#[gpui::test]
fn drag_copies_formatted_unicode_and_unexpanded_tabs(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(1350.), px(800.)));
    view.update(cx, |w, _| {
        let feed = w.library.feeds.get_mut(&7).unwrap();
        feed.receive(vec![message("**星空**\n```rust\n\tlet x = 42;\n```")]);
    });
    act(&view, cx, Act::Chat(Action::Chat));
    for _ in 0..2 {
        let first = cx.debug_bounds("output-0-line-0").unwrap();
        let last = cx.debug_bounds("output-0-line-1").unwrap();
        let start = point(first.left() + px(1.), first.center().y);
        let end = point(last.right() - px(1.), last.center().y);
        cx.simulate_mouse_down(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-c"
        } else {
            "ctrl-c"
        });
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "星空\n\tlet x = 42;"
        );
        act(&view, cx, Act::Chat(Action::Expand(0)));
    }
}

#[gpui::test]
fn cache_reuses_unchanged_messages_and_retires_old_selection(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    view.update(cx, |_, cx| {
        let mut state = State::default();
        let m = message("hello");
        let doc = state.document(1, &m, false, cx);
        assert!(Rc::ptr_eq(&doc, &state.document(1, &m, false, cx)));
        state.selection.set(Some(Selection {
            id: 1,
            anchor: 0,
            head: 5,
        }));
        assert_eq!(state.selected_text().as_deref(), Some("hello"));
        state.retain(|id| id != 1);
        assert!(state.selected_text().is_none());
        assert!(state.documents.borrow().is_empty());
        let mut m = message(&"hello\n".repeat(100));
        let doc = state.document(2, &m, false, cx);
        m.text.push_str("new streamed tail");
        assert!(Rc::ptr_eq(&doc, &state.document(2, &m, false, cx)));
        assert!(
            state
                .document(2, &m, true, cx)
                .text
                .ends_with("new streamed tail")
        );
    });
}
