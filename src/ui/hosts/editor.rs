//! The editor owns no separate form model. The same draft drives the visible
//! fields, tab order, validation, copy-as-new and the eventual save request.
use super::*;

pub(super) fn control(id: impl Into<ElementId>, active: bool, invalid: bool) -> Stateful<Div> {
    let border = if invalid {
        RED
    } else if active {
        NAV_ACCENT
    } else {
        LINE
    };
    row()
        .id(id)
        .w_full()
        .min_w_0()
        .h((Role::Code.line_height() + px(14.)).max(px(40.)))
        .flex_shrink_0()
        .px(px(13.))
        .gap(px(11.))
        .bg(rgb(CODE))
        .rounded(px(7.))
        .border_1()
        .border_color(rgb(border))
        .when(!active && !invalid, |d| {
            d.hover(|s| s.border_color(rgb(MUTED)))
        })
}

fn header(width: f32, compact: bool) -> Div {
    let show_art = px(width) >= Role::Body.width_for(42) + px(442.);
    deck::intro()
        .w_full()
        .when(compact, |d| d.px(px(14.)).py(px(10.)))
        .when(!compact, |d| d.child(art::server_plus()))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(5.))
                .child(
                    label(
                        "添加运行环境",
                        MAIN,
                        if compact { Role::Heading } else { Role::Page },
                    )
                    .whitespace_normal(),
                )
                .child(label("工作区中的项目可复用此环境", SUB, Role::Body).whitespace_normal()),
        )
        .when(show_art, |d| d.child(art::illustration()))
}

fn field_spec(kind: Kind, field: Edit) -> (&'static str, &'static str, Option<&'static str>) {
    match field {
        Edit::Name => ("环境名称", "例如  开发机", None),
        Edit::Target => match kind {
            Kind::Ssh | Kind::Starsd => ("SSH 主机", "dev@build.example.com", Some("terminal")),
            Kind::Docker => ("本地镜像", "例如  devtools:stable", Some("docker")),
            Kind::Cloud => (
                "启动参数",
                "JSON 数组，首项是本机程序的绝对路径",
                Some("code"),
            ),
        },
        Edit::Directory => ("远端目录", "例如  /srv/project", Some("folder")),
        Edit::Session => ("会话名或 ID", "例如  build-main  或  42", Some("terminal")),
    }
}

fn helper(text: impl UiText, color: u32) -> Div {
    label(text, color, Role::Hint)
        .w_full()
        .min_w_0()
        .whitespace_normal()
}

impl Workspace {
    fn host_kinds(&self, draft: &Draft, compact: bool, cx: &Cx) -> Div {
        let kinds = [Kind::Ssh, Kind::Starsd, Kind::Docker, Kind::Cloud];
        let role = if compact {
            Role::Emphasis
        } else {
            Role::Heading
        };
        let mut grid = col().gap(px(10.)).w_full();
        for group in kinds.chunks(if compact { 2 } else { 4 }) {
            let mut items = row().w_full().gap(px(12.));
            for &kind in group {
                let selected = kind == draft.kind;
                let accent = if selected { NAV_ACCENT } else { MAIN };
                let button = self
                    .plain_button(
                        ("host-kind", kind as usize),
                        Act::Hosts(Action::Kind(kind)),
                        cx,
                    )
                    .debug_selector(|| format!("host-kind-{kind:?}"))
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .when(!compact, |d| d.flex_col())
                    .h_auto()
                    .min_h(role.line_height() * 2. + px(if compact { 16. } else { 57. }))
                    .py(px(7.))
                    .justify_center()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(rgb(if selected { NAV_ACCENT } else { LINE }))
                    .bg(rgb(SIDE))
                    .child(art::kind_icon(
                        kind,
                        selected,
                        if compact { 20. } else { 30. },
                    ))
                    .child(
                        label(kind.title(), accent, role)
                            .min_w_0()
                            .whitespace_normal()
                            .when(compact, |d| d.flex_1())
                            .when(!compact, |d| d.w_full().text_center()),
                    )
                    .when(selected && !compact, |d| {
                        d.child(
                            row()
                                .absolute()
                                .right(px(9.))
                                .top(px(9.))
                                .size(px(18.))
                                .justify_center()
                                .rounded_full()
                                .bg(rgb(NAV_ACCENT))
                                .child(icon("check", CODE, 13.)),
                        )
                    });
                items = items.child(layout::Sidebar::interactive(button, selected));
            }
            grid = grid.child(items);
        }
        grid
    }

    fn host_field(&self, kind: Kind, field: Edit, cx: &Cx) -> Div {
        let (title, placeholder, symbol) = field_spec(kind, field);
        let focused = self.hosts.input.focused() == Some(field) && self.host_editor_active();
        let invalid = self.hosts.invalid.filter(|(f, _)| *f == field);
        let input = control(("host-field", field as usize), focused, invalid.is_some())
            .debug_selector(|| format!("host-field-{field:?}"))
            .cursor_text()
            .on_click(cx.listener(move |w, _, win, cx| {
                w.apply(Act::Hosts(Action::Edit(field)), win, cx);
            }))
            .when_some(symbol, |d, name| {
                d.child(icon(name, if focused { NAV_ACCENT } else { SUB }, 17.))
            })
            .child(self.host_text_input(field, placeholder, cx));
        col()
            .min_w_0()
            .gap(px(7.))
            .child(
                label(title, MAIN, Role::Emphasis)
                    .w_full()
                    .whitespace_normal(),
            )
            .child(input)
            .when_some(invalid, |d, (_, msg)| d.child(helper(msg, RED)))
            .when(
                field == Edit::Target && kind.remote() && invalid.is_none(),
                |d| d.child(helper("支持 user@host 或 ~/.ssh/config 中的别名", SUB)),
            )
    }

