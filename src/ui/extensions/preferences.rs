use super::{Action, Page, *};
use crate::extensions::themes::NAV_ACCENT;

impl Workspace {
    pub(in crate::ui) fn extension_imports(&self, width: f32, cx: &Cx) -> Div {
        let full = px(width) >= Role::Body.width_for(56) + px(116.);
        let compact = px(width) < Role::Body.width_for(35) + px(68.);
        let path = self
            .plain_button("ext-path", Act::Extensions(Action::Import), cx)
            .debug_selector(|| "ext-path".into())
            .tooltip(layout::hint("输入路径".ui_text(), None))
            .h(px(33.))
            .border_1()
            .border_color(rgb(LINE))
            .child(icon("terminal", SUB, 15.))
            .when(full, |d| d.child(label("输入路径", MAIN, Role::Body)));
        let browse = self
            .plain_button("ext-import", Act::Extensions(Action::Browse), cx)
            .debug_selector(|| "ext-import".into())
            .tooltip(layout::hint(
                "选择 JSON 文件或社区目录，载入后再确认安装。".ui_text(),
                None,
            ))
            .h(px(33.))
            .bg(rgb(NAV_ACCENT))
            .hover(|d| d.opacity(0.86))
            .child(icon("plus", CANVAS, 15.))
            .when(!compact, |d| {
                d.child(label("导入本地扩展", CANVAS, Role::Emphasis))
            });
        row()
            .flex_none()
            .gap(px(8.))
            .child(layout::Sidebar::interactive(path, false))
            .child(browse)
    }

    pub(in crate::ui) fn extension_toolbar(&self, width: f32, cx: &Cx) -> Div {
        let state = &self.extensions;
        let stack = px(width) < Role::Body.width_for(58) + px(134.);
        let counts = px(width) >= Role::Body.width_for(32) + px(110.);
        let tab = |page, id: &'static str, title: &'static str, count: usize| {
            let active = page == state.page;
            let ink = if active { NAV_ACCENT } else { SUB };
            let button = self
                .plain_button(id, Act::Extensions(Action::Open(page)), cx)
                .debug_selector(|| id.into())
                .tooltip(layout::hint(title.ui_text(), None))
                .flex_shrink()
                .min_w_0()
                .justify_center()
                .h(px(29.).max(Role::Body.line_height() + px(4.)))
                .child(label(title, ink, Role::Emphasis).min_w_0().truncate())
                .when(counts, |d| {
                    d.child(
                        label(count.to_string(), ink, Role::Key)
                            .rounded(px(4.))
                            .px(px(5.))
                            .bg(Hsla::from(rgb(ink)).opacity(0.11)),
                    )
                });
            layout::Sidebar::interactive(button, active)
        };
        let tabs = row()
            .gap(px(3.))
            .p(px(3.))
            .rounded(px(9.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(BORDER))
            .child(tab(
                Page::Installed,
                "ext-installed",
                "已安装",
                state.settings.installed.len(),
            ))
            .child(tab(
                Page::Market,
                "ext-market",
                "插件市场",
                state.catalog.len(),
            ));
        let search = self.extension_search(cx);
        if stack {
            col()
                .w_full()
                .flex_none()
                .pt(px(12.))
                .gap(px(9.))
                .items_start()
                .child(tabs.max_w_full())
                .child(search.w_full())
        } else {
            row()
                .w_full()
                .flex_none()
                .pt(px(16.))
                .gap(px(14.))
                .justify_between()
                .child(tabs)
                .child(search.w(px((width * 0.36).min(320.))))
        }
    }

    pub(in crate::ui) fn extension_preferences(&self, width: f32, cx: &Cx) -> Div {
        let state = &self.extensions;
        let message = if state.working {
            Some("处理中…".ui_text())
        } else {
            state
                .import_notice
                .then(|| "已载入目录，尚未授权".ui_text())
        };
        col()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(px(12.))
            .when_some(message, |d, text| {
                d.child(
                    row()
                        .gap(px(8.))
                        .flex_none()
                        .child(icon("info", NAV_ACCENT, 15.))
                        .child(label(text, SUB, Role::Body).flex_1().whitespace_normal())
                        .when(!state.working, |d| {
                            d.child(self.nav_glyph(
                                "ext-dismiss",
                                "x",
                                Act::Extensions(Action::DismissNotice),
                                cx,
                            ))
                        }),
                )
            })
            .when_some(state.output.as_ref(), |d, output| {
                d.child(
                    deck_card()
                        .flex_none()
                        .p(px(12.))
                        .child(
                            row()
                                .justify_between()
                                .child(label("输出", MAIN, Role::Emphasis))
                                .child(self.nav_glyph(
                                    "ext-close-output",
                                    "x",
                                    Act::Extensions(Action::DismissOutput),
                                    cx,
                                )),
                        )
                        .child(
                            scrollbars::page_viewport(
                                div()
                                    .id("ext-output")
                                    .debug_selector(|| "ext-output".into())
                                    .rounded(px(7.))
                                    .p(px(10.))
                                    .bg(rgb(CODE))
                                    .child(deck_text(output.clone(), MAIN).typography(Role::Code)),
                                cx,
                            )
                            .flex_auto()
                            .max_h(px(185.)),
                        ),
                )
            })
            .child(self.extension_packages(width, cx))
    }
}
