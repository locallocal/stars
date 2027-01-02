//! The current project form shares the modal IME and text editing path.
//! The inactive editor keeps its cursor, selection and horizontal offset.
use super::*;
use crate::extensions::themes::NAV_ACCENT;

#[derive(Default)]
pub(super) struct ProjectEditor {
    other: chat::Editor,
    scroll: ScrollHandle,
    describing: bool,
    logo: Option<Arc<[u8]>>,
    preview: Option<Arc<Image>>,
    pending: Option<Task<()>>,
    error: Option<&'static str>,
}

impl ProjectEditor {
    pub(super) fn new(project: Option<&ProjectDetails>, preview: Option<Arc<Image>>) -> Self {
        let mut editor = Self {
            preview,
            ..Default::default()
        };
        if let Some(project) = project {
            editor.other.insert(&project.description);
            editor.logo = project.logo.clone();
        }
        editor
    }

    fn field<'a>(&'a self, active: &'a chat::Editor, description: bool) -> &'a chat::Editor {
        if description == self.describing {
            active
        } else {
            &self.other
        }
    }

    pub(super) fn details(&self, active: &chat::Editor) -> Option<ProjectDetails> {
        if self.pending.is_some() {
            return None;
        }
        Some(ProjectDetails {
            name: self.field(active, false).text.trim().to_owned(),
            description: self.field(active, true).text.trim().to_owned(),
            logo: self.logo.clone(),
        })
    }

    fn set_logo(&mut self, logo: Option<Vec<u8>>) {
        self.pending = None;
        self.error = None;
        self.preview = logo.as_deref().map(thumbnail::image);
        self.logo = logo.map(Arc::from);
    }
}

impl State {
    // Image construction hashes every byte. Reuse previews when unrelated
    // sessions cause the project catalog to be refreshed.
    pub(super) fn sync_logos(&mut self, next: &Catalog) {
        let mut old = std::mem::take(&mut self.logos);
        for (path, project) in &next.projects {
            if let Some(bytes) = &project.details.logo {
                let image = old
                    .remove(&project.id)
                    .filter(|_| {
                        self.catalog
                            .projects
                            .get(path)
                            .is_some_and(|p| p.details.logo.as_ref() == Some(bytes))
                    })
                    .unwrap_or_else(|| thumbnail::image(bytes));
                self.logos.insert(project.id, image);
            }
        }
    }

    pub(in crate::ui) fn project_logo(&self, path: &Path) -> Option<&Arc<Image>> {
        self.catalog
            .projects
            .get(path)
            .and_then(|p| self.logos.get(&p.id))
    }

    pub(in crate::ui) fn project_icon(&self, path: &Path, size: f32, fallback: Svg) -> AnyElement {
        if let Some(image) = self.project_logo(path) {
            logo(image, size).into_any_element()
        } else {
            fallback.into_any_element()
        }
    }
}

fn logo(image: &Arc<Image>, size: f32) -> impl IntoElement + use<> {
    img(image.clone())
        .object_fit(ObjectFit::Contain)
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.22))
        .with_fallback(move || icon("folder", NAV_ACCENT, size).into_any_element())
}

impl Workspace {
    pub(super) fn change_project_logo(&mut self, reset: bool, cx: &mut Cx) {
        if !matches!(self.dialog.active, Some(Dialog::Space(ref f)) if f.project()) {
            return;
        }
        let editor = &mut self.workspace.project_editor;
        if reset {
            editor.set_logo(None);
        } else if editor.pending.is_none() {
            editor.error = None;
            editor.pending = Some(thumbnail::pick(
                thumbnail::Purpose::ProjectLogo,
                cx,
                |w, result| {
                    let draft = &mut w.workspace.project_editor;
                    draft.pending = None;
                    match result {
                        Some(Ok(bytes)) => draft.set_logo(Some(bytes)),
                        Some(Err(error)) => draft.error = Some(error),
                        None => (),
                    }
                },
            ));
        }
    }

