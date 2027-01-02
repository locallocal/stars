use super::{Act, Cmd, Dialog, FileAction, Preview, State, Update, Workspace};
use crate::ui::{
    notes::Action as Review,
    tests::{act, fixture},
};
use gpui::{
    ClipboardItem, Entity, EntityInputHandler, Modifiers, TestAppContext, VisualTestContext, px,
    size,
};
use std::{fs, path::Path, sync::Arc};

fn document(text: &str) -> Preview {
    let mut state = State {
        pending: Some(("main.rs".into(), false)),
        ..Default::default()
    };
    assert!(state.accept_preview("main.rs".into(), false, text));
    let mut p = state.preview.unwrap();
    p.start_edit("/test".into(), text.into());
    p
}

#[test]
fn edits_restore_graphemes_mixed_terminators_and_the_final_empty_row() {
    let original = "\u{feff}头\r\na\u{301}👋🏽\n最后\r\n";
    let mut p = document(original);
    assert_eq!(p.lines.len(), 4);
    p.begin_selection(1, None, 0, 1, false);
    p.replace_selection("", Some(true)).unwrap();
    assert_eq!(p.lines[1], "👋🏽");
    p.move_cursor("right", false, false, 1);
    p.replace_selection("", Some(false)).unwrap();
    assert_eq!(p.lines[1], "");
    p.replace_selection("", Some(false)).unwrap();
    assert_eq!(p.save_contents(), "\u{feff}头\n最后\r\n");
    for _ in 0..3 {
        assert!(p.undo_edit(false));
    }
    assert!(!p.dirty());
    assert_eq!(p.save_contents(), original);
    p.select_all(false);
    p.replace_selection("x\ny", None).unwrap();
    assert_eq!(p.save_contents(), "\u{feff}x\r\ny");
    assert!(p.undo_edit(false));
    assert_eq!(p.save_contents(), original);
    assert!(p.undo_edit(true));
    assert_eq!(p.save_contents(), "\u{feff}x\r\ny");
    p.select_all(false);
    p.replace_selection("", None).unwrap();
    assert_eq!(p.save_contents(), "\u{feff}");
    assert_eq!(p.lines.as_slice(), [""]);
    assert!(!p.undo_edit(true));
}

#[test]
fn drafts_do_not_cross_nested_project_boundaries() {
    let mut p = document("base");
    p.path = "nested/main.rs".into();
    p.replace_selection("draft ", None).unwrap();
    let mut state = State {
        preview: Some(p),
        ..Default::default()
    };
    state.park_preview();
    assert!(!state.restore_draft(Path::new("/test/nested"), "main.rs"));
    assert!(state.restore_draft(Path::new("/test"), "nested/main.rs"));
    assert_eq!(state.preview.unwrap().save_contents(), "draft base");
}

#[test]
fn empty_document_safely_rejects_oversize_paste_and_keeps_the_selection() {
    let mut p = document("");
    p.select_all(false);
    assert!(!p.has_selection());
    p.replace_selection("宽\t字\nnext", None).unwrap();
    p.move_cursor("home", false, false, 1);
    p.move_cursor("up", true, false, 1);
    assert_eq!(p.copy_text(), "宽\t字\n");
    assert!(
        p.replace_selection(&"w".repeat(crate::projects::MAX_BYTES), None)
            .is_err()
    );
    assert_eq!(p.copy_text(), "宽\t字\n");
    assert_eq!(p.save_contents(), "宽\t字\nnext");
    p.replace_selection("", Some(true)).unwrap();
    assert_eq!(p.save_contents(), "next");
}

fn open(view: &Entity<Workspace>, cx: &mut VisualTestContext, root: &Path, text: &str, diff: bool) {
    cx.simulate_resize(size(px(1380.), px(820.)));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            Arc::make_mut(w.project.as_mut().unwrap()).root = root.to_owned();
            w.library.items[0].root = root.to_owned();
            let path = String::from("main.rs");
            w.inspector.pending = Some((path.clone(), diff));
            w.update(
                Update::Preview(root.to_owned(), path, diff, text.into()),
                win,
                cx,
            );
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let target = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(target.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn project_drawer_parks_edited_files_when_returning_home(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    let mut initial = document("base");
    initial.replace_selection("draft ", None).unwrap();
    view.update(cx, |w, _| {
        w.inspector.preview = Some(initial);
    });
    let home = Some(crate::ui::Deck::ProjectHome);
    act(&view, cx, Act::Deck(home));
    assert!(view.read_with(cx, |w, _| w.inspector.preview.is_none()));
    act(&view, cx, Act::File("main.rs".into(), false));
    assert!(view.read_with(cx, |w, _| w.deck == home && w.editing_file()));
    cx.simulate_input("more ");
    act(&view, cx, Act::Inspect("/test".into()));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.update(Update::Project(w.project.clone().unwrap(), true), win, cx);
            assert_eq!(w.deck, home);
            assert!(w.inspector.preview.is_none());
            assert!(w.inspector.pending.is_none());
        })
    });
    act(&view, cx, Act::File("main.rs".into(), false));
    view.read_with(cx, |w, _| {
        let file = w.inspector.preview.as_ref().unwrap();
        assert_eq!(file.save_contents(), "draft more base");
    });
    assert!(
        !commands
            .try_iter()
            .any(|c| matches!(c, Cmd::Preview(..) | Cmd::Input(..)))
    );
}

