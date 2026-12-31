use super::*;

impl Workspace {
    pub(super) fn host_detail(&self, config: Option<&Config>, cx: &Cx) -> Div {
        let id = config.map(|c| c.id);
        let title = config.map_or_else(|| "本机终端".ui_text(), |c| c.name.clone().into());
        let (status, tone) = self.host_status(id);
        let mut view = col().flex_shrink_0().gap(px(14.)).min_w_0().child(
            row()
                .gap(px(9.))
                .child(icon(
                    if id.is_none() { "cpu" } else { "hosts" },
                    config.map_or(GOLD, |c| ink(c.kind)),
                    20.,
                ))
                .child(label(title, MAIN, Role::Page).truncate())
                .child(tag(config.map_or("Local", |c| c.kind.title())))
                .child(grow())
                .child(dot(tone))
                .child(label(status, tone, Role::Badge))
                .child(self.glyph("host-refresh", "reload", Act::Hosts(Action::Refresh), cx)),
        );
        if let Some(cfg) = config {
            view = view
                .child(self.host_config(cfg, cx))
                .child(self.host_launch(cfg, cx));
        } else {
            view = self.local_host(view, cx);
        }
        view.child(self.host_sessions(id, cx))
    }

    fn host_config(&self, cfg: &Config, cx: &Cx) -> Div {
        let mut details = card()
            .child(label("绑定工作目录", MUTED, Role::Caption))
            .child(label(cfg.root.display().to_string(), MAIN, Role::Code).whitespace_normal())
            .child(label("目标", MUTED, Role::Caption))
            .child(label(cfg.target.clone(), MAIN, Role::Code).whitespace_normal());
        if !cfg.directory.is_empty() {
            details = details
                .child(label("远端目录", MUTED, Role::Caption))
                .child(label(cfg.directory.clone(), SUB, Role::Code).whitespace_normal());
        }
        if cfg.kind == Kind::Starsd {
            details = details.child(deck_text(
                format!("{}  {}", "远端会话".ui_text(), cfg.session),
                BLUE,
            ));
        }
        let mut actions = row().gap(px(6.)).flex_wrap();
        if cfg.kind != Kind::Cloud {
            let on = self.hosts.watching.contains(&cfg.id);
            actions = actions.child(self.host_button(
                "host-watch",
                Action::Watch(cfg.id),
                if on { "停止采样" } else { "监测资源" },
                BLUE,
                cx,
            ));
        }
        actions = actions
            .child(self.host_button(
                "host-copy",
                Action::Duplicate(cfg.id),
                "复制为新目标",
                SUB,
                cx,
            ))
            .child(grow())
            .child(self.host_button("host-remove", Action::Remove(cfg.id), "移除", RED, cx));
        details = details.child(actions);
        if let Some(e) = self.hosts.failures.get(&cfg.id) {
            details = details.child(deck_text(e.clone(), GOLD));
        } else if self.hosts.watching.contains(&cfg.id) {
            details = details.child(self.host_metrics(Some(cfg.id)));
        }
        details
    }

    fn host_launch(&self, cfg: &Config, cx: &Cx) -> Div {
        let reconnect = reconnect(cfg.kind, &cfg.session);
        let mut start = card()
            .child(heading(if reconnect {
                "恢复远端会话"
            } else {
                "在此环境启动"
            }))
            .child(label(info(cfg.kind, cfg.network), SUB, Role::Hint).whitespace_normal());
        if reconnect {
            start = start.child(self.host_main(
                "starsd-resume",
                Action::Launch(cfg.id, "shell"),
                "连接指定会话",
                cx,
            ));
        } else {
            let mut options = row().flex_wrap().gap(px(7.));
            for (idx, p) in programs().enumerate() {
                options = options.child(
                    self.button(
                        ("host-agent", idx),
                        Act::Hosts(Action::Launch(cfg.id, p.id)),
                        cx,
                    )
                    .bg(rgb(RAISED))
                    .h(px(34.))
                    .child(p.icon(15.))
                    .child(label(p.name, MAIN, Role::Body)),
                );
            }
            start = start.child(options).child(deck_text(
                "程序需已安装在目标环境中。连接时不会自动发送提示词或本机账号凭据。",
                MUTED,
            ));
        }
        start
    }

