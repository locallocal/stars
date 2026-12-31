//! Package management lives inside the settings scroll area. Approval is
//! mounted above the full settings view, with its own scrollable details.
use super::{Action, Page, *};
use crate::extensions::themes::{self, NAV_ACCENT};

fn package_icon(package: &Package) -> Div {
    let (symbol, color) = match package.content {
        Content::Panel { .. } => ("grid", BLUE),
        Content::Adapter { .. } => ("terminal", GREEN),
        Content::Theme { .. } => ("logo", NAV_ACCENT),
        Content::Language { .. } => ("globe", GOLD),
    };
    row()
        .size(px(38.))
        .flex_none()
        .justify_center()
        .rounded(px(9.))
        .bg(Hsla::from(rgb(color)).opacity(0.11))
        .child(icon(symbol, color, 20.))
}

fn permissions(p: &Package) -> Div {
    let mut grants = row()
        .min_w_0()
        .flex_wrap()
        .gap(px(7.))
        .child(icon("shield", SUB, 14.));
    if p.permissions.is_empty() {
        grants = grants.child(label("无需额外权限", SUB, Role::Hint));
    }
    for grant in &p.permissions {
        grants = grants.child(tag(grant.name()));
    }
    grants
}

fn description(text: impl UiText) -> Div {
    label(text, SUB, Role::Hint)
        .min_w_0()
        .whitespace_normal()
        .flex_none()
}

impl Workspace {
    pub(in crate::ui) fn extension_packages(&self, width: f32, cx: &Cx) -> Div {
        let packages = self.extensions.filtered_packages();
        if packages.is_empty() {
            return self.empty_extensions(cx);
        }
        let compact = px(width) < Role::Body.width_for(55) + px(104.);
        col().w_full().min_w_0().flex_none().gap(px(12.)).children(
            packages
                .into_iter()
                .map(|p| self.extension_card(p, compact, cx)),
        )
    }

    fn empty_extensions(&self, cx: &Cx) -> Div {
        let filtered = !self.extensions.query.text.trim().is_empty();
        let (symbol, text, key, action, title) = if filtered {
            (
                "search",
                "没有匹配结果",
                "ext-clear-filter",
                Action::ClearSearch,
                "清除",
            )
        } else {
            (
                "extensions",
                "尚未安装扩展。可在市场中添加检视面板、主题、语言包和工具适配器。",
                "ext-open-market",
                Action::Open(Page::Market),
                "浏览插件市场",
            )
        };
        deck_card()
            .debug_selector(|| "ext-empty".into())
            .w_full()
            .items_center()
            .flex_none()
            .py(px(36.))
            .gap(px(14.))
            .child(icon(symbol, NAV_ACCENT, 27.))
            .child(description(text).max_w(px(420.)).text_center())
            .child(
                self.extension_button(key, title, action, NAV_ACCENT, cx)
                    .debug_selector(|| key.into()),
            )
    }

    fn extension_button(
        &self,
        key: impl Into<ElementId>,
        title: &'static str,
        action: Action,
        ink: u32,
        cx: &Cx,
    ) -> Stateful<Div> {
        layout::Sidebar::interactive(
            self.plain_button(key, Act::Extensions(action), cx),
            ink == NAV_ACCENT,
        )
        .justify_center()
        .h((Role::Body.line_height() + px(12.)).max(px(32.)))
        .px(px(12.))
        .border_1()
        .border_color(rgb(if ink == NAV_ACCENT { NAV_ACCENT } else { LINE }))
        .child(label(title, ink, Role::Body))
    }