#[gpui::test]
fn file_ime_undo_save_and_conflicts_are_isolated_from_the_terminal(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let path = root.join("main.rs");
    fs::write(&path, "a\r\n").unwrap();
    open(&view, cx, &root, "a\r\n", false);
    click(cx, "edit-file");
    let initial = view.read_with(cx, |w, _| w.source_caret()).unwrap();
    cx.simulate_keystrokes("right enter tab");
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.replace_and_mark_text_in_range(None, "wen", None, win, cx);
        })
    });
    cx.run_until_parked();
    let ime = view.read_with(cx, |w, _| w.source_caret()).unwrap();
    assert!(ime.top() > initial.top() && ime.left() > initial.left());
    cx.update(|win, app| view.update(app, |w, cx| w.replace_text_in_range(None, "文", win, cx)));
    cx.simulate_keystrokes("secondary-z secondary-shift-z secondary-s");
    assert_eq!(fs::read_to_string(&path).unwrap(), "a\r\n\t文\r\n");
    assert!(view.read_with(cx, |w, _| !w.inspector.preview.as_ref().unwrap().dirty()));
    fs::write(&path, "agent changed it").unwrap();
    cx.simulate_input("x");
    click(cx, "save-file");
    assert_eq!(fs::read_to_string(&path).unwrap(), "agent changed it");
    assert!(view.read_with(cx, |w, _| w.error.is_some()
        && w.inspector.preview.as_ref().unwrap().dirty()));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog.active,
        Some(Dialog::FileChanges(Some(_)))
    )));
    act(&view, cx, Act::Dismiss);
    act(
        &view,
        cx,
        Act::Hosts(crate::ui::hosts::Action::OpenEnvironment(None)),
    );
    act(&view, cx, Act::File("main.rs".into(), false));
    assert!(view.read_with(cx, |w, _| {
        w.inspector
            .preview
            .as_ref()
            .unwrap()
            .save_contents()
            .contains("文x")
    }));
    act(&view, cx, Act::Close(None));
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog.active,
        Some(Dialog::FileChanges(None))
    )));
    act(&view, cx, Act::Dismiss);
    act(&view, cx, Act::Back);
    act(&view, cx, Act::EditFile(FileAction::Discard));
    assert!(view.read_with(cx, |w, _| w.inspector.unsaved_paths().is_empty()));
    let commands: Vec<_> = commands.try_iter().collect();
    assert_eq!(
        commands
            .iter()
            .filter(|msg| matches!(msg, Cmd::FileSaved(dir) if dir==&root))
            .count(),
        1
    );
    assert!(
        !commands
            .iter()
            .any(|msg| matches!(msg, Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Close(_)))
    );
}

