use super::*;

pub(super) fn section(title: &'static str) -> Div {
    label(title, MAIN, Role::Heading)
}
pub(super) fn setting_row(title: &'static str, description: impl Into<SharedString>) -> Div {
    let description = description.into();
    row()
        .w_full()
        .flex_shrink_0()
        .min_h(px(48.))
        .py(px(7.))
        .gap(px(12.))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(label(title, MAIN, Role::Body).whitespace_normal())
                .when(!description.is_empty(), |d| {
                    d.child(label(description, SUB, Role::Hint).whitespace_normal())
                }),
        )
}
impl Workspace {
    pub(super) fn pref_button(
        &self,
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        action: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.pref_control(id, action, cx)
            .child(label(title, MAIN, Role::Body))
    }

    pub(super) fn pref_control(
        &self,
        id: impl Into<ElementId>,
        action: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.button(id, action, cx)
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(6.))
            .px(px(12.))
            .h(px(32.))
            .justify_center()
    }
    pub(super) fn pref_switch(
        &self,
        id: impl Into<ElementId>,
        value: bool,
        action: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .cursor_pointer()
            .flex_shrink_0()
            .hover(|d| d.opacity(0.84))
            .on_click(cx.listener(move |w, _, window, cx| {
                cx.stop_propagation();
                w.apply(action.clone(), window, cx);
            }))
            .w(px(41.))
            .h(px(22.))
            .rounded_full()
            .px(px(3.))
            .bg(rgb(if value { GOLD } else { LINE }))
            .when(value, |d| d.justify_end())
            .child(div().size(px(16.)).rounded_full().bg(gpui::white()))
    }
    fn settings_sidebar(&self, width: f32, height: f32, cx: &Cx) -> Div {
        let compact = px(width) < (Role::Body.width_for(18) + px(60.)).max(px(200.));
        let top = if cfg!(target_os = "macos") { 38. } else { 10. };
        let state = &self.settings;
        let searching = state.searching;
        let mut nav = col()
            .id("settings-nav")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(3.));
        for page in Page::ALL {
            let (text, symbol, _) = page.info();
            let on = state.page == page && state.query.is_empty();
            if page == Page::About {
                nav = nav.child(div().h(px(1.)).my(px(10.)).bg(rgb(BORDER)).flex_shrink_0());
            }
            nav = nav.child(
                self.button(
                    ("settings-page", page as usize),
                    act(Action::Open(page)),
                    cx,
                )
                .h_auto()
                .min_h(px(if height < 620. { 31. } else { 38. }))
                .py(px(4.))
                .px(px(if compact { 8. } else { 14. }))
                .gap(px(if compact { 6. } else { 12. }))
                .when(on, |d| {
                    d.bg(gpui::rgba(if themes::is_light() {
                        0xf5a62332
                    } else {
                        0xf5a62324
                    }))
                })
                .child(icon(symbol, if on { GOLD } else { SUB }, 17.))
                .child(
                    label(
                        text,
                        if on { GOLD } else { MAIN },
                        if on { Role::Emphasis } else { Role::Body },
                    )
                    .min_w_0()
                    .flex_1()
                    .whitespace_normal(),
                ),
            );
        }
        col()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(BORDER))
            .px(px(if compact { 10. } else { 14. }))
            .gap(px(16.))
            .child(
                row()
                    .window_control_area(WindowControlArea::Drag)
                    .pt(px(top))
                    .h(px(top + 40.))
                    .flex_shrink_0()
                    .gap(px(10.))
                    .pl(px(7.))
                    .child(icon("logo", GOLD, 27.))
                    .child(label("Stars", MAIN, Role::Page))
                    .when(!compact, |d| {
                        d.child(div().w(px(1.)).h(px(16.)).mx(px(3.)).bg(rgb(LINE)))
                            .child(label("设置", SUB, Role::Body).truncate())
                    }),
            )
            .child(
                self.button("settings-search", act(Action::Search), cx)
                    .w_full()
                    .h(px(34.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(if searching { GOLD } else { LINE }))
                    .bg(rgb(SURFACE))
                    .child(icon("search", SUB, 15.))
                    .child(if !searching && state.query.is_empty() {
                        label(if compact { "搜索" } else { "搜索设置" }, MUTED, Role::Body)
                            .truncate()
                    } else {
                        label(
                            format!(
                                "{}{}{}",
                                state.query,
                                if searching { &self.marked } else { "" },
                                if searching { "│" } else { "" }
                            ),
                            MAIN,
                            Role::Body,
                        )
                        .truncate()
                    }),
            )
            .child(nav)
            .child(
                self.button("settings-back", act(Action::Back), cx)
                    .w_full()
                    .h(px(36.))
                    .mb(px(13.))
                    .child(icon("back", SUB, 16.))
                    .child(
                        label(
                            if compact { "返回" } else { "返回工作区" },
                            MAIN,
                            Role::Body,
                        )
                        .truncate(),
                    )
                    .child(grow())
                    .when(!compact, |d| d.child(keycap("Esc"))),
            )
    }

    fn settings_hits(&self, cx: &Cx) -> Div {
        let hits = self.settings.results();
        let q = self.settings.query.trim().to_lowercase();
        col()
            .gap(px(5.))
            .when(hits.is_empty(), |d| {
                d.child(label("没有匹配结果", SUB, Role::Hint))
            })
            .children(hits.into_iter().enumerate().map(|(i, page)| {
                let (title, symbol, terms) = page.info();
                let matched = terms
                    .iter()
                    .find(|t| {
                        t.to_lowercase().contains(&q) || t.ui_text().to_lowercase().contains(&q)
                    })
                    .filter(|t| !t.is_ascii())
                    .map(|t| t.ui_text());
                self.button(("settings-hit", i), act(Action::Open(page)), cx)
                    .h(px(44.))
                    .gap(px(12.))
                    .when(i == self.settings.search_index, |d| d.bg(rgb(RAISED)))
                    .child(icon(symbol, GOLD, 17.))
                    .child(label(title, MAIN, Role::Emphasis))
                    .when_some(matched, |d, t| {
                        d.child(label(t, SUB, Role::Hint).truncate())
                    })
                    .child(grow())
                    .child(icon("right", SUB, 15.))
            }))
    }
    pub(in crate::ui) fn settings_view(&self, width: f32, height: f32, cx: &Cx) -> Div {
        let side = (width * 0.2).clamp(
            f32::from(Role::Body.width_for(14) + px(70.)).max(178.),
            272.,
        );
        let pad = if width < 900. {
            20.
        } else {
            ((width - side) * 0.05).min(54.)
        };
        let w = (width - side - 2. * pad - 1.).min(1080.);
        let page = self.settings.page;
        let hits = !self.settings.query.is_empty();
        let title = if hits { "搜索设置" } else { page.info().0 };
        let section_content = if hits {
            self.settings_hits(cx)
        } else {
            match page {
                Page::General => self.general_page(w, height, cx),
                Page::Shortcuts => self.shortcuts_page(w, cx),
                Page::Notifications => self.notifications_page(w, cx),
                _ => self.extra_page(page, w, cx),
            }
        };
        let mut header = row()
            .w_full()
            .gap(px(12.))
            .h(px(if height < 620. { 60. } else { 78. }))
            .flex_shrink_0()
            .window_control_area(WindowControlArea::Drag)
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(label(title, MAIN, Role::Page).truncate())
            .child(grow());
        if page == Page::General && !hits {
            let failed = self.settings.failure.is_some()
                || self.extensions.read_only
                || self.error.is_some();
            header = header
                .when(
                    px(w) > (Role::Body.width_for(42) + px(164.)).max(px(550.)) && !failed,
                    |d| {
                        d.child(icon("check", GREEN, 15.)).child(label(
                            "已自动保存",
                            SUB,
                            Role::Hint,
                        ))
                    },
                )
                .child(
                    self.button("settings-reset", act(Action::Reset), cx)
                        .px(px(12.))
                        .h(px(32.))
                        .border_1()
                        .border_color(rgb(LINE))
                        .child(icon("reset", SUB, 14.))
                        .child(label("恢复默认值", MAIN, Role::Body)),
                );
        }
        let body = col()
            .id((
                "settings-body",
                if hits { Page::ALL.len() } else { page as usize },
            ))
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_y_scroll()
            .pt(px(if height < 660. { 16. } else { 24. }))
            .pb(px(30.))
            .when(self.extensions.read_only, |d| {
                d.child(
                    label(
                        "无法读取 extensions.json。请修复文件并重启 Stars。",
                        RED,
                        Role::Hint,
                    )
                    .whitespace_normal()
                    .mb(px(12.)),
                )
            })
            .when_some(self.settings.failure.as_ref(), |d, err| {
                d.child(
                    label(err.clone(), RED, Role::Hint)
                        .whitespace_normal()
                        .mb(px(12.)),
                )
            })
            .child(section_content.flex_shrink_0());
        row()
            .size_full()
            .flex_1()
            .min_h_0()
            .relative()
            .bg(rgb(CANVAS))
            .child(self.settings_sidebar(side, height, cx))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .child(col().w(px(w)).h_full().child(header).child(body)),
            )
            .when_some(self.settings.menu.as_ref(), |d, menu| {
                d.child(self.preference_menu(menu, cx))
            })
            .when(self.settings.resetting, |d| {
                d.child(
                    deck_overlay("reset-shade").child(
                        deck_card()
                            .w(px(416.))
                            .p(px(22.))
                            .gap(px(18.))
                            .child(section("恢复通用设置？"))
                            .child(
                                label("仅重置外观、语言、字体和启动与退出选项。", SUB, Role::Body)
                                    .whitespace_normal(),
                            )
                            .child(
                                row()
                                    .justify_end()
                                    .gap(px(10.))
                                    .child(self.pref_button(
                                        "reset-cancel",
                                        "取消",
                                        act(Action::Cancel),
                                        cx,
                                    ))
                                    .child(self.primary(
                                        "reset-confirm",
                                        "恢复默认值",
                                        act(Action::ConfirmReset),
                                        cx,
                                    )),
                            ),
                    ),
                )
            })
    }
}