    fn extension_card(&self, p: &Package, compact: bool, cx: &Cx) -> Div {
        let id = &p.id;
        let bundled = id.starts_with("stars.");
        let installed = self.extensions.page == Page::Installed;
        let settings = &self.extensions.settings;
        let entry = settings.installed.get(id);
        let active = entry.is_some_and(|e| e.enabled);
        let changed = entry.is_some_and(|e| e.package != *p);
        let summary = if bundled {
            translate(&p.description).unwrap_or_else(|| p.description.clone())
        } else {
            p.description.clone()
        };
        let make_button = |key: &'static str, title, action, ink| {
            let selector = format!("ext-{key}-{id}");
            self.extension_button(SharedString::from(selector.clone()), title, action, ink, cx)
                .debug_selector(|| selector)
        };
        let use_package = || {
            let title = match p.content {
                Content::Panel { .. } => "打开面板",
                Content::Adapter { .. } => "运行",
                Content::Theme { .. } | Content::Language { .. } => "应用",
            };
            let applied = settings.custom_theme.as_ref() == Some(id)
                || settings.custom_language.as_ref() == Some(id);
            make_button("use", title, Action::Use(id.clone()), NAV_ACCENT)
                .when(applied, |b| b.child(icon("check", NAV_ACCENT, 14.)))
        };
        let source = if bundled { "内置" } else { "社区" };
        let metadata = format!("{}  ·  v{}  ·  {}", p.kind().ui_text(), p.version, p.author);
        let metadata = if compact {
            format!("{}  ·  {metadata}", source.ui_text())
        } else {
            metadata
        };
        let identity = col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        label(p.name.clone(), MAIN, Role::Heading)
                            .min_w_0()
                            .truncate(),
                    )
                    .when(!compact, |d| d.child(tag(source).flex_none())),
            )
            .child(label(metadata, SUB, Role::Caption).truncate());
        let mut header = row()
            .w_full()
            .min_w_0()
            .gap(px(11.))
            .child(package_icon(p))
            .child(identity);
        if installed {
            let toggle = if active {
                Action::Disable(id.clone())
            } else {
                Action::Install(id.clone())
            };
            header = header
                .when(!compact, |d| {
                    d.child(label(
                        if active { "已启用" } else { "已停用" },
                        if active { GREEN } else { MUTED },
                        Role::Hint,
                    ))
                })
                .child(
                    self.pref_switch(
                        SharedString::from(format!("ext-toggle-{id}")),
                        active,
                        Act::Extensions(toggle),
                        cx,
                    )
                    .debug_selector(|| format!("ext-toggle-{id}")),
                );
        } else if active && !changed {
            header = header.child(use_package());
        } else {
            let title = if changed {
                "更新"
            } else if entry.is_some() {
                "启用"
            } else {
                "安装"
            };
            header = header.child(make_button(
                "install",
                title,
                Action::Install(id.clone()),
                NAV_ACCENT,
            ));
        }
        let mut card = deck_card()
            .debug_selector(|| format!("ext-package-{id}"))
            .flex_none()
            .rounded(px(10.))
            .p(px(14.))
            .w_full()
            .child(header)
            .child(description(summary));
        if installed {
            card = card.child(
                row()
                    .flex_wrap()
                    .gap(px(8.))
                    .when(active, |d| d.child(use_package()))
                    .child(
                        make_button(
                            "permissions",
                            "查看权限",
                            Action::Permissions(id.clone()),
                            MAIN,
                        )
                        .child(icon("shield", SUB, 14.)),
                    )
                    .child(make_button(
                        "remove",
                        "卸载",
                        Action::Remove(id.clone()),
                        RED,
                    )),
            );
        } else {
            card = card.child(permissions(p));
        }
        card
    }

    pub(in crate::ui) fn extension_approval(&self, cx: &Cx) -> Option<AnyElement> {
        let approval = self.extensions.approval.as_ref()?;
        let (title, submit, color) = match approval {
            Approval::Install(..) => ("确认授权", Some("同意并启用"), NAV_ACCENT),
            Approval::Permissions(..) => ("扩展权限", None, NAV_ACCENT),
            Approval::Remove(..) => ("卸载插件", Some("确认卸载"), RED),
            Approval::Run(..) => ("确认运行", Some("运行一次"), NAV_ACCENT),
        };
        let details = match approval {
            Approval::Install(p, digest, _) => grant_details(p, digest)
                .child(description("仅启用声明的功能。命令和通知需要另行确认。")),
            Approval::Permissions(id) => {
                // This is the installed copy even if the catalog offers an update.
                let p = &self.extensions.settings.installed.get(id)?.package;
                grant_details(p, &p.digest())
            }
            Approval::Remove(id) => col()
                .gap(px(10.))
                .child(label(id.clone(), MAIN, Role::Code).whitespace_normal())
                .child(description("撤销授权并移除本地安装副本。")),
            Approval::Run(id, invocation) => col()
                .gap(px(10.))
                .child(label(id.clone(), MAIN, Role::Code).whitespace_normal())
                .child(description("请核对工作目录、可执行文件和参数。"))
                .child(
                    label(invocation.display(), MAIN, Role::Code)
                        .whitespace_normal()
                        .rounded(px(8.))
                        .p(px(12.))
                        .bg(rgb(CODE)),
                ),
        };
        let footer = row()
            .flex_none()
            .flex_wrap()
            .gap(px(8.))
            .justify_end()
            .child(
                self.extension_button(
                    "ext-cancel",
                    if submit.is_some() { "取消" } else { "关闭" },
                    Action::Cancel,
                    MAIN,
                    cx,
                )
                .debug_selector(|| "ext-cancel".into()),
            )
            .when_some(submit, |d, title| {
                d.child(
                    self.extension_button("ext-approve", title, Action::Confirm, color, cx)
                        .debug_selector(|| "ext-approve".into()),
                )
            });
        let sheet = deck_card()
            .debug_selector(|| "ext-approval".into())
            .w(px(536.))
            .max_w(relative(0.94))
            .max_h(relative(0.9))
            .shadow_lg()
            .p(px(20.))
            .gap(px(16.))
            .border_color(rgb(LINE))
            .child(
                row()
                    .flex_none()
                    .gap(px(10.))
                    .child(icon("shield", color, 20.))
                    .child(
                        label(title, MAIN, Role::Heading)
                            .flex_1()
                            .whitespace_normal(),
                    )
                    .child(self.nav_glyph("ext-close", "x", Act::Extensions(Action::Cancel), cx)),
            )
            .child(
                div()
                    .id("ext-approval-body")
                    .debug_selector(|| "ext-approval-body".into())
                    .min_h_0()
                    .max_h(px(380.))
                    .overflow_y_scroll()
                    .child(details),
            )
            .child(footer);
        Some(
            deck_overlay("ext-approval-shade")
                .bg(black().opacity(if themes::is_light() { 0.25 } else { 0.52 }))
                .child(sheet)
                .into_any_element(),
        )
    }
}

fn grant_details(p: &Package, digest: &str) -> Div {
    let bundled = p.id.starts_with("stars.");
    let metadata = format!("{}  ·  v{}  ·  {}", p.id, p.version, p.author);
    let (source, color) = if bundled {
        ("应用内置清单", SUB)
    } else {
        ("社区清单，作者身份未经验证", GOLD)
    };
    col()
        .gap(px(11.))
        .child(
            row()
                .gap(px(10.))
                .child(package_icon(p))
                .child(
                    label(p.name.clone(), MAIN, Role::Emphasis)
                        .flex_1()
                        .whitespace_normal(),
                )
                .child(tag(p.kind())),
        )
        .child(label(metadata, SUB, Role::Hint).whitespace_normal())
        .child(label(source, color, Role::Hint).whitespace_normal())
        .child(label(format!("SHA-256   {digest}"), SUB, Role::Key).whitespace_normal())
        .child(div().h(px(1.)).bg(rgb(BORDER)))
        .child(label("所需权限", MAIN, Role::Emphasis))
        .child(permissions(p))
}