#[gpui::test]
fn selection_popup_stages_only_selected_side_with_line_numbers(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    let root = Path::new("/test");
    open(
        &view,
        cx,
        root,
        "@@ -15,2 +15,2 @@\n before\n-old\n+new\n",
        true,
    );
    act(&view, cx, Act::Note(Review::Split(true)));
    view.update(cx, |w, cx| {
        w.library
            .feeds
            .entry(7)
            .or_default()
            .editor
            .insert("existing");
        let p = w.inspector.preview.as_mut().unwrap();
        p.begin_selection(1, Some(false), 1, 1, false);
        p.extend_selection(3, Some(false), 4);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "add-selection");
    view.read_with(cx, |w, _| {
        assert!(w.composing());
        let draft = &w.feed().unwrap().editor.text;
        assert!(
            draft.starts_with("existing\nmain.rs · Diff WORKTREE L15-L16\n"),
            "{draft}"
        );
        assert!(draft.contains("before\n+new"));
        assert!(!draft.contains("-old"));
    });
    assert!(
        !commands
            .try_iter()
            .any(|msg| matches!(msg, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn source_popup_preserves_pending_edits_and_a_full_draft(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    open(&view, cx, Path::new("/test"), "hello", false);
    view.update(cx, |w, cx| {
        let p = w.inspector.preview.as_mut().unwrap();
        p.start_edit("/test".into(), "hello".into());
        p.replace_selection("x", None).unwrap();
        p.select_all(false);
        w.library
            .feeds
            .entry(7)
            .or_default()
            .editor
            .insert(&"a".repeat(128 * 1024));
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "add-selection");
    view.update(cx, |w, cx| {
        assert!(w.editing_file());
        assert!(w.error.is_some());
        w.library.feeds.get_mut(&7).unwrap().editor = Default::default();
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "add-selection");
    assert!(view.read_with(cx, |w, _| {
        w.feed()
            .unwrap()
            .editor
            .text
            .contains("main.rs:L1\n```\nxhello")
    }));
    act(&view, cx, Act::File("main.rs".into(), false));
    assert!(view.read_with(cx, |w, _| w.inspector.preview.as_ref().unwrap().dirty()));
}

#[gpui::test]
fn editing_reveals_the_caret_at_both_scroll_extremes(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    fs::write(root.join("main.rs"), "").unwrap();
    open(&view, cx, &root, "", false);
    click(cx, "edit-file");
    let value = format!("{}{}", "line\n".repeat(500), "z".repeat(4096));
    cx.write_to_clipboard(ClipboardItem::new_string(value));
    cx.simulate_keystrokes("secondary-v");
    for end in [true, false] {
        if !end {
            cx.simulate_keystrokes("secondary-up");
        }
        view.read_with(cx, |w, _| {
            let h = w.inspector.preview_scroll.0.borrow();
            let offset = h.base_handle.offset();
            let bounds = h.base_handle.bounds();
            let caret = w.source_caret().unwrap();
            assert!(
                bounds.contains(&caret.center()),
                "caret={caret:?} scroll={offset:?} bounds={bounds:?}"
            );
            assert_eq!(offset.x < px(-100.), end);
            assert_eq!(offset.y < px(-100.), end);
        });
    }
    cx.simulate_keystrokes("pagedown down");
    view.read_with(cx, |w, _| {
        let h = w.inspector.preview_scroll.0.borrow();
        let bounds = h.base_handle.bounds();
        let caret = w.source_caret().unwrap();
        assert!(bounds.contains(&caret.center()));
        assert!(
            caret.top() > bounds.center().y,
            "moving down should retain preceding lines"
        );
    });
}

#[gpui::test]
fn terminal_context_is_the_selection_at_mouse_up_even_if_output_changes(cx: &mut TestAppContext) {
    use crate::vt::{Frame, Row, Span};
    use gpui::{MouseButton, point};
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(850.)));
    view.update(cx, |w, cx| {
        w.library.frames.insert(
            7,
            Arc::new(Frame {
                rows: vec![Row {
                    spans: vec![Span {
                        text: "hello world".into(),
                        width: 11,
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }),
        );
        cx.notify();
    });
    cx.run_until_parked();
    let origin = view.read_with(cx, |w, _| w.terminal.bounds.get().origin);
    let first = origin + point(px(1.), px(3.));
    let last = first + point(px(32.), px(0.));
    cx.simulate_mouse_down(first, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(last, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(last, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    view.update(cx, |w, cx| {
        w.library.frames.insert(7, Arc::new(Frame::default()));
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "add-selection");
    assert!(view.read_with(cx, |w, _| {
        w.feed()
            .unwrap()
            .editor
            .text
            .contains("Terminal\n```\nhello\n")
    }));
    assert!(
        !commands
            .try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[test]
fn pending_highlight_preserves_only_unmodified_rows_across_splices() {
    let mut p = document("let a = 1;\nlet b = 2;\nlet c = 3;");
    assert!(
        p.syntax
            .set(super::syntax::Syntax::parse(&p.path, &p.lines, None))
            .is_ok()
    );
    let before = p.syntax_spans(0).to_vec();
    let after = p.syntax_spans(2).to_vec();
    assert!(!after.is_empty());
    p.begin_selection(1, None, 0, 1, false);
    p.replace_selection("文\n", None).unwrap();
    p.replace_selection("🐦", None).unwrap();
    assert_eq!(p.syntax_spans(0), before);
    assert!(p.syntax_spans(2).is_empty());
    assert_eq!(p.syntax_spans(3), after);
}

#[gpui::test]
fn typing_while_saving_leaves_newer_text_dirty(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let path = root.join("main.rs");
    fs::write(&path, "").unwrap();
    open(&view, cx, &root, "", false);
    click(cx, "edit-file");
    view.update(cx, |w, cx| {
        w.insert_source("first", None, cx);
        w.file_action(FileAction::Save, cx);
        w.insert_source(" second", None, cx);
    });
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "first");
    assert!(view.read_with(cx, |w, _| w.inspector.preview.as_ref().unwrap().dirty()));
    act(&view, cx, Act::Back);
    act(&view, cx, Act::EditFile(FileAction::SaveAndClose));
    assert_eq!(fs::read_to_string(&path).unwrap(), "first second");
    assert!(view.read_with(cx, |w, _| w.inspector.preview.is_none()
        && w.inspector.unsaved_paths().is_empty()));
}
