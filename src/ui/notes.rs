use super::*;
use crate::notes::{Anchor, Note, Request, excerpt, feedback};

type EditTarget = (PathBuf, String, Anchor, String, Option<i64>);
struct Saving {
    target: EditTarget,
    after: i64,
    body: String,
}

#[derive(Default)]
pub(super) struct NoteUi {
    pub(super) draft: chat::Editor,
    pub(super) split: bool,
    pub(super) collapsed: bool,
    editing: Option<EditTarget>,
    saving: Option<Saving>,
    confirm: bool,
    history: bool,
    excluded: HashSet<i64>,
    jump: Option<(String, Anchor)>,
    scroll: UniformListScrollHandle,
}
#[derive(Clone)]
pub(super) enum Action {
    Split(bool),
    New(usize),
    Edit(i64),
    Save,
    Delete,
    Resolve(i64, bool),
    Select(i64),
    History,
    Collapse,
    Locate(i64),
    Stage,
}

// The virtual list, card and buttons share a single row pitch. Keep all
// three click targets usable at both ends of the text size control.
fn review_line_height() -> Pixels {
    (Role::Code.line_height() + px(7.)).max(px(24.))
}
fn review_card_height() -> Pixels {
    review_line_height() * 3. + px(11.)
}

impl Workspace {
    pub(super) fn locate_note(&mut self) {
        let Some((path, anchor)) = self.inspector.note_ui.jump.take() else {
            return;
        };
        let Some(p) = self.inspector.preview.as_ref().filter(|p| p.path == path) else {
            return;
        };
        if let Some(i) = p
            .diff_rows
            .as_ref()
            .and_then(|r| r.locate(anchor, self.inspector.note_ui.split))
        {
            self.inspector
                .preview_scroll
                .scroll_to_item(i, ScrollStrategy::Center);
        } else {
            self.error = Some(
                "此行不在最新 Diff 中，可在批注历史查看原文"
                    .ui_text()
                    .to_string(),
            );
        }
    }
    pub(super) fn note_action(&mut self, action: Action, window: &mut Window, cx: &mut Cx) {
        let Some(root) = self.root() else { return };
        let ui = &mut self.inspector.note_ui;
        match action {
            Action::Split(split) => {
                if ui.split != split {
                    ui.split = split;
                    if let Some(preview) = self.inspector.preview.as_mut() {
                        preview.clear_selection();
                        preview.end_drag();
                    }
                    self.inspector.preview_scroll = UniformListScrollHandle::new();
                }
            }
            Action::New(i) => {
                let Some(p) = &self.inspector.preview else {
                    return;
                };
                let Some(anchor) = p
                    .diff_rows
                    .as_ref()
                    .and_then(|r| r.unified.get(i))
                    .and_then(|r| r.changed())
                else {
                    return;
                };
                let key = (root, p.path.clone(), anchor, excerpt(&p.lines[i]), None);
                if ui.editing.as_ref() != Some(&key) {
                    ui.draft = Default::default();
                }
                ui.editing = Some(key);
                ui.confirm = false;
                self.marked.clear();
                self.dialog.form_scroll = ScrollHandle::new();
                ui.draft.viewport.reveal.set(true);
                self.dialog.active = Some(Dialog::Note);
            }
            Action::Edit(id) => {
                let Some(n) = self
                    .inspector
                    .notes
                    .iter()
                    .find(|n| n.root == root && n.id == id)
                else {
                    return;
                };
                let key = (root, n.path.clone(), n.anchor, n.excerpt.clone(), Some(id));
                if ui.editing.as_ref() != Some(&key) {
                    ui.draft = Default::default();
                    ui.draft.insert(&n.body);
                }
                ui.editing = Some(key);
                ui.confirm = false;
                self.marked.clear();
                self.dialog.form_scroll = ScrollHandle::new();
                ui.draft.viewport.reveal.set(true);
                self.dialog.active = Some(Dialog::Note);
            }
            Action::Save => self.note_submit(cx),
            Action::Delete => {
                if ui.saving.is_some() {
                    return;
                }
                if !ui.confirm {
                    ui.confirm = true;
                    return;
                }
                let Some((r, _, _, _, Some(id))) = ui.editing.take() else {
                    return;
                };
                if r == root {
                    self.dialog.active = None;
                    ui.draft = Default::default();
                    ui.excluded.remove(&id);
                    self.send(Cmd::Notes(root.clone(), Request::Delete(root, id)));
                }
            }
            Action::Resolve(id, value) => {
                ui.excluded.remove(&id);
                self.send(Cmd::Notes(root.clone(), Request::Resolve(root, id, value)));
            }
            Action::Select(id) => {
                if !ui.excluded.remove(&id) {
                    ui.excluded.insert(id);
                }
            }
            Action::History => {
                ui.collapsed = false;
                ui.history = !ui.history;
                ui.scroll = UniformListScrollHandle::new();
            }
            Action::Collapse => ui.collapsed = !ui.collapsed,
            Action::Locate(id) => {
                if let Some(n) = self
                    .inspector
                    .notes
                    .iter()
                    .find(|n| n.id == id && n.root == root)
                {
                    let path = n.path.clone();
                    if self
                        .project
                        .as_ref()
                        .is_some_and(|p| p.changes.iter().any(|c| c.path == path))
                    {
                        ui.jump = Some((path.clone(), n.anchor));
                        self.apply(Act::File(path, true), window, cx);
                    } else {
                        self.note_action(Action::Edit(id), window, cx);
                    }
                }
            }
            Action::Stage => {
                if !self.library.items.iter().any(|s| {
                    Some(s.id) == self.library.current
                        && s.pid.is_some()
                        && s.root == root
                        && s.agent != "shell"
                }) {
                    self.error = Some(
                        "请先在当前工作树启动或选择一个 Agent 会话"
                            .ui_text()
                            .to_string(),
                    );
                    return;
                };
                let notes: Vec<_> = self
                    .inspector
                    .notes
                    .iter()
                    .filter(|n| n.root == root && !n.resolved && !ui.excluded.contains(&n.id))
                    .collect();
                if notes.is_empty() {
                    self.error = Some("请勾选需要反馈的批注".ui_text().to_string());
                    return;
                }
                let prompt = feedback(&notes);
                if prompt.len() > 32 * 1024 {
                    self.error = Some("反馈内容超过 32 KiB，请分批发送".ui_text().to_string());
                    return;
                }
                self.stage_feedback(&prompt);
            }
        }
    }
    pub(super) fn note_payload(&self, id: i64, text: &str) -> Option<Request> {
        let session = self
            .library
            .items
            .iter()
            .find(|s| s.id == id && s.pid.is_some() && s.agent != "shell")?;
        crate::notes::receipt(&session.root, &self.inspector.notes, text)
    }
    pub(super) fn note_failed(&mut self) {
        // Never discard the edit buffer on a queue, validation or SQLite error.
        self.inspector.note_ui.saving = None;
    }
    pub(super) fn note_updated(&mut self) {
        let ui = &mut self.inspector.note_ui;
        let Some(pending) = &ui.saving else {
            return;
        };
        let (root, path, anchor, excerpt, id) = &pending.target;
        // A normal worktree refresh can arrive before the save completes.
        let Some(saved) = self.inspector.notes.iter().find(|n| {
            n.root == *root
                && n.path == *path
                && n.anchor == *anchor
                && n.excerpt == *excerpt
                && n.body == pending.body
                && id.map_or(n.id > pending.after, |existing| n.id == existing)
        }) else {
            return;
        };
        if ui.editing.as_ref() == Some(&pending.target) {
            if crate::notes::sanitize(&ui.draft.text).ok().as_ref() == Some(&pending.body) {
                ui.draft = Default::default();
                ui.editing = None;
                if matches!(self.dialog.active, Some(Dialog::Note)) {
                    self.dialog.active = None;
                    self.marked.clear();
                }
            } else if let Some(target) = &mut ui.editing {
                // Text entered during the write is a new edit of this note.
                target.4 = Some(saved.id);
            }
        }
        ui.saving = None;
    }
    pub(super) fn note_submit(&mut self, cx: &mut Cx) {
        let Some(target) = self.inspector.note_ui.editing.clone() else {
            return;
        };
        if self.inspector.note_ui.saving.is_some() {
            return;
        }
        let (root, path, anchor, excerpt, id) = target.clone();
        if self.root().as_ref() != Some(&root) {
            self.dialog.active = None;
            return;
        }
        let body = match crate::notes::sanitize(&self.inspector.note_ui.draft.text) {
            Ok(body) => body,
            Err(err) => {
                let message = err.to_string();
                self.error = Some(match message.as_str() {
                    "批注应为 1–2000 字" => "批注应为 1–2000 字".ui_text().to_string(),
                    "批注含不可见控制字符" => {
                        "批注含不可见控制字符".ui_text().to_string()
                    }
                    _ => message,
                });
                cx.notify();
                return;
            }
        };
        let request = match id {
            Some(id) => Request::Edit(root.clone(), id, body.clone()),
            None => Request::Create {
                root: root.clone(),
                path,
                anchor,
                excerpt,
                body: body.clone(),
            },
        };
        if self.tx.try_send(Cmd::Notes(root, request)).is_err() {
            self.error = Some("后台忙或已停止，批注草稿已保留".ui_text().to_string());
            cx.notify();
            return;
        }
        let after = self
            .inspector
            .notes
            .iter()
            .map(|n| n.id)
            .max()
            .unwrap_or_default();
        self.inspector.note_ui.saving = Some(Saving {
            target,
            after,
            body,
        });
        self.inspector.note_ui.collapsed = false;
        self.inspector.note_ui.history = false;
        self.inspector.note_ui.scroll = UniformListScrollHandle::new();
        cx.notify();
    }

