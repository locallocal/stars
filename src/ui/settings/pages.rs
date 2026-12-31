//! Controls that project live workspace state. The engine remains responsible
//! for launcher discovery, live sessions and account or device mutations.
use super::*;
use crate::{
    terminal_settings::{CursorShape, parse_args},
    ui::{extensions as market, settings},
};

mod accounts;
mod licenses;
mod programs;
mod security;
mod terminal;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(in crate::ui) struct State {
    expanded: Option<&'static str>,
    show_data_path: bool,
    pending_revoke: Option<i64>,
    copied: bool,
    licenses: bool,
}

#[derive(Clone)]
pub(in crate::ui) enum Action {
    Cursor(CursorShape),
    CopySelection,
    ScrollOnInput,
    Scrollback,
    Expand(&'static str),
    DefaultAgent(&'static str),
    Arguments(&'static str),
    Extensions(market::Page),
    Import,
    Enable(String),
    ShowPath,
    NativeLogs,
    OpenFolder,
    ConfirmRevoke(Option<i64>),
    Revoke(i64),
    CopyVersion,
    Repository,
    Releases,
    Guide,
    Issues,
    Licenses,
    Dependency(&'static str),
}

fn more(action: Action) -> Act {
    Act::Settings(settings::Action::More(action))
}

fn body() -> Div {
    col().w_full().min_w_0().gap(px(16.))
}

fn hint(text: impl UiText) -> Div {
    label(text, SUB, 12.)
        .line_height(px(settings::ui_size(19.)))
        .whitespace_normal()
        .min_w_0()
}

fn card() -> Div {
    col()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .rounded(px(10.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .overflow_hidden()
}

fn item() -> Div {
    row()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .gap(px(10.))
        .px(px(14.))
        .py(px(12.))
}

fn divider() -> Div {
    div().h(px(1.)).mx(px(14.)).flex_shrink_0().bg(rgb(BORDER))
}

fn heading(title: &'static str) -> Div {
    row()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .child(section(title))
        .child(grow())
}

fn detail(title: impl Into<SharedString>, caption: impl Into<SharedString>) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap(px(4.))
        .child(
            label(title, MAIN, 13.)
                .font_weight(FontWeight::MEDIUM)
                .truncate(),
        )
        .child(label(caption, SUB, 11.).truncate())
}

fn version() -> String {
    format!(
        "Stars {} · {} · {}",
        env!("CARGO_PKG_VERSION"),
        match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            "linux" => "Linux",
            other => other,
        },
        std::env::consts::ARCH,
    )
}

impl Workspace {
    fn settings_directory(&self) -> Option<&std::path::Path> {
        self.settings.path.as_deref()?.parent()
    }

    pub(super) fn extra_page(&self, page: Page, width: f32, cx: &Cx) -> Div {
        match page {
            Page::Terminal => self.terminal_preferences(width, cx),
            Page::Agents => self.agent_preferences(width, cx),
            Page::Accounts => self.account_preferences(width, cx),
            Page::Extensions => self.extension_preferences(width, cx),
            Page::Privacy => self.privacy_preferences(width, cx),
            Page::About => self.about_preferences(width, cx),
            _ => body(),
        }
    }

    pub(super) fn more_action(&mut self, action: Action, window: &mut Window, cx: &mut Cx) {
        use self::Action::*;
        match action {
            Cursor(shape) => self.change_prefs(cx, |p| p.terminal.cursor = shape),
            CopySelection => self.change_prefs(cx, |p| {
                p.terminal.copy_on_select = !p.terminal.copy_on_select
            }),
            ScrollOnInput => self.change_prefs(cx, |p| {
                p.terminal.scroll_on_input = !p.terminal.scroll_on_input
            }),
            Scrollback => {
                let size = self.settings.prefs.terminal.scrollback_mb.to_string();
                self.field(
                    &"滚动缓冲区（0–256 MB）".ui_text(),
                    &size,
                    Field::Settings(Scrollback),
                );
            }
            Expand(id) => {
                let selected = &mut self.settings.pages.expanded;
                *selected = (*selected != Some(id)).then_some(id);
            }
            DefaultAgent(id) => {
                if crate::agents::is_agent(id) && self.launcher.available.contains(&id) {
                    self.change_prefs(cx, |p| p.default_agent = id.to_owned());
                }
            }
            Arguments(id) => {
                let args = self
                    .settings
                    .prefs
                    .terminal
                    .agent_args
                    .get(id)
                    .and_then(|args| serde_json::to_string(args).ok())
                    .unwrap_or_default();
                self.field(
                    &format!(
                        "{} · {}",
                        preset(id).name,
                        "启动参数（JSON 数组）".ui_text()
                    ),
                    &args,
                    Field::Settings(Arguments(id)),
                );
            }
            Extensions(page) => self.open_extension_settings(page, window, cx),
            Import => {
                self.open_extension_settings(market::Page::Market, window, cx);
                self.extensions_action(market::Action::Browse, cx);
            }
            Enable(id) => {
                self.open_extension_settings(market::Page::Installed, window, cx);
                self.extensions_action(market::Action::Install(id), cx);
            }
            NativeLogs => {
                self.change_prefs(cx, |p| p.terminal.native_logs = !p.terminal.native_logs)
            }
            ShowPath => self.settings.pages.show_data_path = !self.settings.pages.show_data_path,
            OpenFolder => {
                if let Some(path) = self.settings_directory() {
                    cx.open_with_system(path);
                }
            }
            ConfirmRevoke(id) => self.settings.pages.pending_revoke = id,
            Revoke(id) => {
                if self.settings.pages.pending_revoke.take() == Some(id)
                    && self.remote.devices.iter().any(|(key, _)| *key == id)
                {
                    self.send(Cmd::Remote(crate::remote::Request::Revoke(id)));
                }
            }
            CopyVersion => {
                cx.write_to_clipboard(ClipboardItem::new_string(version()));
                self.settings.pages.copied = true;
            }
            Repository => cx.open_url("https://github.com/locallocal/stars"),
            Releases => cx.open_url("https://github.com/locallocal/stars/releases"),
            Guide => cx.open_url("https://github.com/locallocal/stars/blob/main/docs/workspace.md"),
            Issues => cx.open_url("https://github.com/locallocal/stars/issues"),
            Licenses => self.settings.pages.licenses = !self.settings.pages.licenses,
            Dependency(url) => cx.open_url(url),
        }
        cx.notify();
    }

    fn open_extension_settings(&mut self, page: market::Page, win: &mut Window, cx: &mut Cx) {
        self.extensions_action(market::Action::Page(page), cx);
        self.apply(Act::Deck(Some(Deck::Extensions)), win, cx);
    }

    pub(in crate::ui) fn settings_field(&mut self, action: Action, value: String, cx: &mut Cx) {
        match action {
            Action::Scrollback => {
                let Ok(size @ 0..=256) = value.trim().parse::<u16>() else {
                    self.field(
                        &"请输入 0–256 之间的整数（MB）".ui_text(),
                        &value,
                        Field::Settings(action),
                    );
                    cx.notify();
                    return;
                };
                self.change_prefs(cx, |p| p.terminal.scrollback_mb = size);
            }
            Action::Arguments(id) if crate::agents::is_agent(id) => match parse_args(&value) {
                Ok(args) => self.change_prefs(cx, |p| {
                    if args.is_empty() {
                        p.terminal.agent_args.remove(id);
                    } else {
                        p.terminal.agent_args.insert(id.to_owned(), args);
                    }
                }),
                Err(error) => {
                    self.field(
                        &"检查启动参数 · JSON 字符串数组".ui_text(),
                        &value,
                        Field::Settings(action),
                    );
                    self.error = Some(crate::redaction::redact(&error.to_string()));
                }
            },
            _ => (),
        }
        cx.notify();
    }

    fn about_preferences(&self, width: f32, cx: &Cx) -> Div {
        let hero = item()
            .py(px(20.))
            .gap(px(14.))
            .child(
                row()
                    .justify_center()
                    .size(px(48.))
                    .flex_shrink_0()
                    .rounded(px(12.))
                    .bg(rgb(CANVAS))
                    .child(icon("logo", GOLD, 30.)),
            )
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(3.))
                    .child(label("Stars", MAIN, 21.).font_weight(FontWeight::SEMIBOLD))
                    .child(mono(version(), SUB, 11.).truncate()),
            );
        let copy = self.pref_button(
            "prefs-version",
            if self.settings.pages.copied {
                "已复制"
            } else {
                "复制版本信息"
            },
            more(Action::CopyVersion),
            cx,
        );
        let intro = if width >= 440. {
            card().child(hero.child(copy))
        } else {
            card().child(hero).child(item().pt_0().child(copy))
        };
        let mut links = card();
        for (index, (title, info, action)) in [
            (
                "版本更新",
                "在 GitHub Releases 查看发布说明",
                Action::Releases,
            ),
            ("工作台指南", "会话、快捷键和命令行用法", Action::Guide),
            (
                "项目仓库",
                "github.com/locallocal/stars",
                Action::Repository,
            ),
            (
                "反馈问题",
                "在 GitHub Issues 提交或查看反馈",
                Action::Issues,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                links = links.child(divider());
            }
            links = links.child(
                item().child(detail(title, info)).child(
                    self.pref_button(("prefs-link", index), "打开", more(action), cx)
                        .child(icon("open", SUB, 12.)),
                ),
            );
        }
        body()
            .child(intro)
            .child(section("帮助与资源"))
            .child(links)
            .child(self.dependency_licenses(cx))
            .child(hint("界面基于 GPUI，终端由 Ghostty VT 驱动。"))
    }
}
