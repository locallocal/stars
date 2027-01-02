//! Passive updates never use the pending request or scroll handle of a manual open.
use super::*;

enum Change {
    Removed,
    Replace(PreviewContents),
}

impl Workspace {
    fn readonly_preview(&self) -> Option<&Preview> {
        let p = self.inspector.preview.as_ref()?;
        (self.has_inspector()
            && !self.busy
            && !self.launcher.loading_project
            && self.dialog.active.is_none()
            && self.inspector.pending.is_none()
            && p.editor.is_none()
            && p.opening.is_none()
            && !p.has_selection()
            && !p.pointer.dragging())
        .then_some(p)
    }

    pub(in crate::ui) fn refresh_readonly_preview(&mut self, cx: &mut Cx) {
        if self.inspector.refreshing {
            return;
        }
        let (Some(project), Some(p)) = (&self.project, self.readonly_preview()) else {
            return;
        };
        let base = Arc::downgrade(project);
        let cache = Rc::downgrade(&p.syntax);
        let project = project.clone();
        let path = p.path.clone();
        let diff = p.diff;
        let unchanged = p.text_matcher();
        self.inspector.refreshing = true;
        let read = cx.background_spawn(async move {
            let root = &project.root;
            if root.canonicalize().ok().as_ref() != Some(root) {
                return None;
            }
            let listed = if diff {
                project.changes.iter().any(|change| change.path == path)
            } else {
                project.files.binary_search(&path).is_ok()
            };
            match crate::projects::preview(root, &path, diff) {
                Ok(text) if !unchanged(&text) => {
                    Some(Change::Replace(PreviewContents::parse(&text, diff)))
                }
                Err(_) if !listed && !project.truncated => Some(Change::Removed),
                _ => None,
            }
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |w, cx| {
                w.inspector.refreshing = false;
                let Some(change) = result else { return };
                let (Some(project), Some(p)) = (&w.project, w.readonly_preview()) else {
                    return;
                };
                // Reopening even the same path creates a different syntax cache.
                if !base.ptr_eq(&Arc::downgrade(project))
                    || !cache.ptr_eq(&Rc::downgrade(&p.syntax))
                {
                    return;
                }
                w.inspector.preview = match change {
                    Change::Removed => None,
                    Change::Replace(contents) => {
                        let next = contents.into_preview(p.path.clone());
                        next.highlight(cx);
                        Some(next)
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Update, Workspace};
    use crate::ui::tests::fixture;
    use gpui::TestAppContext;
    use std::{fs, path::Path, rc::Rc, sync::Arc};

    fn open(w: &mut Workspace, root: &Path, text: &str, diff: bool) {
        if w.root().as_deref() != Some(root) {
            let project = Arc::make_mut(w.project.as_mut().unwrap());
            project.root = root.to_owned();
            project.files = vec!["main.rs".into()];
        }
        w.inspector.pending = Some(("main.rs".into(), diff));
        assert!(w.inspector.accept_preview("main.rs".into(), diff, text));
    }

    #[gpui::test]
    fn passive_refresh_preserves_scroll_and_skips_unchanged_contents(cx: &mut TestAppContext) {
        let (view, cx, _commands) = fixture(cx);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let path = root.join("main.rs");
        fs::write(&path, "first\r\n").unwrap();
        let scroll = view.update(cx, |w, _| {
            open(w, &root, "first\n", false);
            w.inspector.preview_scroll.clone()
        });
        let mut check = || {
            cx.update(|win, app| {
                view.update(app, |w, cx| {
                    w.update(Update::CheckPreview(root.clone()), win, cx);
                })
            });
            cx.run_until_parked();
            view.read_with(cx, |w, _| {
                let p = w.inspector.preview.as_ref().unwrap();
                assert!(Rc::ptr_eq(&scroll.0, &w.inspector.preview_scroll.0));
                assert!(p.syntax.get().is_some());
                (p.full_text(), p.lines.clone())
            })
        };
        let (text, rows) = check();
        assert_eq!(text, "first\r\n");
        assert!(Arc::ptr_eq(&rows, &check().1));
        fs::write(path, "other\r\n").unwrap();
        assert_eq!(check().0, "other\r\n");
    }

    #[gpui::test]
    fn pending_check_cannot_replace_a_new_selection_editor_or_reopened_file(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, _commands) = fixture(cx);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::write(root.join("main.rs"), "external").unwrap();
        view.update(cx, |w, cx| {
            open(w, &root, "first", false);
            w.refresh_readonly_preview(cx);
            w.inspector.preview.as_mut().unwrap().select_all(false);
        });
        cx.run_until_parked();
        view.update(cx, |w, cx| {
            let p = w.inspector.preview.as_mut().unwrap();
            assert!(p.has_selection());
            assert_eq!(p.copy_text(), "first");
            p.clear_selection();
            w.refresh_readonly_preview(cx);
            open(w, &root, "reopened", false);
        });
        cx.run_until_parked();
        view.update(cx, |w, cx| {
            assert_eq!(
                w.inspector.preview.as_ref().unwrap().full_text(),
                "reopened"
            );
            w.refresh_readonly_preview(cx);
            let p = w.inspector.preview.as_mut().unwrap();
            p.start_edit(root, "reopened".into());
            p.replace_selection("local ", None).unwrap();
        });
        cx.run_until_parked();
        view.read_with(cx, |w, _| {
            let p = w.inspector.preview.as_ref().unwrap();
            assert!(p.dirty());
            assert_eq!(p.full_text(), "local reopened");
        });
    }

    #[gpui::test]
    fn diff_follows_edits_and_only_closes_after_a_complete_scan(cx: &mut TestAppContext) {
        let (view, cx, _commands) = fixture(cx);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        crate::projects::run(crate::projects::git(&root).args(["init", "-q"])).unwrap();
        let file = root.join("main.rs");
        fs::write(&file, "fn updated() {}\n").unwrap();
        view.update(cx, |w, _| open(w, &root, "@@ -1 +1 @@\n-old\n+new", true));
        view.update(cx, |w, cx| w.refresh_readonly_preview(cx));
        cx.run_until_parked();
        view.read_with(cx, |w, _| {
            let p = w.inspector.preview.as_ref().unwrap();
            assert!(p.full_text().contains("+fn updated() {}"));
            assert_eq!(p.diff_rows.as_ref().unwrap().unified.len(), p.lines.len());
        });
        fs::remove_file(file).unwrap();
        for truncated in [true, false] {
            let mut project = crate::projects::inspect(&root).unwrap();
            project.truncated = truncated;
            cx.update(|win, app| {
                view.update(app, |w, cx| {
                    w.update(Update::Project(Arc::new(project), false), win, cx);
                })
            });
            cx.run_until_parked();
            assert_eq!(
                view.read_with(cx, |w, _| w.inspector.preview.is_some()),
                truncated
            );
        }
    }
}
