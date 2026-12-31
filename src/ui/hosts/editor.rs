use super::*;

fn field_spec(d: &Draft, edit: Edit) -> (&'static str, &str, &'static str) {
    match edit {
        Edit::Name => ("目标名称", &d.name, "例如  开发机"),
        Edit::Target => match d.kind {
            Kind::Ssh | Kind::Starsd => {
                ("SSH 目标", &d.target, "user@host  或  ~/.ssh/config 别名")
            }
            Kind::Docker => ("本地镜像", &d.target, "例如  devtools:stable"),
            Kind::Cloud => ("启动参数", &d.target, "JSON 数组，首项是本机程序的绝对路径"),
        },
        Edit::Directory => ("远端目录", &d.directory, "例如  /srv/project"),
        Edit::Session => ("会话名或 ID", &d.session, "例如  build-main  或  42"),
    }
}

impl Workspace {
    pub(in crate::ui) fn hosts_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        self.dialog.active = None;
        if let (Some(d), Action::Edit(field)) = (&mut self.hosts.draft, a) {
            let slot = match field {
                Edit::Name => &mut d.name,
                Edit::Target => &mut d.target,
                Edit::Directory => &mut d.directory,
                Edit::Session => &mut d.session,
            };
            *slot = value.trim().to_owned();
        }
        cx.notify();
    }

    pub(super) fn host_add_draft(&mut self) {
        if let Some(root) = self.root().or_else(|| self.roots.first().cloned()) {
            self.hosts.draft = Some(Draft {
                root,
                ..Default::default()
            });
        } else {
            self.hosts.notice = Some(("请先打开一个项目或工作树".ui_text().to_string(), GOLD));
        }
    }

    pub(super) fn host_copy_draft(&mut self, id: i64) {
        if let Some(cfg) = self.hosts.get(id) {
            let mut draft = cfg.draft();
            draft.name = tr!("{0} 副本", draft.name);
            self.hosts.draft = Some(draft);
        }
    }

    pub(super) fn host_change_kind(&mut self, kind: Kind) {
        if let Some(d) = &mut self.hosts.draft {
            if d.kind != kind && !(d.kind.remote() && kind.remote()) {
                d.target.clear();
                d.directory.clear();
            }
            if kind != Kind::Starsd {
                d.session.clear();
            }
            if kind != Kind::Docker {
                d.network = false;
            }
            d.kind = kind;
        }
    }

    pub(super) fn host_edit(&mut self, field: Edit) {
        if let Some(d) = &self.hosts.draft {
            let (title, value, _) = field_spec(d, field);
            let text = value.to_owned();
            self.field(&title.ui_text(), &text, Field::Hosts(Action::Edit(field)));
        }
    }

    pub(super) fn host_save_draft(&mut self) {
        if let Some(mut draft) = self.hosts.draft.clone() {
            if reconnect(draft.kind, &draft.session) {
                draft.directory.clear();
            }
            self.send(Cmd::Hosts(Request::Add(draft)));
        }
    }

    fn host_kinds(&self, draft: &Draft, cx: &Cx) -> Div {
        let mut kinds = row().flex_wrap().gap(px(6.));
        for (i, k) in [Kind::Ssh, Kind::Starsd, Kind::Docker, Kind::Cloud]
            .into_iter()
            .enumerate()
        {
            let active = draft.kind == k;
            kinds = kinds.child(
                self.host_button(
                    ("host-kind", i),
                    Action::Kind(k),
                    k.title(),
                    if active { ink(k) } else { SUB },
                    cx,
                )
                .when(active, |d| {
                    d.bg(rgb(0x172a3a)).child(icon("check", ink(k), 13.))
                }),
            );
        }
        kinds
    }

    fn host_projects(&self, draft: &Draft, cx: &Cx) -> Div {
        let mut project = row().flex_wrap().gap(px(5.));
        let roots =
            std::iter::once(&draft.root).chain(self.roots.iter().filter(|p| **p != draft.root));
        for (i, root) in roots.enumerate() {
            let active = root == &draft.root;
            project = project.child(
                self.host_button(
                    ("host-root", i),
                    Action::Bind(root.clone()),
                    cut(&name(root), 22),
                    if active { GOLD } else { SUB },
                    cx,
                )
                .when(active, |d| d.child(icon("check", GOLD, 13.))),
            );
        }
        project
    }

    fn host_inputs(&self, mut panel: Div, draft: &Draft, cx: &Cx) -> Div {
        let mut fields = vec![Edit::Name, Edit::Target];
        if draft.kind == Kind::Starsd {
            fields.push(Edit::Session);
        }
        if draft.kind.remote() && !reconnect(draft.kind, &draft.session) {
            fields.push(Edit::Directory);
        }
        for (i, field) in fields.into_iter().enumerate() {
            let (title, value, hint) = field_spec(draft, field);
            panel = panel.child(
                self.button(("host-field", i), Act::Hosts(Action::Edit(field)), cx)
                    .h(px(40.))
                    .bg(rgb(CODE))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .child(
                        label(title, SUB, Role::Hint)
                            .min_w(px(94.))
                            .max_w(relative(0.4))
                            .truncate(),
                    )
                    .child(
                        label(
                            if value.is_empty() {
                                hint.ui_text().to_string()
                            } else {
                                value.to_owned()
                            },
                            if value.is_empty() { MUTED } else { MAIN },
                            if value.is_empty() {
                                Role::Hint
                            } else if matches!(field, Edit::Name) {
                                Role::Body
                            } else {
                                Role::Code
                            },
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    )
                    .child(icon("right", MUTED, 13.)),
            );
        }
        panel
    }

    fn host_network(&self, draft: &Draft, cx: &Cx) -> Div {
        let color = if draft.network { GOLD } else { GREEN };
        row()
            .gap(px(8.))
            .child(
                self.host_button(
                    "host-network",
                    Action::Network,
                    if draft.network {
                        "允许联网"
                    } else {
                        "禁用网络"
                    },
                    color,
                    cx,
                )
                .child(icon("shield", color, 14.)),
            )
            .child(label("仅此容器，点击切换", MUTED, Role::Hint).whitespace_normal())
    }

    pub(super) fn host_editor(&self, draft: &Draft, cx: &Cx) -> Div {
        let panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("folder", BLUE, 16.))
                    .child(heading("绑定项目或 Worktree")),
            )
            .child(self.host_projects(draft, cx))
            .child(label(draft.root.display().to_string(), SUB, Role::Code).whitespace_normal())
            .child(label("运行环境", SUB, Role::Emphasis))
            .child(self.host_kinds(draft, cx));
        let mut panel = self.host_inputs(panel, draft, cx);
        if draft.kind == Kind::Cloud {
            let example = tr!(
                "示例  {0}",
                r#"["/opt/tools/sandbox", "--project", "{root}", "--cli", "{agent}"]"#
            );
            let hint = "启动器应安装在项目外。程序内容变化后需要重新添加目标。登录信息请交给服务商的原生登录流程。";
            panel = panel
                .child(label(example, BLUE, Role::Code).whitespace_normal())
                .child(label(hint, SUB, Role::Hint).whitespace_normal());
        }
        if draft.kind == Kind::Docker {
            panel = panel.child(self.host_network(draft, cx));
        }
        panel = panel
            .child(label(info(draft.kind, draft.network), SUB, Role::Hint).whitespace_normal());
        col()
            .gap(px(14.))
            .flex_shrink_0()
            .child(
                row()
                    .gap(px(9.))
                    .child(label("添加运行目标", MAIN, Role::Page).truncate())
                    .child(grow())
                    .child(self.host_button("host-cancel", Action::Close, "取消", SUB, cx)),
            )
            .child(panel)
            .child(
                row()
                    .gap(px(9.))
                    .child(
                        label("保存后仍需手动连接。", MUTED, Role::Hint)
                            .whitespace_normal()
                            .flex_1(),
                    )
                    .child(self.host_main("host-save", Action::Save, "保存目标", cx)),
            )
    }
}
