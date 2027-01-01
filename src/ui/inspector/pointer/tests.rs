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
    load_path(view, cx, "src/hello.rs", diff, text)
}

fn load_path(
    view: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    path: &str,
    diff: bool,
    text: &str,
) {
    cx.simulate_resize(size(px(1440.), px(850.)));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            let path = path.to_owned();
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

fn assert_popup_above(cx: &mut VisualTestContext, start: Point<Pixels>) {
    let button = cx.debug_bounds("add-selection").unwrap();
    let top = start.y - super::preview::source_row_height() / 2.;
    assert!(
        (button.left() - start.x).abs() <= px(1.),
        "{button:?} / {start:?}"
    );
    assert!(
        (top - button.bottom() - px(4.)).abs() <= px(1.),
        "{button:?} / {start:?}"
    );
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
        assert_popup_above(cx, from);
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
        assert_popup_above(cx, from);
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
    for (from, to) in [(a, b), (b, a)] {
        drag(cx, from, to);
        assert_popup_above(cx, a);
        assert_eq!(copy(cx), "90;\nlet n = 91");
    }
    load(&view, cx, false, "// updated\n");
    assert_eq!(copy(cx), "// updated\n");
    view.read_with(cx, |w, _| {
        let p = w.inspector.preview.as_ref().unwrap();
        assert!(!p.has_selection());
        assert!(!p.syntax.get().unwrap().spans(0).is_empty());
    });
}

#[gpui::test]
fn context_icon_follows_the_start_even_while_editing_the_first_line(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    let text = "\tlet answer = 42;\n\nlet next = 7;\n";
    load(&view, cx, false, text);
    for editing in [false, true] {
        if editing {
            view.update(cx, |w, cx| {
                w.inspector
                    .preview
                    .as_mut()
                    .unwrap()
                    .start_edit("/test".into(), text.into());
                cx.notify();
            });
            cx.run_until_parked();
        }
        let a = at(&view, cx, 0, "    let ".len(), None);
        let b = at(&view, cx, 0, "    let answer".len(), None);
        let c = at(&view, cx, 2, 3, None);
        for (from, to) in [(a, b), (a, c), (c, a)] {
            drag(cx, from, to);
            assert_popup_above(cx, a);
        }
        assert_eq!(copy(cx), "answer = 42;\n\nlet");
    }
}

#[gpui::test]
fn context_icon_at_the_end_of_a_wide_first_line_leaves_toolbar_buttons_free(
    cx: &mut TestAppContext,
) {
    let (view, cx, _) = fixture(cx);
    let text = "x".repeat(1200);
    load(&view, cx, false, &text);
    view.update(cx, |w, cx| {
        let scroll = &w.inspector.preview_scroll.0.borrow().base_handle;
        scroll.set_offset(point(-scroll.max_offset().width, px(0.)));
        cx.notify();
    });
    cx.run_until_parked();
    let start = at(&view, cx, 0, text.len() - 3, None);
    let end = at(&view, cx, 0, text.len(), None);
    drag(cx, start, end);
    let popup = cx.debug_bounds("add-selection").unwrap();
    let edit = cx.debug_bounds("edit-file").unwrap();
    let copy_button = cx.debug_bounds("copy-preview").unwrap();
    assert!(start.x > edit.left());
    assert!(popup.bottom() < start.y && popup.right() < edit.left());
    cx.simulate_click(copy_button.center(), Modifiers::none());
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "xxx");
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

#[gpui::test]
fn wide_rows_keep_their_tail_selectable_in_both_diff_modes_and_source(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let wide = "i\t中文".repeat(1500);
    let tail = 1 + wide.replace('\t', "    ").len();
    let text = format!("@@ -1 +1 @@\n-{wide}before\n+{wide}after\n");
    for diff in [false, true] {
        load(&view, cx, diff, &text);
        for split in [false, true].into_iter().filter(|s| !s || diff) {
            act(&view, cx, Act::Note(Review::Split(split)));
            let scroll = view.read_with(cx, |w, _| {
                w.inspector.preview_scroll.0.borrow().base_handle.clone()
            });
            let b = scroll.bounds();
            assert!(scroll.max_offset().width > px(40_000.));
            let y = b.bottom() + px(5.);
            drag(
                cx,
                point(b.left() + px(5.), y),
                point(b.right() - px(1.), y),
            );
            assert_eq!(scroll.offset().x, -scroll.max_offset().width);
            for (line, expected) in [(1, "before"), (2, "after")] {
                let old = split.then_some(line == 1);
                let start = at(&view, cx, line, tail - "i    中文".len(), old);
                let end = at(&view, cx, line, tail + expected.len(), old);
                assert!(
                    b.contains(&start) && b.contains(&end),
                    "split={split} line={line} {start:?} {end:?} {b:?}"
                );
                if split {
                    assert_eq!(end.x < b.center().x, line == 1);
                }
                drag(cx, start, end);
                assert_eq!(copy(cx), format!("i\t中文{expected}"));
            }
        }
    }
}

#[gpui::test]
fn visible_width_tracks_fallback_glyphs_and_shrinks_after_edit(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let text = format!(
        "@@ -1 +1 @@\n-{}\n+{}tail",
        "中".repeat(700),
        "i".repeat(1300)
    );
    for (diff, split) in [(true, false), (true, true), (false, false)] {
        load_path(&view, cx, "mixed.txt", diff, &text);
        act(&view, cx, Act::Note(Review::Split(split)));
        let scroll = view.read_with(cx, |w, _| {
            w.inspector.preview_scroll.0.borrow().base_handle.clone()
        });
        let b = scroll.bounds();
        for (line, byte) in [(1, 2101), (2, 1305)] {
            let at = at(&view, cx, line, byte, split.then_some(line == 1));
            let edge = if split && line == 1 {
                b.center().x
            } else {
                b.right()
            };
            assert!(
                at.x <= edge + scroll.max_offset().width,
                "split={split} line={line} {at:?} {edge:?} {:?}",
                scroll.max_offset()
            );
        }
    }
    view.update(cx, |w, cx| {
        w.inspector
            .preview
            .as_mut()
            .unwrap()
            .start_edit("/test".into(), text.clone());
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-down");
    view.read_with(cx, |w, _| {
        let scroll = &w.inspector.preview_scroll.0.borrow().base_handle;
        assert!(scroll.offset().x < px(-100.));
        assert!(
            scroll
                .bounds()
                .contains(&w.source_caret().unwrap().center())
        );
    });
    cx.simulate_keystrokes("secondary-a backspace");
    view.read_with(cx, |w, _| {
        let scroll = &w.inspector.preview_scroll.0.borrow().base_handle;
        assert_eq!(scroll.max_offset().width, px(0.));
        assert_eq!(scroll.offset().x, px(0.));
        assert!(
            scroll
                .bounds()
                .contains(&w.source_caret().unwrap().center())
        );
    });
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    cx.simulate_keystrokes("secondary-v");
    view.read_with(cx, |w, _| {
        let scroll = &w.inspector.preview_scroll.0.borrow().base_handle;
        assert!(
            scroll
                .bounds()
                .contains(&w.source_caret().unwrap().center()),
            "caret={:?} offset={:?} max={:?}",
            w.source_caret(),
            scroll.offset(),
            scroll.max_offset()
        );
    });
}

#[gpui::test]
fn wheel_and_thumb_reach_the_last_row_without_losing_selection(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let text = format!(
        "@@ -1,100001 +1,100001 @@\n{}-old\n+{}end",
        " x\n".repeat(100_000),
        "q".repeat(500)
    );
    load_path(&view, cx, "long.txt", true, &text);
    for split in [false, true] {
        act(&view, cx, Act::Note(Review::Split(split)));
        let scroll = view.read_with(cx, |w, _| {
            w.inspector.preview_scroll.0.borrow().base_handle.clone()
        });
        let b = scroll.bounds();
        for (modifiers, x, y) in [
            (Modifiers::shift(), 0., -100.),
            (Modifiers::none(), -50., 0.),
            (Modifiers::none(), 0., -200.),
        ] {
            cx.simulate_event(gpui::ScrollWheelEvent {
                position: b.center(),
                delta: gpui::ScrollDelta::Pixels(point(px(x), px(y))),
                modifiers,
                ..Default::default()
            });
            cx.run_until_parked();
        }
        assert_eq!(scroll.offset(), point(px(-150.), px(-200.)));
        let x = b.right() + px(5.);
        drag(
            cx,
            point(x, b.top() + px(6.)),
            point(x, b.bottom() - px(1.)),
        );
        assert!((scroll.offset().y + scroll.max_offset().height).abs() < px(1.));
        let old = split.then_some(false);
        let start = at(&view, cx, 100_002, 30, old);
        let end = at(&view, cx, 100_002, 35, old);
        assert!(b.contains(&start) && b.contains(&end));
        drag(cx, start, end);
        assert_eq!(copy(cx), "qqqqq");
        drag(
            cx,
            point(x, b.bottom() - px(5.)),
            point(x, b.top() + px(1.)),
        );
        assert_eq!(scroll.offset().y, px(0.));
        assert_eq!(copy(cx), "qqqqq");
    }
}
