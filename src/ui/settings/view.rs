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
    pub(in crate::ui) fn pref_switch(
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
    fn settings_sidebar(&self, width: f32, cx: &Cx) -> Div {
        use layout::Sidebar;

        let sidebar = Sidebar::new(width);
        let state = &self.settings;
        let mut nav = Sidebar::section()
            .id("settings-nav")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for page in Page::ALL {
            let (text, symbol, _) = page.info();
            let on = state.page == page && state.query.text.is_empty();
            if page == Page::About {
                nav = nav.child(Sidebar::divider());
            }
            let button = self.plain_button(
                ("settings-page", page as usize),
                act(Action::Open(page)),
                cx,
            );
            nav = nav.child(
                Sidebar::item(button, symbol, text, on)
                    .when(page == Page::Extensions, |d| {
                        d.debug_selector(|| "settings-extensions".into())
                    })
                    .when(page == Page::Remote, |d| {
                        d.debug_selector(|| "settings-remote".into())
                    })
                    .when(page == Page::General, |d| {
                        d.debug_selector(|| "sidebar-first".into())
                    }),
            );
        }
        let active = state.searching
            && self.dialog.active.is_none()
            && state.menu.is_none()
            && !state.resetting;
        let placeholder = if sidebar.compact {
            "搜索"
        } else {
            "搜索设置"
        };
        let (line, index) = state.query.single_line(
            active.then_some(self.marked.as_str()),
            placeholder.ui_text(),
            None,
        );
        let search = Sidebar::search_field(row().id("settings-search").flex_shrink_0(), active)
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                    w.focus.focus(win);
                    w.settings_action(Action::Search, cx);
                    w.settings
                        .query
                        .click_at(index(e.position.x), e.click_count);
                    cx.stop_propagation();
                }),
            )
            .child(line);
        sidebar
            .frame(true, self.background_options())
            .child(
                sidebar
                    .brand("设置", &self.layout.logo)
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(search)
            .child(nav)
            .child(
                Sidebar::footer(self.plain_button("settings-back", act(Action::Back), cx))
                    .child(Sidebar::symbol("back", false, 17.))
                    .child(fitted_label(
                        if sidebar.compact {
                            "返回"
                        } else {
                            "返回工作区"
                        },
                        MAIN,
                        Role::Body,
                    ))
                    .child(keycap("Esc").flex_shrink_0()),
            )
    }

    fn settings_hits(&self, cx: &Cx) -> Div {
        let hits = self.settings.results();
        let q = self.settings.query.text.trim().to_lowercase();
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
        let side = self.layout.expanded_width(width);
        let pad = if width < 900. {
            20.
        } else {
            ((width - side) * 0.05).min(54.)
        };
        let w = (width - side - 2. * pad - 1.).min(1080.);
        let page = self.settings.page;
        let hits = !self.settings.query.text.is_empty();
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
            .debug_selector(|| "settings-header".into())
            .w(px(w))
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
                || self.settings.storage.error.is_some()
                || self.settings.storage.review.is_some()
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
        let extensions = page == Page::Extensions && !hits;
        if extensions {
            header = header.child(self.extension_imports(w, cx));
        }
        if page == Page::Remote && !hits {
            header = header.child(self.remote_controls(cx));
        }
        // Center the form independently so the scrollbar stays at the window edge.
        let content = col()
            .debug_selector(|| "settings-content".into())
            .w(px(w))
            .flex_none()
            .pt(px(if extensions {
                14.
            } else if height < 660. {
                16.
            } else {
                24.
            }))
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
        let body = col()
            .id((
                "settings-body",
                if hits { Page::ALL.len() } else { page as usize },
            ))
            .items_center()
            .child(content);
        let body = if extensions {
            scrollbars::tracked_page_viewport(body, &self.extensions.scroll, cx)
        } else if page == Page::General && !hits {
            scrollbars::tracked_page_viewport(body, &self.settings.general_scroll, cx)
        } else {
            scrollbars::page_viewport(body, cx)
        };
        let approval = extensions.then(|| self.extension_approval(cx)).flatten();
        if self.settings.resetting || self.settings.menu.is_some() || approval.is_some() {
            self.layout.logo.suspend();
        }
        row()
            .size_full()
            .flex_1()
            .min_h_0()
            .relative()
            .child(self.settings_sidebar(side, cx))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .child(header)
                    .when(extensions, |d| {
                        d.child(self.extension_toolbar(w, cx).w(px(w)))
                    })
                    .child(body.w_full()),
            )
            .child(self.resize_handle(layout::Panel::Sidebar, side, cx))
            .children(approval)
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
                                label(
                                    "仅重置外观、语言、背景效果、字体和启动与退出选项。",
                                    SUB,
                                    Role::Body,
                                )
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
