use super::{Act, Cmd, Update, Workspace};
use crate::ui::{
    notes::Action as Review,
    tests::{act, fixture},
};
use gpui::{
    ClipboardItem, Entity, Modifiers, MouseButton, Pixels, Point, ScrollStrategy, TestAppContext,
    VisualTestContext, point, px, size,
};

fn load(view: &Entity<Workspace>, cx: &mut VisualTestContext, diff: bool, text: &str) {
    cx.simulate_resize(size(px(1440.), px(850.)));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            let path = "src/hello.rs".to_owned();
            w.inspector.pending = Some((path.clone(), diff));
            w.update(
                Update::Preview("/test".into(), path, diff, text.into()),
                window,
                cx,
            );
            cx.notify();
        });
    });
    cx.run_until_parked();
}

// The real text layout is the reference for clicks across fonts and scroll offsets.
fn at(
    view: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    line: usize,
    byte: usize,
    old: Option<bool>,
) -> Point<Pixels> {
    view.read_with(cx, |w, _| {
        let p = w.inspector.preview.as_ref().unwrap();
        let rows = p.pointer.painted.borrow();
        let row = rows
            .iter()
            .find(|r| r.index == line && r.old == old)
            .unwrap();
        let origin = row.layout.position_for_index(byte).unwrap();
        point(origin.x, row.layout.bounds().center().y)
    })
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn copy(cx: &mut VisualTestContext) -> String {
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    });
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap()
}

#[gpui::test]
fn selection_uses_shaped_text_and_copies_the_original_source(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let original = "fn greet() {\r\n\tlet name = \"星空\";\r\n\r\n\tprint(name);\r\n}\r\n";
    load(&view, cx, false, original);
    assert_eq!(copy(cx), original);
    for body in [11, 19] {
        view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = body));
        cx.run_until_parked();
        let from = at(&view, cx, 1, "    let name = \"".len(), None);
        let to = at(&view, cx, 3, "    print".len(), None);
        drag(cx, to, from);
        assert_eq!(copy(cx), "星空\";\r\n\r\n\tprint");
        let copy_button = cx.debug_bounds("copy-preview").unwrap().center();
        cx.write_to_clipboard(ClipboardItem::new_string("unrelated".into()));
        cx.simulate_click(copy_button, Modifiers::none());
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "星空\";\r\n\r\n\tprint"
        );
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        assert_eq!(copy(cx), original);
        assert!(view.read_with(cx, |w, _| {
            w.inspector.preview.as_ref().unwrap().has_selection()
        }));
    }
    assert!(
        !rx.try_iter()
            .any(|msg| matches!(msg, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn diff_text_drag_does_not_open_a_review_or_cross_columns(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    load(
        &view,
        cx,
        true,
        "@@ -1,2 +1,2 @@\n-let old = 5;\n+let new = 8;\n context\n",
    );
    for old in [None, Some(false), Some(true)] {
        act(&view, cx, Act::Note(Review::Split(old.is_some())));
        let removed = old == Some(true);
        let from = at(&view, cx, if removed { 1 } else { 2 }, 5, old);
        let to = at(&view, cx, 3, 4, old);
        drag(cx, from, to);
        assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
        assert_eq!(
            copy(cx),
            if removed {
                "old = 5;\n con"
            } else {
                "new = 8;\n con"
            }
        );
    }
    act(&view, cx, Act::Note(Review::Split(false)));
    assert!(view.read_with(cx, |w, _| {
        !w.inspector.preview.as_ref().unwrap().has_selection()
    }));
}

#[gpui::test]
fn selection_tracks_scrolled_rows_and_is_replaced_on_refresh(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let text = (0..180)
        .map(|i| format!("let n = {i};\n"))
        .collect::<String>();
    load(&view, cx, false, &text);
    view.update(cx, |w, cx| {
        w.inspector
            .preview_scroll
            .scroll_to_item(90, ScrollStrategy::Center);
        cx.notify();
    });
    cx.run_until_parked();
    let a = at(&view, cx, 90, 8, None);
    let b = at(&view, cx, 91, 10, None);
    drag(cx, a, b);
    assert_eq!(copy(cx), "90;\nlet n = 91");
    load(&view, cx, false, "// updated\n");
    assert_eq!(copy(cx), "// updated\n");
    view.read_with(cx, |w, _| {
        let p = w.inspector.preview.as_ref().unwrap();
        assert!(!p.has_selection());
        assert!(!p.syntax.get().unwrap().spans(0).is_empty());
    });
}

#[gpui::test]
fn word_line_and_shift_click_follow_the_visible_text(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    load(&view, cx, false, "let user_id = 42;\nlet next = 1;");
    let name = at(&view, cx, 0, 8, None);
    for (click_count, expected) in [(2, "user_id"), (3, "let user_id = 42;\n")] {
        cx.simulate_event(gpui::MouseDownEvent {
            position: name,
            button: MouseButton::Left,
            click_count,
            ..Default::default()
        });
        cx.simulate_mouse_up(name, MouseButton::Left, Modifiers::none());
        assert_eq!(copy(cx), expected);
    }
    let start = at(&view, cx, 0, 4, None);
    let end = at(&view, cx, 0, 16, None);
    cx.simulate_click(start, Modifiers::none());
    cx.simulate_click(end, Modifiers::shift());
    assert_eq!(copy(cx), "user_id = 42");
    cx.simulate_click(end, Modifiers::none());
    assert!(!view.read_with(cx, |w, _| {
        w.inspector.preview.as_ref().unwrap().has_selection()
    }));
}
