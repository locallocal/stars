//! Editing is opt-in. Files are checked on the worker before the first edit
//! and again immediately before an explicit save.
use super::*;
use crate::projects;

#[derive(Clone, Copy)]
pub(in crate::ui) enum FileAction {
    Edit,
    Save,
    SaveAndClose,
    Cancel,
    Discard,
    DiscardAndQuit,
    AddContext,
}

impl Preview {
    pub(in crate::ui) fn cancel_open(&mut self) {
        self.opening = None;
    }
    pub(in crate::ui) fn dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.dirty || e.saving)
    }

    fn draft_key(&self) -> Option<(PathBuf, String)> {
        Some((self.editor.as_ref()?.root.clone(), self.path.clone()))
    }

    fn absolute_path(&self) -> Option<PathBuf> {
        Some(self.editor.as_ref()?.root.join(&self.path))
    }

    fn reparse(&mut self, cx: &mut Cx) {
        self.pointer.invalidate_width();
        // Superseded edits release the weak cache. Don't queue a complete
        // syntax parse or keep a strong reference to the rows per keystroke.
        let cache = Rc::downgrade(&self.syntax);
        let lines = Arc::downgrade(&self.lines);
        let path = self.path.clone();
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(140));
        cx.spawn(async move |this, cx| {
            timer.await;
            let (Some(cache), Some(lines)) = (cache.upgrade(), lines.upgrade()) else {
                return;
            };
            let syntax = cx
                .background_spawn(async move { syntax::Syntax::parse(&path, &lines, None) })
                .await;
            let _ = cache.set(syntax);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

impl State {
    // A project or agent switch can also come from an asynchronous engine
    // event. Keep nested projects' relative paths and selection context separate.
    pub(in crate::ui) fn park_preview(&mut self) {
        if let Some(mut p) = self.preview.take()
            && p.dirty()
            && let Some(path) = p.draft_key()
        {
            p.end_drag();
            self.drafts.insert(path, (p, self.preview_scroll.clone()));
        }
        self.pending = None;
    }

    pub(in crate::ui) fn restore_draft(&mut self, root: &Path, path: &str) -> bool {
        let key = (root.to_owned(), path.to_owned());
        if self
            .preview
            .as_ref()
            .is_some_and(|p| p.dirty() && p.draft_key().as_ref() == Some(&key))
        {
            self.pending = None;
            return true;
        }
        if let Some((preview, scroll)) = self.drafts.remove(&key) {
            self.park_preview();
            self.preview = Some(preview);
            self.preview_scroll = scroll;
            return true;
        }
        false
    }

    pub(in crate::ui) fn unsaved_paths(&self) -> Vec<PathBuf> {
        self.drafts
            .keys()
            .map(|(root, path)| root.join(path))
            .chain(
                self.preview
                    .as_ref()
                    .filter(|p| p.dirty())
                    .and_then(Preview::absolute_path),
            )
            .collect()
    }

    pub(in crate::ui) fn saving(&self) -> bool {
        self.preview
            .iter()
            .chain(self.drafts.values().map(|(p, _)| p))
            .any(|p| p.editor.as_ref().is_some_and(|e| e.saving))
    }
}

fn error_message(error: anyhow::Error) -> String {
    let msg = error.to_string();
    crate::extensions::locale::translate(&msg).unwrap_or(msg)
}

impl Workspace {
    pub(in crate::ui) fn editing_file(&self) -> bool {
        self.dialog.active.is_none()
            && self.on_workspace()
            && self
                .inspector
                .preview
                .as_ref()
                .is_some_and(|p| p.editor.is_some())
    }

    pub(in crate::ui) fn file_action(&mut self, action: FileAction, cx: &mut Cx) {
        match action {
            FileAction::Edit => self.begin_edit(cx),
            FileAction::Save => self.save_file(false, cx),
            FileAction::SaveAndClose | FileAction::Discard => {
                let same_file = matches!(&self.dialog.active, Some(Dialog::FileChanges(Some(path)))
                    if self.inspector.preview.as_ref().and_then(Preview::absolute_path).as_ref() == Some(path));
                self.dismiss_dialog();
                if same_file {
                    if matches!(action, FileAction::SaveAndClose) {
                        self.save_file(true, cx);
                    } else {
                        self.inspector.preview = None;
                        self.inspector.pending = None;
                    }
                }
            }
            FileAction::AddContext => self.add_selection_to_draft(),
            FileAction::Cancel => {
                if let Some(p) = self.inspector.preview.as_ref().filter(|p| p.dirty()) {
                    if p.editor.as_ref().is_some_and(|e| e.saving) {
                        self.error = Some("正在保存文件，请稍候".ui_text().to_string());
                    } else {
                        self.open_dialog(Dialog::FileChanges(p.absolute_path()), cx);
                    }
                } else {
                    self.inspector.park_preview();
                    self.marked.clear();
                }
            }
            FileAction::DiscardAndQuit => {
                self.dismiss_dialog();
                self.check_close(None, cx);
            }
        }
    }

    fn begin_edit(&mut self, cx: &mut Cx) {
        let Some(root) = self.root() else { return };
        let Some(p) = self
            .inspector
            .preview
            .as_mut()
            .filter(|p| !p.diff && p.editor.is_none() && p.opening.is_none())
        else {
            return;
        };
        self.inspector.pending = None;
        let token = Rc::new(());
        p.opening = Some(token.clone());
        let file = p.path.clone();
        let read = cx.background_spawn(async move {
            let result = projects::editable_text(&root, &file);
            (root, result)
        });
        cx.spawn(async move |this, cx| {
            let (root, result) = read.await;
            let _ = this.update(cx, |w, cx| {
                if w.root().as_ref() != Some(&root) {
                    return;
                }
                let Some(p) = w
                    .inspector
                    .preview
                    .as_mut()
                    .filter(|p| p.opening.as_ref().is_some_and(|id| Rc::ptr_eq(id, &token)))
                else {
                    return;
                };
                p.opening = None;
                match result {
                    Ok(original) if original == p.full_text() => {
                        let bom = original.starts_with('\u{feff}');
                        p.start_edit(root, original);
                        if bom {
                            p.syntax = Default::default();
                            p.reparse(cx);
                        }
                        w.reveal_edit_cursor(cx);
                    }
                    Ok(_) => w.error = Some("文件已在外部更改，请重新打开".ui_text().to_string()),
                    Err(e) => w.error = Some(error_message(e)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_file(&mut self, close: bool, cx: &mut Cx) {
        let Some(p) = self.inspector.preview.as_mut().filter(|p| p.dirty()) else {
            return;
        };
        let replacement = p.save_contents();
        let Some(e) = p.editor.as_mut().filter(|e| !e.saving) else {
            return;
        };
        e.saving = true;
        let root = e.root.clone();
        let path = p.path.clone();
        let key = (root.clone(), path.clone());
        let original = e.original.clone();
        let save = cx.background_spawn(async move {
            let saved = projects::save_text(&root, &path, &original, &replacement);
            (root, saved.map(|_| replacement))
        });
        cx.spawn(async move |this, cx| {
            let (root, result) = save.await;
            let _ = this.update(cx, |w, cx| {
                let active = w
                    .inspector
                    .preview
                    .as_mut()
                    .filter(|p| p.draft_key().as_ref() == Some(&key));
                let current = active.is_some();
                let Some(preview) =
                    active.or_else(|| w.inspector.drafts.get_mut(&key).map(|(p, _)| p))
                else {
                    return;
                };
                let contents = preview.save_contents();
                let Some(e) = preview.editor.as_mut() else {
                    return;
                };
                e.saving = false;
                e.dirty = contents != e.original.as_ref();
                match result {
                    Ok(text) => {
                        // Input can continue while sync_all is running. Only mark
                        // the exact version that was written as clean.
                        e.dirty = contents != text;
                        e.original = text.into();
                        if !e.dirty {
                            if !current {
                                w.inspector.drafts.remove(&key);
                            } else if close {
                                w.inspector.park_preview();
                            }
                        }
                        if w.root().as_ref() == Some(&root) {
                            w.send(Cmd::FileSaved(root));
                        }
                    }
                    Err(err) => {
                        if !e.dirty && !current {
                            w.inspector.drafts.remove(&key);
                        }
                        w.error = Some(error_message(err));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::ui) fn insert_source(&mut self, text: &str, delete: Option<bool>, cx: &mut Cx) {
        let Some(p) = &mut self.inspector.preview else {
            return;
        };
        match p.replace_selection(text, delete) {
            Ok(true) => {
                self.error = None;
                p.reparse(cx);
            }
            Ok(false) => (),
            Err(e) => self.error = Some(e.ui_text().to_string()),
        }
        self.reveal_edit_cursor(cx);
    }

    pub(in crate::ui) fn source_key(
        &mut self,
        key: &str,
        cmd: bool,
        shift: bool,
        cx: &mut Cx,
    ) -> bool {
        if !self.editing_file() {
            return false;
        }
        let Some(p) = &mut self.inspector.preview else {
            return false;
        };
        match key {
            "s" if cmd => self.save_file(false, cx),
            "z" | "y" if cmd => {
                if p.undo_edit(shift || key == "y") {
                    p.reparse(cx);
                }
                self.reveal_edit_cursor(cx);
            }
            "v" if cmd => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.insert_source(&text, None, cx);
                }
            }
            "x" if cmd => {
                if p.has_selection() {
                    cx.write_to_clipboard(ClipboardItem::new_string(p.copy_text()));
                    self.insert_source("", None, cx);
                }
            }
            "escape" if p.has_selection() => {
                p.move_cursor("right", false, false, 1);
                self.reveal_edit_cursor(cx);
            }
            "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown" => {
                let h = self
                    .inspector
                    .preview_scroll
                    .0
                    .borrow()
                    .base_handle
                    .bounds()
                    .size
                    .height;
                p.move_cursor(key, shift, cmd, (h / preview::source_row_height()) as usize);
                self.reveal_edit_cursor(cx);
            }
            "enter" => self.insert_source("\n", None, cx),
            "tab" => self.insert_source("\t", None, cx),
            "backspace" | "delete" => self.insert_source("", Some(key == "delete"), cx),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests;
