//! The active directory stays pinned for the lifetime of the running engine.
use super::*;
use crate::{extensions::locale::diagnostic, store::location::Location};

#[derive(Default)]
pub(super) struct State {
    pub(super) location: Option<Location>,
    pub(super) review: Option<PathBuf>,
    pub(super) error: Option<String>,
    saving: bool,
    copied: bool,
}

impl State {
    pub(super) fn new() -> Self {
        Self {
            location: Location::configured().ok().flatten(),
            ..Default::default()
        }
    }

    pub(super) fn reset_review(&mut self) {
        self.review = None;
        self.copied = false;
    }
}

#[derive(Clone, Copy)]
pub(in crate::ui) enum Action {
    Browse,
    Confirm,
    Cancel,
    Undo,
    Copy,
}

fn storage(action: Action) -> Act {
    act(super::Action::Storage(action))
}

fn hint(text: &'static str) -> Div {
    label(text, SUB, Role::Hint).whitespace_normal()
}

fn path_row(id: &'static str, path: &Path) -> Div {
    row()
        .w_full()
        .min_w_0()
        .gap(px(9.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(7.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(SURFACE))
        .child(icon("folder", SUB, 16.))
        .child(
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_1()
                .min_w_0()
                .overflow_x_scroll()
                .child(label(path.to_string_lossy().into_owned(), MAIN, Role::Code)),
        )
}

impl Workspace {
    pub(in crate::ui) fn report_location_error(&mut self, error: anyhow::Error) {
        let title = "切换数据目录失败，仍使用原目录。请在通用设置中检查目标目录。".ui_text();
        let message = format!("{title} · {}", diagnostic(&error.to_string()));
        self.settings.storage.error = Some(message.clone());
        self.error = Some(message);
    }

    pub(in crate::ui) fn review_data_directory(&mut self, path: PathBuf) {
        if self.deck == Some(Deck::Settings) && self.settings.page == Page::General {
            let state = &mut self.settings.storage;
            if !state.saving && state.location.is_some() {
                state.review = Some(path);
                state.error = None;
                self.settings.general_scroll.scroll_to_bottom();
            }
        }
    }

    pub(super) fn storage_action(&mut self, action: Action, cx: &mut Cx) {
        if matches!(action, Action::Copy) {
            if let Some(dir) = self.settings_directory() {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    dir.to_string_lossy().into_owned(),
                ));
                self.settings.storage.copied = true;
            }
            return;
        }
        let state = &mut self.settings.storage;
        let Some(location) = state.location.clone().filter(|_| !state.saving) else {
            return;
        };
        let target = match action {
            Action::Browse => return self.choose_path(actions::PathTarget::DataDirectory, cx),
            Action::Cancel => {
                state.reset_review();
                state.error = None;
                return;
            }
            Action::Confirm if state.review.is_some() => state.review.clone(),
            Action::Undo if location.pending.is_some() => None,
            _ => return,
        };
        state.saving = true;
        let save = cx.background_spawn(async move { location.schedule(target.as_deref()) });
        cx.spawn(async move |this, cx| {
            let result = save.await;
            let _ = this.update(cx, |w, cx| {
                let state = &mut w.settings.storage;
                state.saving = false;
                match result {
                    Ok(location) => {
                        state.location = Some(location);
                        state.review = None;
                        state.error = None;
                    }
                    Err(err) => {
                        state.error = Some(format!(
                            "{} · {}",
                            "无法更改应用数据目录".ui_text(),
                            diagnostic(&err.to_string())
                        ));
                        w.settings.general_scroll.scroll_to_bottom();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn storage_settings(&self, group: Div, cx: &Cx) -> Div {
        let state = &self.settings.storage;
        let mut group = group.gap(px(10.)).child(section("应用数据目录"));
        let Some(path) = self.settings_directory() else {
            return group.child(hint("应用数据目录不可用"));
        };
        let copy = self
            .glyph(
                "data-copy",
                if state.copied { "check" } else { "copy" },
                storage(Action::Copy),
                cx,
            )
            .debug_selector(|| "data-copy".into())
            .tooltip(layout::hint("复制目录路径".ui_text(), None));
        group = group
            .child(hint(
                "设置、会话记录和独立账号保存在此处。新建工作树位于 worktrees 子目录。",
            ))
            .when(state.review.is_some(), |d| {
                d.child(label("当前目录", MAIN, Role::Body))
            })
            .child(path_row("data-current", path).child(copy));
        let mut buttons = row().w_full().gap(px(8.)).flex_wrap().child(
            self.pref_button(
                "data-open",
                "打开目录",
                act(super::Action::More(pages::Action::OpenFolder)),
                cx,
            )
            .debug_selector(|| "data-open".into()),
        );
        if let Some(location) = &state.location {
            if let Some(new) = &state.review {
                group = group
                    .child(label("新目录", MAIN, Role::Body))
                    .child(path_row("data-new", new))
                    .child(hint("选择一个私有空目录。下次启动时将复制应用数据并切换目录，原数据和已有工作树保留在原位。"));
                if !state.saving {
                    buttons = buttons
                        .child(
                            self.pref_button("data-cancel", "取消", storage(Action::Cancel), cx)
                                .debug_selector(|| "data-cancel".into()),
                        )
                        .child(
                            self.primary("data-confirm", "确认更改", storage(Action::Confirm), cx)
                                .debug_selector(|| "data-confirm".into()),
                        );
                }
            } else {
                if let Some(next) = &location.pending {
                    group = group
                        .child(label("下次启动时切换到", GOLD, Role::Body).whitespace_normal())
                        .child(path_row("data-pending", next));
                    if !state.saving {
                        buttons = buttons.child(
                            self.pref_button("data-undo", "撤销更改", storage(Action::Undo), cx)
                                .debug_selector(|| "data-undo".into()),
                        );
                    }
                }
                if !state.saving {
                    buttons = buttons.child(
                        self.pref_button("data-browse", "更改目录", storage(Action::Browse), cx)
                            .tooltip(layout::hint("请选择一个可写的空目录".ui_text(), None))
                            .debug_selector(|| "data-browse".into()),
                    );
                }
            }
        } else {
            group = group.child(hint(
                "已由 STARS_DATA_DIR 指定。移除此环境变量并重启后可更改目录。",
            ));
        }
        group
            .when_some(state.error.as_ref(), |d, err| {
                d.child(label(err.clone(), RED, Role::Hint).whitespace_normal())
            })
            .child(buttons)
    }
}