    pub(super) fn note_dialog(&self, cx: &Cx) -> AnyElement {
        let Some((_, path, anchor, excerpt, id)) = &self.inspector.note_ui.editing else {
            return div().into_any_element();
        };
        let edited = id.is_some();
        let (text, index) = self.inspector.note_ui.draft.multiline(
            Some(&self.marked),
            "描述问题及期望的修改…".ui_text(),
            &self.dialog.form_scroll,
        );
        let mut buttons = row().w_full().gap(px(6.));
        if edited {
            buttons = buttons.child(
                self.button("note-delete", Act::Note(Action::Delete), cx)
                    .child(label(
                        if self.inspector.note_ui.confirm {
                            "确认删除"
                        } else {
                            "删除批注"
                        },
                        RED,
                        Role::Body,
                    )),
            );
        }
        buttons = buttons
            .child(grow())
            .child(self.button("note-cancel", Act::Dismiss, cx).child(label(
                "取消",
                SUB,
                Role::Body,
            )))
            .child(
                self.button("note-save", Act::Note(Action::Save), cx)
                    .bg(rgb(0x463519))
                    .child(label(
                        if self.inspector.note_ui.saving.is_some() {
                            "正在保存…"
                        } else {
                            "保存批注  ↵"
                        },
                        GOLD,
                        Role::Emphasis,
                    )),
            );
        let body = col()
            .w(px(498.))
            .max_w(relative(0.92))
            .rounded(px(14.))
            .p(px(18.))
            .gap(px(12.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(0x866028))
            .shadow_lg()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("diff", GOLD, 16.))
                    .child(label(
                        if edited {
                            "编辑批注"
                        } else {
                            "添加批注"
                        },
                        MAIN,
                        Role::Heading,
                    ))
                    .child(grow())
                    .child(self.glyph("note-close", "x", Act::Dismiss, cx)),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(label(path.clone(), SUB, Role::Code).truncate().flex_1())
                    .child(tag(if anchor.old {
                        tr!("原行 {0}", anchor.line)
                    } else {
                        tr!("新行 {0}", anchor.line)
                    })),
            )
            .child(
                label(
                    format!("{} {}", if anchor.old { "−" } else { "+" }, excerpt),
                    if anchor.old { RED } else { GREEN },
                    Role::Code,
                )
                .bg(rgb(CODE))
                .rounded(px(6.))
                .p(px(9.))
                .truncate(),
            )
            .child(
                div()
                    .id("note-text")
                    .debug_selector(|| "note-text".into())
                    .cursor_text()
                    .track_scroll(&self.dialog.form_scroll)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                            w.focus.focus(win);
                            w.marked.clear();
                            w.inspector
                                .note_ui
                                .draft
                                .click_at(index(e.position), e.click_count);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .h(px(109.))
                    .w_full()
                    .p(px(10.))
                    .overflow_y_scroll()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(0x996829))
                    .bg(rgb(CODE))
                    .typography(Role::Body)
                    .child(text),
            )
            .child(
                row()
                    .child(label("仅保存至本机 · 发送前可编辑", MUTED, Role::Hint))
                    .child(grow())
                    .child(label(
                        format!("{}/2000", self.inspector.note_ui.draft.text.chars().count()),
                        SUB,
                        Role::Number,
                    )),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(label(e, RED, Role::Hint).truncate())
            })
            .child(buttons);
        div()
            .id("note-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x04060cc0))
            .child(body)
            .into_any_element()
    }

    fn review_card(&self, n: &Note, cx: &Cx) -> Div {
        let id = n.id as usize;
        let mut header = row().gap(px(3.)).w_full();
        if !n.resolved {
            header = header.child(
                self.button(("check-note", id), Act::Note(Action::Select(n.id)), cx)
                    .size(review_line_height())
                    .px_0()
                    .justify_center()
                    .child(
                        row()
                            .size(px(15.))
                            .justify_center()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(LINE))
                            .when(!self.inspector.note_ui.excluded.contains(&n.id), |d| {
                                d.bg(rgb(0x47331a))
                                    .border_color(rgb(0x80602c))
                                    .child(icon("check", GOLD, 11.))
                            }),
                    ),
            );
        } else {
            header = header.child(icon("check", GREEN, 13.));
        }
        header = header.child(
            self.button(("goto-note", id), Act::Note(Action::Locate(n.id)), cx)
                .h(review_line_height())
                .px(px(3.))
                .flex_1()
                .min_w_0()
                .flex_shrink()
                .child(label(n.path.clone(), SUB, Role::Code).flex_1().truncate())
                .child(label(
                    format!("{}{}", if n.anchor.old { "−" } else { "+" }, n.anchor.line),
                    if n.anchor.old { RED } else { GREEN },
                    Role::Number,
                )),
        );
        let status = if n.automatic {
            "自动解决 · 行已变化"
        } else if n.resolved {
            "已解决"
        } else if n.sent {
            "已发送"
        } else {
            "待处理"
        };
        col()
            .h(review_card_height())
            .w_full()
            .px(px(12.))
            .py(px(4.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(header)
            .child(
                self.button(("body-note", id), Act::Note(Action::Edit(n.id)), cx)
                    .h(review_line_height())
                    .w_full()
                    .px_0()
                    .child(
                        label(
                            n.body.replace('\n', " "),
                            if n.resolved { SUB } else { MAIN },
                            Role::Body,
                        )
                        .truncate(),
                    ),
            )
            .child(
                row()
                    .gap(px(3.))
                    .child(
                        label(status, if n.resolved { GREEN } else { MUTED }, Role::Badge)
                            .min_w_0()
                            .truncate(),
                    )
                    .child(grow())
                    .child(
                        self.button(("edit-note", id), Act::Note(Action::Edit(n.id)), cx)
                            .h(review_line_height())
                            .px(px(6.))
                            .child(label("编辑", SUB, Role::Hint)),
                    )
                    .child(
                        self.button(
                            ("resolve-note", id),
                            Act::Note(Action::Resolve(n.id, !n.resolved)),
                            cx,
                        )
                        .h(review_line_height())
                        .px(px(6.))
                        .child(label(
                            if n.resolved { "重开" } else { "解决" },
                            if n.resolved { SUB } else { GREEN },
                            Role::Hint,
                        )),
                    ),
            )
    }

    pub(super) fn review_list(&self, cx: &Cx) -> Div {
        let ui = &self.inspector.note_ui;
        let open = self.inspector.notes.iter().filter(|n| !n.resolved).count();
        let selected = self
            .inspector
            .notes
            .iter()
            .filter(|n| !n.resolved && !ui.excluded.contains(&n.id))
            .count();
        let count = if ui.history {
            self.inspector.notes.len()
        } else {
            open
        };
        let mut panel = col()
            .flex_shrink_0()
            .max_h(relative(0.52))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .h(review_line_height() + px(8.))
                    .flex_shrink_0()
                    .px(px(7.))
                    .child(
                        self.button("show-notes", Act::Note(Action::Collapse), cx)
                            .flex_shrink()
                            .min_w_0()
                            .px(px(6.))
                            .h(review_line_height())
                            .child(icon(
                                if ui.collapsed { "right" } else { "down" },
                                MUTED,
                                12.,
                            ))
                            .child(
                                label(tr!("待解决  {0}", open), GOLD, Role::Emphasis).truncate(),
                            ),
                    )
                    .child(grow())
                    .child(
                        self.button("note-history", Act::Note(Action::History), cx)
                            .flex_shrink()
                            .min_w_0()
                            .h(review_line_height())
                            .px(px(6.))
                            .child(
                                label(
                                    if ui.history {
                                        "仅待解决".ui_text().to_string()
                                    } else {
                                        tr!("全部批注  {0}", self.inspector.notes.len())
                                    },
                                    SUB,
                                    Role::Hint,
                                )
                                .truncate(),
                            ),
                    ),
            );
        if !ui.collapsed && count > 0 {
            panel = panel.child(
                div()
                    .h(review_card_height() * count.min(3) as f32)
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        uniform_list(
                            "notes-list",
                            count,
                            cx.processor(|w, range: std::ops::Range<usize>, _, cx| {
                                w.inspector
                                    .notes
                                    .iter()
                                    .filter(|n| w.inspector.note_ui.history || !n.resolved)
                                    .skip(range.start)
                                    .take(range.len())
                                    .map(|n| w.review_card(n, cx))
                                    .collect()
                            }),
                        )
                        .track_scroll(ui.scroll.clone())
                        .size_full(),
                    ),
            );
            if open > 0 {
                panel = panel.child(
                    row().w_full().px(px(12.)).py(px(8.)).flex_shrink_0().child(
                        self.button("notes-feedback", Act::Note(Action::Stage), cx)
                            .w_full()
                            .justify_center()
                            .bg(rgb(0x30281c))
                            .border_1()
                            .border_color(rgb(0x674924))
                            .child(icon("open", GOLD, 13.))
                            .child(
                                label(
                                    tr!("发送给 Agent 修复  ·  {0}", selected),
                                    GOLD,
                                    Role::Emphasis,
                                )
                                .truncate(),
                            ),
                    ),
                );
            }
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Action, Anchor, Dialog, InspectorTab, Role};
    use crate::ui::tests::{act, fixture};
    use gpui::{TestAppContext, point, px, size};

    #[gpui::test]
    fn diff_hit_targets_follow_the_ui_size_in_both_modes(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(1280.), px(790.)));
        act(&view, cx, Act::Tab(InspectorTab::Diff));
        cx.update(|_, app| {
            view.update(app, |w, cx| {
                let path = "src/hello.rs".to_owned();
                w.inspector.pending = Some((path.clone(), true));
                assert!(
                    w.inspector
                        .accept_preview(path, true, "@@ -41 +72 @@\n-old\n+new")
                );
                cx.notify();
            })
        });
        for font_size in [11, 19] {
            cx.update(|_, app| {
                view.update(app, |w, cx| w.change_prefs(cx, |p| p.ui_size = font_size))
            });
            for split in [false, true] {
                act(&view, cx, Act::Note(Action::Split(split)));
                let (bounds, height) = view.read_with(cx, |w, _| {
                    assert_eq!(Role::Body.size(), px(f32::from(font_size)));
                    let list = w.inspector.preview_scroll.0.borrow();
                    let height =
                        list.last_item_size.unwrap().contents.height / if split { 2. } else { 3. };
                    assert!(height >= Role::Code.line_height());
                    (list.base_handle.bounds(), height)
                });
                // The addition is row 3 in Unified, row 2 on the right in Split.
                let x = if split {
                    bounds.center().x
                } else {
                    bounds.left()
                };
                let y = bounds.top() + height * if split { 1.5 } else { 2.5 };
                cx.simulate_click(point(x + px(12.), y), Default::default());
                cx.run_until_parked();
                view.read_with(cx, |w, _| {
                    assert!(matches!(w.dialog.active, Some(Dialog::Note)));
                    assert_eq!(
                        w.inspector.note_ui.editing.as_ref().unwrap().2,
                        Anchor {
                            old: false,
                            line: 72
                        }
                    );
                });
                act(&view, cx, Act::Dismiss);
            }
        }
    }
}