    fn host_network(&self, draft: &Draft, cx: &Cx) -> Div {
        let enabled = draft.network;
        let color = if enabled { NAV_ACCENT } else { GREEN };
        row()
            .w_full()
            .gap(px(12.))
            .child(icon("shield", color, 18.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(label(
                        if enabled {
                            "允许联网"
                        } else {
                            "禁用网络"
                        },
                        MAIN,
                        Role::Emphasis,
                    ))
                    .child(helper("仅此容器，点击切换", SUB)),
            )
            .child(
                self.pref_switch("host-network", enabled, Act::Hosts(Action::Network), cx)
                    .debug_selector(|| "host-network".into()),
            )
    }

    fn host_configuration(&self, draft: &Draft, compact: bool, cx: &Cx) -> Div {
        let first = self.host_field(draft.kind, Edit::Name, cx);
        let project = self.host_project_field(draft, cx);
        let identity = if compact {
            col()
                .gap(px(16.))
                .child(first.w_full())
                .child(project.w_full())
        } else {
            row()
                .items_start()
                .gap(px(20.))
                .child(first.flex_1())
                .child(project.flex_1())
        };
        let mut form = card()
            .w_full()
            .child(identity.w_full())
            .child(div().w_full().h(px(1.)).my(px(3.)).bg(rgb(LINE)))
            .child(label("连接配置", MAIN, Role::Heading));
        for &field in &input::fields(draft)[1..] {
            form = form.child(self.host_field(draft.kind, field, cx).w_full());
        }
        match draft.kind {
            Kind::Ssh => form,
            Kind::Docker => form.child(self.host_network(draft, cx)),
            Kind::Starsd => form,
            Kind::Cloud => form
                .child(label(tr!("示例  {0}", r#"["/opt/tools/sandbox", "--project", "{root}", "--cli", "{agent}"]"#),
                    NAV_ACCENT, Role::Code).w_full().whitespace_normal())
                .child(helper("启动器应安装在项目外。程序内容变化后需要重新添加环境。登录信息请交给服务商的原生登录流程。", SUB)),
        }
        .when(draft.kind != Kind::Ssh, |d| d.child(helper(info(draft.kind, draft.network), SUB)))
    }

    fn host_footer(&self, compact: bool, cx: &Cx) -> Div {
        let hint = row()
            .gap(px(9.))
            .min_w_0()
            .child(icon("shield", SUB, 19.))
            .child(
                label("保存后仍需手动连接。", SUB, Role::Body)
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal(),
            );
        let actions = row()
            .gap(px(12.))
            .flex_shrink_0()
            .justify_end()
            .child(
                self.page_secondary("host-cancel", Act::Hosts(Action::Close), cx)
                    .debug_selector(|| "host-cancel".into())
                    .h(deck::button_height() + px(4.))
                    .px(px(13.))
                    .justify_center()
                    .min_w(px(92.))
                    .child(label("取消", MAIN, Role::Body)),
            )
            .child(
                self.host_main("host-save", Action::Save, "保存环境", cx)
                    .debug_selector(|| "host-save".into())
                    .h(deck::button_height() + px(4.))
                    .justify_center()
                    .min_w(px(124.)),
            );
        if compact {
            col()
                .w_full()
                .gap(px(14.))
                .child(hint.w_full())
                .child(actions)
        } else {
            row()
                .w_full()
                .gap(px(14.))
                .child(hint.flex_1())
                .child(actions)
        }
    }

    pub(super) fn host_editor(&self, draft: &Draft, width: f32, cx: &Cx) -> Div {
        // Allow for long environment names at larger user-selected font sizes.
        let compact = px(width) < Role::Heading.width_for(14) * 4. + px(108.);
        let content = col().w_full().flex_shrink_0().gap(px(deck::GAP));
        let content = if self.hosts.mapping.is_some() {
            let mut card = card()
                .child(heading("项目目录映射"))
                .child(
                    label(
                        format!("{} · {}", draft.name, draft.target),
                        SUB,
                        Role::Body,
                    )
                    .whitespace_normal(),
                )
                .child(self.host_project_field(draft, cx));
            for &field in input::fields(draft).iter().skip(2) {
                card = card.child(self.host_field(draft.kind, field, cx));
            }
            content.child(card)
        } else {
            content
                .child(header(width, compact))
                .child(self.host_kinds(draft, compact, cx))
                .child(self.host_configuration(draft, compact, cx))
        };
        content
            .when_some(self.hosts.notice.as_ref(), |d, (message, tone)| {
                d.child(helper(message.clone(), *tone))
            })
            .child(self.host_footer(compact, cx))
    }
}
