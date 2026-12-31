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
    pub(super) draft: String,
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
            self.error = Some("此行不在最新 Diff 中，可在批注历史查看原文".into());
        }
    }
    pub(super) fn note_action(&mut self, action: Action, window: &mut Window, cx: &mut Cx) {
        let Some(root) = self.root() else { return };
        let ui = &mut self.inspector.note_ui;
        match action {
            Action::Split(split) => {
                if ui.split != split {
                    ui.split = split;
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
                    ui.draft.clear();
                }
                ui.editing = Some(key);
                ui.confirm = false;
                self.marked.clear();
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
                    ui.draft.clone_from(&n.body);
                }
                ui.editing = Some(key);
                ui.confirm = false;
                self.marked.clear();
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
                    ui.draft.clear();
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
                    self.error = Some("请先在当前工作树启动或选择一个 Agent 会话".into());
                    return;
                };
                let notes: Vec<_> = self
                    .inspector
                    .notes
                    .iter()
                    .filter(|n| n.root == root && !n.resolved && !ui.excluded.contains(&n.id))
                    .collect();
                if notes.is_empty() {
                    self.error = Some("请勾选需要反馈的批注".into());
                    return;
                }
                let prompt = feedback(&notes);
                if prompt.len() > 32 * 1024 {
                    self.error = Some("反馈内容超过 32 KiB，请分批发送".into());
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
            if crate::notes::sanitize(&ui.draft).ok().as_ref() == Some(&pending.body) {
                ui.draft.clear();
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
        let body = match crate::notes::sanitize(&self.inspector.note_ui.draft) {
            Ok(body) => body,
            Err(err) => {
                self.error = Some(err.to_string());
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
            self.error = Some("后台忙或已停止，批注草稿已保留".into());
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
        let text = format!("{}{}", self.inspector.note_ui.draft, self.marked);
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
                        12.,
                    )),
            );
        }
        buttons = buttons
            .child(grow())
            .child(
                self.button("note-cancel", Act::Dismiss, cx)
                    .child(label("取消", SUB, 12.)),
            )
            .child(
                self.button("note-save", Act::Note(Action::Save), cx)
                    .bg(rgb(0x463519))
                    .child(
                        label(
                            if self.inspector.note_ui.saving.is_some() {
                                "正在保存…"
                            } else {
                                "保存批注  ↵"
                            },
                            GOLD,
                            12.,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    ),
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
                    .child(
                        label(
                            if edited {
                                "编辑批注"
                            } else {
                                "添加批注"
                            },
                            MAIN,
                            15.,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(grow())
                    .child(self.glyph("note-close", "x", Act::Dismiss, cx)),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(mono(path.clone(), SUB, 12.).truncate().flex_1())
                    .child(tag(format!(
                        "{}行 {}",
                        if anchor.old { "原" } else { "新" },
                        anchor.line
                    ))),
            )
            .child(
                mono(
                    format!("{} {}", if anchor.old { "−" } else { "+" }, excerpt),
                    if anchor.old { RED } else { GREEN },
                    12.,
                )
                .bg(rgb(CODE))
                .rounded(px(6.))
                .p(px(9.))
                .truncate(),
            )
            .child(
                div()
                    .id("note-text")
                    .h(px(109.))
                    .w_full()
                    .p(px(10.))
                    .overflow_y_scroll()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(0x996829))
                    .bg(rgb(CODE))
                    .text_size(ui_px(13.))
                    .line_height(ui_px(20.))
                    .text_color(rgb(if text.is_empty() { MUTED } else { MAIN }))
                    .child(if text.is_empty() {
                        "描述问题及期望的修改…".to_string()
                    } else {
                        format!("{text}│")
                    }),
            )
            .child(
                row()
                    .child(label("仅保存至本机 · 发送前可编辑", MUTED, 11.))
                    .child(grow())
                    .child(mono(
                        format!("{}/2000", self.inspector.note_ui.draft.chars().count()),
                        SUB,
                        11.,
                    )),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(label(e, RED, 12.).truncate())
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
                    .size(px(15.))
                    .px_0()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(LINE))
                    .when(!self.inspector.note_ui.excluded.contains(&n.id), |d| {
                        d.bg(rgb(0x47331a))
                            .border_color(rgb(0x80602c))
                            .child(icon("check", GOLD, 11.))
                    }),
            );
        } else {
            header = header.child(icon("check", GREEN, 13.));
        }
        header = header.child(
            self.button(("goto-note", id), Act::Note(Action::Locate(n.id)), cx)
                .h(px(22.))
                .px(px(3.))
                .flex_1()
                .min_w_0()
                .flex_shrink()
                .child(mono(n.path.clone(), SUB, 11.).flex_1().truncate())
                .child(mono(
                    format!("{}{}", if n.anchor.old { "−" } else { "+" }, n.anchor.line),
                    if n.anchor.old { RED } else { GREEN },
                    11.,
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
            .h(px(89.))
            .w_full()
            .px(px(12.))
            .py(px(4.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(header)
            .child(
                self.button(("body-note", id), Act::Note(Action::Edit(n.id)), cx)
                    .h(px(27.))
                    .w_full()
                    .px_0()
                    .child(
                        label(
                            n.body.replace('\n', " "),
                            if n.resolved { SUB } else { MAIN },
                            12.,
                        )
                        .truncate(),
                    ),
            )
            .child(
                row()
                    .gap(px(3.))
                    .child(label(status, if n.resolved { GREEN } else { MUTED }, 10.))
                    .child(grow())
                    .child(
                        self.button(("edit-note", id), Act::Note(Action::Edit(n.id)), cx)
                            .h(px(23.))
                            .px(px(6.))
                            .child(label("编辑", SUB, 11.)),
                    )
                    .child(
                        self.button(
                            ("resolve-note", id),
                            Act::Note(Action::Resolve(n.id, !n.resolved)),
                            cx,
                        )
                        .h(px(23.))
                        .px(px(6.))
                        .child(label(
                            if n.resolved { "重开" } else { "解决" },
                            if n.resolved { SUB } else { GREEN },
                            11.,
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
                    .h(px(34.))
                    .flex_shrink_0()
                    .px(px(7.))
                    .child(
                        self.button("show-notes", Act::Note(Action::Collapse), cx)
                            .px(px(6.))
                            .h(px(25.))
                            .child(icon(
                                if ui.collapsed { "right" } else { "down" },
                                MUTED,
                                12.,
                            ))
                            .child(label(format!("待解决  {open}"), GOLD, 12.)),
                    )
                    .child(grow())
                    .child(
                        self.button("note-history", Act::Note(Action::History), cx)
                            .h(px(25.))
                            .px(px(6.))
                            .child(label(
                                if ui.history {
                                    "仅待解决".to_owned()
                                } else {
                                    format!("全部批注  {}", self.inspector.notes.len())
                                },
                                SUB,
                                11.,
                            )),
                    ),
            );
        if !ui.collapsed && count > 0 {
            panel = panel.child(
                div()
                    .h(px((count.min(3) * 89) as f32))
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
                            .child(label(
                                format!("发送给 Agent 修复  ·  {selected}"),
                                GOLD,
                                12.,
                            )),
                    ),
                );
            }
        }
        panel
    }
}