    pub(in crate::ui) fn toggle_project_field(&mut self) {
        let editor = &mut self.workspace.project_editor;
        std::mem::swap(&mut self.dialog.form, &mut editor.other);
        editor.describing = !editor.describing;
        self.marked.clear();
        self.caret.restart();
    }

    pub(in crate::ui) fn project_fields(&self, form: &Form, cx: &Cx) -> Div {
        let scroll = &self.workspace.project_editor.scroll;
        let mut fields = col()
            .id("project-fields")
            .min_h_0()
            .gap(px(12.))
            .track_scroll(scroll)
            .overflow_y_scroll()
            .child(self.project_metadata_fields(cx));
        if let Form::Add(root) = form {
            fields = fields.child(self.project_setup(root, cx));
        }
        col().relative().min_h_0().child(fields).child(
            scrollbars::scrollbar_layer(scroll.clone(), cx)
                .top_0()
                .right(-scrollbars::TRACK)
                .w(scrollbars::TRACK)
                .h_full()
                .overflow_hidden(),
        )
    }

    fn project_metadata_fields(&self, cx: &Cx) -> Div {
        let editor = &self.workspace.project_editor;
        let title = if editor.pending.is_some() {
            "读取中…"
        } else {
            "选择图片"
        };
        let preview = row()
            .size(px(40.))
            .flex_none()
            .justify_center()
            .rounded(px(8.))
            .bg(rgb(CODE))
            .debug_selector(|| "project-logo-preview".into())
            .child(match editor.preview.as_ref() {
                Some(image) => logo(image, 40.).into_any_element(),
                None => icon("folder", NAV_ACCENT, 24.).into_any_element(),
            });
        let mut body = col()
            .flex_none()
            .gap(px(10.))
            .child(
                row()
                    .gap(px(9.))
                    .child(preview)
                    .child(fitted_label("项目图标", SUB, Role::Body))
                    .child(
                        self.button("project-logo-import", act(Action::ChooseLogo), cx)
                            .debug_selector(|| "project-logo-import".into())
                            .child(label(title, NAV_ACCENT, Role::Body))
                            .tooltip(layout::hint(thumbnail::IMAGE_HINT.ui_text(), None)),
                    )
                    .when(editor.logo.is_some(), |d| {
                        d.child(
                            self.glyph("project-logo-reset", "x", act(Action::ResetLogo), cx)
                                .debug_selector(|| "project-logo-reset".into())
                                .tooltip(layout::hint("恢复默认".ui_text(), None)),
                        )
                    }),
            )
            .when_some(editor.error, |d, error| {
                d.child(label(error, RED, Role::Hint).whitespace_normal())
            });
        for (description, key, caption, placeholder) in [
            (false, "project-name", "项目名称", "名称"),
            (
                true,
                "project-description",
                "项目描述",
                "简单介绍这个项目（选填）",
            ),
        ] {
            let focused = editor.describing == description;
            let (line, hit) = editor.field(&self.dialog.form, description).single_line(
                focused.then_some(self.marked.as_str()),
                placeholder.ui_text(),
                Some(editor.scroll.clone()),
            );
            let input = row()
                .debug_selector(move || key.into())
                .h(px(39.))
                .w_full()
                .flex_none()
                .bg(rgb(CODE))
                .rounded(px(7.))
                .border_1()
                .border_color(rgb(if focused { NAV_ACCENT } else { LINE }))
                .px(px(10.))
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                        w.focus.focus(win);
                        if w.workspace.project_editor.describing != description {
                            w.toggle_project_field();
                        }
                        w.marked.clear();
                        w.caret.restart();
                        w.dialog.form.click_at(hit(e.position.x), e.click_count);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(line);
            body = body.child(
                col()
                    .gap(px(5.))
                    .child(label(caption, MAIN, Role::Emphasis))
                    .child(input),
            );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Change, Cmd, Form, Path, ProjectDetails, form, thumbnail};
    use crate::store::Store;
    use crate::ui::tests::{act as apply, fixture};
    use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    fn short_add_form_keeps_its_actions_visible(cx: &mut TestAppContext) {
        let (view, cx, _) = fixture(cx);
        cx.simulate_resize(size(px(760.), px(520.)));
        apply(&view, cx, form(Form::Add("/one/stars".into())));
        let submit = cx.debug_bounds("space-submit").unwrap();
        assert!(submit.bottom() < px(520.), "{submit:?}");
        let scroll = view.read_with(cx, |w, _| w.workspace.project_editor.scroll.clone());
        assert!(scroll.max_offset().height > px(0.), "{:?}", scroll.bounds());
        cx.simulate_resize(size(px(1300.), px(860.)));
        cx.run_until_parked();
        assert_eq!(scroll.max_offset().height, px(0.));
    }

    #[gpui::test]
    fn project_logo_and_description_survive_reopening_and_reset(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        cx.simulate_resize(size(px(1200.), px(780.)));
        let db = Store::memory().unwrap();
        let root = Path::new("/test");
        db.visit(root).unwrap();
        let open = || form(Form::EditProject(root.into()));
        let reload = |cx: &mut VisualTestContext| {
            view.update(cx, |w, cx| {
                w.sync_workspace(db.catalog().unwrap(), cx);
                cx.notify();
            });
            cx.run_until_parked();
        };
        let submit = |cx: &mut VisualTestContext| {
            cx.simulate_keystrokes("enter");
            let change = rx
                .try_iter()
                .find_map(|cmd| match cmd {
                    Cmd::Workspace(c @ Change::EditProject(..)) => Some(c),
                    _ => None,
                })
                .expect("project metadata change");
            db.change_workspace(change).unwrap();
            reload(cx);
        };
        reload(cx);
        apply(&view, cx, open());
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("新名称");
        let desc = cx.debug_bounds("project-description").unwrap();
        cx.simulate_click(desc.center(), Modifiers::none());
        cx.simulate_input("第一行说明");
        // The GPUI test platform has no file chooser. Use its actual import
        // pipeline and drop the source file before submitting the form.
        let file = tempfile::NamedTempFile::new().unwrap();
        ::image::DynamicImage::new_rgb8(64, 96)
            .save_with_format(file.path(), ::image::ImageFormat::Png)
            .unwrap();
        let bytes = thumbnail::import(file.path(), thumbnail::Purpose::ProjectLogo).unwrap();
        let image = ::image::load_from_memory(&bytes).unwrap();
        assert!(image.height() > image.width());
        drop(file);
        view.update(cx, |w, cx| {
            w.workspace.project_editor.set_logo(Some(bytes.clone()));
            cx.notify();
        });
        submit(cx);
        let saved = db.catalog().unwrap();
        let details = &saved.projects[root].details;
        assert_eq!(details.name, "新名称");
        assert_eq!(details.description, "第一行说明");
        assert_eq!(details.logo.as_deref(), Some(bytes.as_slice()));
        let first = view.read_with(cx, |w, _| w.workspace.project_logo(root).unwrap().clone());
        reload(cx);
        assert!(view.read_with(cx, |w, _| Arc::ptr_eq(
            &first,
            w.workspace.project_logo(root).unwrap()
        )));
        apply(&view, cx, open());
        cx.simulate_keystrokes("tab");
        assert_eq!(
            view.read_with(cx, |w, _| w.dialog.form.text.clone()),
            "第一行说明"
        );
        cx.simulate_keystrokes("secondary-a backspace");
        let reset = cx.debug_bounds("project-logo-reset").unwrap();
        cx.simulate_click(reset.center(), Modifiers::none());
        submit(cx);
        assert_eq!(
            db.catalog().unwrap().projects[root].details,
            ProjectDetails {
                name: "新名称".into(),
                ..Default::default()
            }
        );
        assert!(view.read_with(cx, |w, _| w.workspace.project_logo(root).is_none()));
    }
}