    fn local_host(&self, view: Div, cx: &Cx) -> Div {
        let mut local = card()
            .child(heading("本机资源"))
            .child(self.host_metrics(None));
        if let Some(root) = self.root() {
            local = local
                .child(label(root.display().to_string(), SUB, Role::Code).whitespace_normal())
                .child(
                    self.button("host-local", Act::New, cx)
                        .bg(rgb(RAISED))
                        .child(icon("terminal", GOLD, 14.))
                        .child(label("本机启动器", GOLD, Role::Emphasis)),
                );
        } else {
            local = local.child(
                self.button("host-local-open", Act::Open, cx)
                    .bg(rgb(RAISED))
                    .child(icon("folder", GOLD, 14.))
                    .child(label("打开本地项目", GOLD, Role::Emphasis)),
            );
        }
        let options = "用 SSH 登录开发机，连接可持续运行的 starsd 会话，或将工作树带入临时 Docker 容器和自定义云沙箱。";
        let scope = "每个运行目标只绑定一个项目或工作树。默认启动和自动化保持本机运行。";
        view.child(local).child(
            card()
                .child(heading("在其他环境工作"))
                .child(deck_text(options, SUB))
                .child(label(scope, MUTED, Role::Hint).whitespace_normal()),
        )
    }

    fn host_sessions(&self, id: Option<i64>, cx: &Cx) -> Div {
        let active: Vec<_> = self.host_active(id).collect();
        let mut sessions = card().child(
            row()
                .gap(px(8.))
                .child(heading("活动终端"))
                .child(tag(active.len().to_string())),
        );
        if active.is_empty() {
            sessions = sessions.child(label("暂无活动终端", MUTED, Role::Hint));
        }
        for s in active {
            let p = preset(&s.agent);
            sessions = sessions.child(
                self.button(("host-session", s.id as usize), Act::Session(s.id), cx)
                    .h(px(35.))
                    .child(p.icon(16.))
                    .child(label(p.name, MAIN, Role::Body))
                    .child(label(name(&s.root), SUB, Role::Hint).truncate())
                    .child(grow())
                    .child(keycap(format!("#{}", s.id)))
                    .child(icon("right", MUTED, 13.)),
            );
        }
        sessions
    }

    pub(super) fn host_confirm(&self, cfg: &Config, change: Pending, cx: &Cx) -> Stateful<Div> {
        let (title, action, hint) = match change {
            Pending::Launch(_, agent) => (
                if reconnect(cfg.kind, &cfg.session) {
                    "连接已有会话".ui_text().to_string()
                } else {
                    format!("{} {}", "启动".ui_text(), preset(agent).name)
                },
                "确认连接",
                info(cfg.kind, cfg.network),
            ),
            Pending::Watch(_) => (
                "监测资源".ui_text().to_string(),
                "开始采样",
                if cfg.kind == Kind::Docker {
                    "每 15 秒向本机 Docker 查询该目标在本次运行中创建的容器资源。停止采样或退出 Stars 即结束。"
                } else {
                    "将每 15 秒建立只读 SSH 连接，读取 Linux 的 CPU 与内存计数。仅使用已受信任的主机和非交互式登录。采样设置不会跨重启保留。"
                },
            ),
            Pending::Remove(_) => (
                "移除目标".ui_text().to_string(),
                "移除",
                "不更改项目和远端资源。原先绑定的终端记录会保留，无法再从旧记录重连。",
            ),
        };
        let mut body = col()
            .gap(px(8.))
            .child(heading(format!(
                "{} · {}",
                cfg.kind.title().ui_text(),
                cfg.name
            )))
            .child(label(cfg.root.display().to_string(), SUB, Role::Code).whitespace_normal())
            .child(label(cfg.target.clone(), MAIN, Role::Code).whitespace_normal());
        if !cfg.directory.is_empty() {
            body = body.child(label(cfg.directory.clone(), SUB, Role::Code).whitespace_normal());
        }
        if cfg.kind == Kind::Starsd {
            body = body.child(deck_text(
                format!("{}  {}", "会话".ui_text(), cfg.session),
                BLUE,
            ));
        }
        deck_overlay("host-confirm-overlay").child(
            card()
                .w(px(470.))
                .max_w(relative(0.94))
                .max_h(relative(0.9))
                .gap(px(16.))
                .child(label(title, MAIN, Role::Heading))
                .child(
                    div()
                        .id("host-confirm-body")
                        .overflow_y_scroll()
                        .max_h(px(256.))
                        .child(body),
                )
                .child(deck_text(hint, GOLD))
                .child(
                    row()
                        .gap(px(8.))
                        .child(grow())
                        .child(self.host_button("host-back", Action::Cancel, "取消", SUB, cx))
                        .child(self.host_main("host-confirm", Action::Confirm, action, cx)),
                ),
        )
    }
}
