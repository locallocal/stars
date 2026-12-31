use super::{Action, *};
impl Workspace {
    pub(in crate::ui) fn extensions_view(&mut self, cx: &mut Cx) -> AnyElement {
        self.market_page(cx)
    }
    fn market_page(&self, cx: &Cx) -> AnyElement {
        let state = &self.extensions;
        let mut header = row()
            .id("extension-sections")
            .h(px(48.))
            .px(px(14.))
            .gap(px(6.))
            .bg(rgb(SIDE))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(BORDER))
            .overflow_x_scroll()
            .child(self.glyph("back-extensions", "back", Act::Extensions(Action::Back), cx))
            .child(label("扩展", MAIN, Role::Page))
            .child(grow());
        for (i, (tab, title)) in [
            (Page::Themes, "主题"),
            (Page::Languages, "语言"),
            (Page::Market, "插件市场"),
            (Page::Installed, "已安装"),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = tab == state.page;
            header = header.child(
                self.button(
                    ("extension-section", i),
                    Act::Extensions(Action::Page(tab)),
                    cx,
                )
                .when(selected, |d| d.bg(rgb(RAISED)))
                .child(label(title, if selected { GOLD } else { SUB }, Role::Body)),
            );
        }
        let mut content = col()
            .id(("extensions-content", state.page as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .items_center()
            .p(px(18.))
            .gap(px(14.));
        if state.working {
            content = content.child(label("处理中…", BLUE, Role::Badge));
        }
        if let Some(note) = &state.message {
            content = content.child(
                self.button("extensions-message", Act::Extensions(Action::Dismiss), cx)
                    .child(label(note.clone(), BLUE, Role::Hint).truncate())
                    .child(icon("x", BLUE, 14.)),
            );
        }
        if let Some(output) = &state.output {
            let mut list = col()
                .id("ext-output")
                .max_h(px(210.))
                .overflow_y_scroll()
                .px(px(12.))
                .gap(px(3.));
            for line in output.lines() {
                list = list.child(label(line.to_owned(), MAIN, Role::Code).truncate());
            }
            content = content.child(
                col()
                    .w_full()
                    .max_w(px(940.))
                    .flex_shrink_0()
                    .bg(rgb(CODE))
                    .rounded(px(10.))
                    .p(px(10.))
                    .child(
                        row()
                            .child(label("输出", SUB, Role::Emphasis))
                            .child(grow())
                            .child(self.glyph(
                                "close-output",
                                "x",
                                Act::Extensions(Action::Dismiss),
                                cx,
                            )),
                    )
                    .child(list),
            );
        }
        let body = match state.page {
            Page::Themes => self.theme_tiles(cx),
            Page::Languages => self.language_tiles(cx),
            Page::Market | Page::Installed => self.packages(cx),
        };
        let mut panel = col()
            .flex_1()
            .min_h_0()
            .size_full()
            .relative()
            .bg(rgb(CANVAS))
            .child(header)
            .child(content.child(body));
        if let Some(approval) = &state.approval {
            panel = panel.child(self.consent(approval, cx));
        }
        panel.into_any_element()
    }
}

fn heading(title: &'static str, summary: &'static str) -> Div {
    col()
        .gap(px(5.))
        .child(label(title, MAIN, Role::Heading))
        .child(
            div()
                .typography(Role::Hint)
                .text_color(rgb(SUB))
                .child(summary.ui_text()),
        )
}
fn body() -> Div {
    col().w_full().max_w(px(940.)).flex_shrink_0().gap(px(14.))
}
fn description(t: impl UiText) -> Div {
    div()
        .text_color(rgb(SUB))
        .typography(Role::Hint)
        .child(t.ui_text())
}
fn marker(selected: bool) -> Div {
    row()
        .size(px(18.))
        .flex_shrink_0()
        .rounded_full()
        .justify_center()
        .border_1()
        .border_color(rgb(if selected { GOLD } else { LINE }))
        .when(selected, |d| {
            d.bg(rgb(GOLD)).child(icon("check", CODE, 13.))
        })
}
impl Workspace {
    fn theme_tiles(&self, cx: &Cx) -> Div {
        let settings = &self.extensions.settings;
        let mut body = body().child(heading("主题", "正文对比度至少 7:1，切换不会中断会话。"));
        for (k, group) in ["深色", "浅色"].into_iter().enumerate() {
            let mut tiles = row().w_full().flex_wrap().gap(px(10.));
            for (i, (name, palette)) in THEMES.iter().enumerate().skip(k * 8).take(8) {
                let selected = settings.effective_theme() == i && settings.custom_theme.is_none();
                let colors = &palette.colors;
                let mut code = col()
                    .flex_1()
                    .h_full()
                    .gap(px(6.))
                    .p(px(9.))
                    .bg(gpui::rgb(colors[2]))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(
                                label("Aa", MAIN, Role::Emphasis).text_color(gpui::rgb(colors[7])),
                            )
                            .child(grow())
                            .child(
                                label(format!("{:.1}∶1", palette.minimum()), SUB, Role::Number)
                                    .text_color(gpui::rgb(colors[8])),
                            ),
                    );
                for (j, (width, ink)) in [(0.7, 11), (0.48, 7), (0.6, 12)].into_iter().enumerate() {
                    code = code.child(
                        div()
                            .ml(px(if j == 1 { 10. } else { 0. }))
                            .w(relative(width))
                            .h(px(3.))
                            .rounded(px(2.))
                            .bg(gpui::rgb(colors[ink])),
                    );
                }
                let preview = row()
                    .w_full()
                    .h(px(83.))
                    .overflow_hidden()
                    .rounded(px(6.))
                    .bg(gpui::rgb(colors[0]))
                    .child(
                        col()
                            .w(px(36.))
                            .h_full()
                            .p(px(6.))
                            .gap(px(9.))
                            .bg(gpui::rgb(colors[1]))
                            .child(div().size(px(9.)).rounded_full().bg(gpui::rgb(colors[10])))
                            .child(div().w_full().h(px(3.)).bg(gpui::rgb(colors[8])))
                            .child(div().w_full().h(px(3.)).bg(gpui::rgb(colors[6]))),
                    )
                    .child(code);
                tiles = tiles.child(
                    self.button(("theme-choice", i), Act::Extensions(Action::Theme(i)), cx)
                        .w(px(208.))
                        .h((Role::Body.line_height() + px(110.)).max(px(132.)))
                        .p(px(8.))
                        .flex_col()
                        .items_start()
                        .gap(px(8.))
                        .rounded(px(10.))
                        .bg(rgb(SURFACE))
                        .border_1()
                        .border_color(rgb(if selected { GOLD } else { BORDER }))
                        .child(preview)
                        .child(
                            row()
                                .w_full()
                                .gap(px(6.))
                                .child(marker(selected))
                                .child(label(*name, MAIN, Role::Body).truncate()),
                        ),
                );
            }
            body = body.child(label(group, SUB, Role::Emphasis)).child(tiles);
        }
        body
    }
    fn language_tiles(&self, cx: &Cx) -> Div {
        let settings = &self.extensions.settings;
        let (_, selected) = languages::current(settings);
        let mut choices = row().flex_wrap().gap(px(12.)).w_full();
        for (i, item) in LANGUAGES.iter().enumerate() {
            let active = selected == i;
            let local = languages::subtitle(item);
            choices = choices.child(
                self.button(
                    ("language-choice", i),
                    Act::Extensions(Action::Language(i)),
                    cx,
                )
                .debug_selector(|| format!("language-{i}"))
                .gap(px(10.))
                .w(px(302.))
                .min_h(px(76.))
                .h_auto()
                .p(px(12.))
                .rounded(px(10.))
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(if active { GOLD } else { BORDER }))
                .child(languages::mark(i, 24.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            row()
                                .gap(px(9.))
                                .child(label(item.native.to_owned(), MAIN, Role::Emphasis))
                                .when(local.is_some(), |d| {
                                    d.child(label(item.code, SUB, Role::Key))
                                }),
                        )
                        .child(
                            label(
                                local.unwrap_or_else(|| item.code.into()),
                                SUB,
                                Role::Caption,
                            )
                            .whitespace_normal(),
                        ),
                )
                .child(marker(active)),
            );
        }
        let system = selected == languages::SYSTEM;
        body()
            .child(heading(
                "界面语言",
                "立即切换，终端内容与用户数据保留原文。",
            ))
            .child(
                self.button(
                    "language-system",
                    Act::Extensions(Action::Language(languages::SYSTEM)),
                    cx,
                )
                .gap(px(10.))
                .h(px(42.))
                .child(languages::mark(languages::SYSTEM, 16.))
                .child(label("跟随系统", MAIN, Role::Body))
                .when(system, |row| {
                    row.child(label(
                        LANGUAGES[library::locale::active_index()].native.to_owned(),
                        SUB,
                        Role::Hint,
                    ))
                })
                .child(marker(system)),
            )
            .child(choices)
    }
    fn packages(&self, cx: &Cx) -> Div {
        let state = &self.extensions;
        let installed = state.page == Page::Installed;
        let mut content = body();
        if installed {
            content = content.child(heading("已安装", "可随时停用并撤销权限。"));
        } else {
            content = content
                .child(heading(
                    "插件市场",
                    "浏览内置目录或从本机导入社区清单。安装前逐项核对权限。",
                ))
                .child(
                    row()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            self.button("browse-extensions", Act::Extensions(Action::Browse), cx)
                                .bg(rgb(RAISED))
                                .child(icon("folder", BLUE, 14.))
                                .child(label("导入社区目录", BLUE, Role::Body)),
                        )
                        .child(
                            self.button("path-extensions", Act::Extensions(Action::Import), cx)
                                .child(label("输入路径", SUB, Role::Body)),
                        ),
                );
        }
        let entries = if installed {
            state
                .settings
                .installed
                .values()
                .map(|p| &p.package)
                .collect::<Vec<_>>()
        } else {
            state.catalog.iter().collect()
        };
        if entries.is_empty() {
            content = content.child(
                self.button(
                    "open-market",
                    Act::Extensions(Action::Page(Page::Market)),
                    cx,
                )
                .child(icon("plus", GOLD, 14.))
                .child(label("浏览插件市场", GOLD, Role::Emphasis)),
            );
        }
        for (index, p) in entries.into_iter().enumerate() {
            let active = state.settings.enabled(&p.id).is_some();
            let record = state.settings.installed.get(&p.id);
            let changed = record.is_some_and(|r| r.package != *p);
            let id = p.id.clone();
            let mut controls = row().gap(px(6.)).flex_wrap();
            let button = |key: &'static str, name: &'static str, action: Action, color| {
                self.button((key, index), Act::Extensions(action), cx)
                    .bg(rgb(RAISED))
                    .child(label(name, color, Role::Body))
            };
            if !active || changed {
                let title = if record.is_none() {
                    "安装"
                } else if changed {
                    "更新"
                } else {
                    "启用"
                };
                controls = controls.child(button(
                    "install-package",
                    title,
                    Action::Install(id.clone()),
                    GOLD,
                ));
            } else {
                let name = match &p.content {
                    Content::Panel { .. } => "打开面板",
                    Content::Adapter { .. } => "运行",
                    _ => "应用",
                };
                controls =
                    controls.child(button("use-package", name, Action::Use(id.clone()), BLUE));
            }
            if installed {
                if active {
                    controls = controls.child(button(
                        "disable-package",
                        "停用",
                        Action::Disable(id.clone()),
                        SUB,
                    ));
                }
                controls =
                    controls.child(button("remove-package", "卸载", Action::Remove(id), RED));
            }
            let mut permissions = row().gap(px(6.)).flex_wrap().child(tag(p.kind()));
            if p.permissions.is_empty() {
                permissions = permissions.child(label("无需额外权限", MUTED, Role::Hint));
            }
            for grant in &p.permissions {
                permissions = permissions.child(label(grant.name(), GOLD, Role::Badge));
            }
            let symbol = match p.content {
                Content::Panel { .. } => "grid",
                Content::Adapter { .. } => "terminal",
                Content::Theme { .. } => "logo",
                Content::Language { .. } => "chat",
            };
            let bundled = p.id.starts_with("stars.");
            let body_text = if bundled {
                translate(&p.description).unwrap_or_else(|| p.description.clone())
            } else {
                p.description.clone()
            };
            content = content.child(
                col()
                    .gap(px(9.))
                    .w_full()
                    .rounded(px(10.))
                    .p(px(14.))
                    .bg(rgb(SURFACE))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .child(
                        row()
                            .gap(px(10.))
                            .w_full()
                            .flex_wrap()
                            .child(icon(symbol, BLUE, 17.))
                            .child(label(p.name.clone(), MAIN, Role::Heading).truncate())
                            .child(tag(if bundled { "内置" } else { "社区" }))
                            .when(installed && !active, |d| {
                                d.child(label("已停用", SUB, Role::Badge))
                            })
                            .child(grow())
                            .child(controls),
                    )
                    .child(
                        label(
                            format!("{}  ·  v{}  ·  {}", p.id, p.version, p.author),
                            SUB,
                            Role::Caption,
                        )
                        .truncate(),
                    )
                    .child(description(body_text))
                    .child(permissions),
            );
        }
        content
    }
    fn consent(&self, approval: &Approval, cx: &Cx) -> AnyElement {
        let (title, submit, color) = match approval {
            Approval::Install(..) => ("确认授权", "同意并启用", GOLD),
            Approval::Remove(..) => ("卸载插件", "确认卸载", RED),
            Approval::Run(..) => ("确认运行", "运行一次", GOLD),
        };
        let mut content = col()
            .id("permission-body")
            .w(px(490.))
            .max_w(relative(0.93))
            .max_h(relative(0.94))
            .overflow_y_scroll()
            .p(px(21.))
            .rounded(px(14.))
            .gap(px(14.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("shield", color, 16.))
                    .child(label(title, MAIN, Role::Heading)),
            );
        match approval {
            Approval::Install(p, digest) => {
                content = content
                    .child(label(p.name.clone(), MAIN, Role::Emphasis).truncate())
                    .child(
                        label(
                            format!("{}  ·  v{}  ·  {}", p.id, p.version, p.author),
                            SUB,
                            Role::Caption,
                        )
                        .truncate(),
                    )
                    .child(label(
                        if p.id.starts_with("stars.") {
                            "应用内置清单"
                        } else {
                            "社区清单，作者身份未经验证"
                        },
                        BLUE,
                        Role::Hint,
                    ))
                    .child(label(
                        format!("SHA-256   {}…", &digest[..20]),
                        MUTED,
                        Role::Code,
                    ))
                    .child(row().gap(px(7.)).child(tag(p.kind())).child(label(
                        "所需权限",
                        MAIN,
                        Role::Emphasis,
                    )));
                if p.permissions.is_empty() {
                    content = content.child(label("无需额外权限", SUB, Role::Hint));
                }
                for grant in &p.permissions {
                    content = content.child(
                        row()
                            .gap(px(7.))
                            .child(icon("check", GOLD, 14.))
                            .child(label(grant.name(), MAIN, Role::Body)),
                    );
                }
                content = content.child(description("仅启用声明的功能。命令和通知需要另行确认。"));
            }
            Approval::Remove(id) => {
                content = content
                    .child(label(id.clone(), MAIN, Role::Code))
                    .child(description("撤销授权并移除本地安装副本。"));
            }
            Approval::Run(id, invocation) => {
                content = content
                    .child(label(id.clone(), MAIN, Role::Code))
                    .child(description("请核对工作目录、可执行文件和参数。"))
                    .child(
                        div()
                            .p(px(10.))
                            .bg(rgb(CODE))
                            .text_color(rgb(MAIN))
                            .typography(Role::Code)
                            .child(invocation.display()),
                    );
            }
        }
        content = content.child(
            row()
                .gap(px(8.))
                .justify_end()
                .child(
                    self.button("ext-cancel", Act::Extensions(Action::Cancel), cx)
                        .child(label("取消", SUB, Role::Body)),
                )
                .child(
                    self.button("ext-approve", Act::Extensions(Action::Confirm), cx)
                        .bg(rgb(RAISED))
                        .child(label(submit, color, Role::Emphasis)),
                ),
        );
        div()
            .id("permission-sheet")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgba(0x03060bc0))
            .child(content)
            .into_any_element()
    }
}
