use super::*;

impl Workspace {
    pub(super) fn host_detail(&self, config: Option<&Config>, width: f32, cx: &Cx) -> Div {
        let id = config.map(|c| c.id);
        let title = config.map_or_else(|| "本机终端".ui_text(), |c| c.name.clone().into());
        let (status, tone) = self.host_status(id);
        let overview = card().child(
            row()
                .gap(px(9.))
                .child(icon(
                    if id.is_none() { "cpu" } else { "hosts" },
                    config.map_or(NAV_ACCENT, |c| ink(c.kind)),
                    17.,
                ))
                .child(fitted_label(title, MAIN, Role::Heading))
                .when_some(config, |d, c| d.child(tag(c.kind.title())))
                .child(dot(tone))
                .child(label(status, tone, Role::Badge)),
        );
        let view = col().flex_none().gap(px(deck::GAP)).min_w_0();
        let view = if let Some(cfg) = config {
            view.child(self.host_config(overview, cfg, cx))
                .child(self.host_launch(cfg, cx))
        } else {
            self.local_host(view, overview, width, cx)
        };
        view.child(self.host_sessions(id, cx))
    }

    fn host_config(&self, overview: Div, cfg: &Config, cx: &Cx) -> Div {
        let mut details = overview
            .child(label("环境", MUTED, Role::Caption))
            .child(label(cfg.target.clone(), MAIN, Role::Code).whitespace_normal());
        if let Some(root) = self.root() {
            details = details
                .child(label("项目", MUTED, Role::Caption))
                .child(label(root.display().to_string(), MAIN, Role::Code).whitespace_normal());
            if cfg.kind.remote() {
                if let Some((dir, session)) = cfg.mappings.get(&root) {
                    if !dir.is_empty() {
                        details = details
                            .child(label("远端目录", MUTED, Role::Caption))
                            .child(label(dir.clone(), SUB, Role::Code).whitespace_normal());
                    }
                    if !session.is_empty() {
                        details = details
                            .child(label("远端会话", MUTED, Role::Caption))
                            .child(label(session.clone(), SUB, Role::Code).whitespace_normal());
                    }
                } else {
                    details = details.child(deck_text("请先在运行环境中设置项目目录映射", GOLD));
                }
            }
        }
        let mut actions = row().gap(px(6.)).flex_wrap();
        if cfg.kind.remote() && !self.roots.is_empty() {
            actions = actions.child(self.host_button(
                "host-map",
                Action::Map(cfg.id),
                "项目目录映射",
                NAV_ACCENT,
                cx,
            ));
        }
        if cfg.kind != Kind::Cloud {
            let scan = self.hosts.scanning.contains(&cfg.id);
            let on = self.hosts.watching.contains(&cfg.id);
            actions = actions.child(self.host_button(
                "host-detect",
                Action::Detect(cfg.id),
                if scan { "正在检测" } else { "检测 Agent" },
                if scan { MUTED } else { BLUE },
                cx,
            ));
            actions = actions.child(self.host_button(
                "host-watch",
                Action::Watch(cfg.id),
                if on { "停止监控" } else { "开始监控" },
                BLUE,
                cx,
            ));
        }
        actions = actions
            .child(self.host_button(
                "host-copy",
                Action::Duplicate(cfg.id),
                "复制为新环境",
                SUB,
                cx,
            ))
            .child(grow())
            .child(self.host_button("host-remove", Action::Remove(cfg.id), "移除", RED, cx));
        details = details.child(actions);
        if let Some(agents) = self.hosts.detected.get(&cfg.id) {
            let mut found = row().gap(px(6.)).flex_wrap().child(label(
                tr!("已检测到 {0} / {1}", agents.len(), AGENTS.len()),
                SUB,
                Role::Caption,
            ));
            for agent in agents {
                let p = preset(agent);
                found = found.child(tag(p.name));
            }
            details = details.child(found);
        }
        if let Some(e) = self.hosts.failures.get(&cfg.id) {
            details = details.child(deck_text(e.clone(), GOLD));
        } else if self.hosts.watching.contains(&cfg.id) {
            details = details.child(self.host_metrics(Some(cfg.id)));
        }
        details
    }

    fn host_launch(&self, cfg: &Config, cx: &Cx) -> Div {
        let Some(root) = self.root() else {
            return card().child(deck_text("请先打开一个项目", SUB));
        };
        if cfg.kind.remote() && !cfg.mappings.contains_key(&root) {
            return card().child(deck_text(info(cfg.kind, cfg.network), SUB));
        }
        let reconnect = cfg
            .mappings
            .get(&root)
            .is_some_and(|(_, s)| reconnect(cfg.kind, s));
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
                    self.page_secondary(
                        ("host-agent", idx),
                        Act::Hosts(Action::Launch(cfg.id, p.id)),
                        cx,
                    )
                    .child(p.icon(15.))
                    .child(label(p.name, MAIN, Role::Body)),
                );
            }
            start = start.child(options).child(deck_text(
                "程序需已安装在所选环境中。连接时不会自动发送提示词或本机账号凭据。",
                MUTED,
            ));
        }
        start
    }

    fn local_host(&self, view: Div, overview: Div, width: f32, cx: &Cx) -> Div {
        let mut local = overview
            .child(label("系统资源", SUB, Role::Caption))
            .child(self.host_metrics(None));
        let action = if let Some(root) = self.root() {
            local =
                local.child(label(root.display().to_string(), SUB, Role::Code).whitespace_normal());
            self.page_secondary("host-local", Act::Hosts(Action::OpenEnvironment(None)), cx)
                .child(icon("terminal", NAV_ACCENT, 15.))
                .child(label("本地启动程序", NAV_ACCENT, Role::Emphasis))
        } else {
            self.page_secondary("host-local-open", Act::Open, cx)
                .child(icon("folder", NAV_ACCENT, 15.))
                .child(label("打开本地项目", NAV_ACCENT, Role::Emphasis))
        };
        local = local.child(row().child(action));
        let options = "用 SSH 登录开发机，连接可持续运行的 starsd 会话，或将项目目录带入临时 Docker 容器和自定义云沙箱。";
        let scope = "同一工作区的项目可共享环境。远端目录按项目分别设置。";
        let show_art = px(width) >= Role::Body.width_for(42) + px(402.);
        let guide = deck::intro()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(9.))
                    .child(heading("在其他环境工作"))
                    .child(deck_text(options, SUB))
                    .child(label(scope, SUB, Role::Hint).whitespace_normal()),
            )
            .when(show_art, |d| d.child(art::illustration()));
        view.child(local).child(guide)
    }

    fn host_sessions(&self, id: Option<i64>, cx: &Cx) -> Div {
        let active: Vec<_> = self.host_active(id).collect();
        let mut sessions = card().child(
            row()
                .gap(px(8.))
                .child(deck_title("活动终端").flex_shrink_0())
                .child(tag(active.len().to_string())),
        );
        if active.is_empty() {
            sessions = sessions.child(label("暂无活动终端", MUTED, Role::Hint));
        }
        for s in active {
            let p = preset(&s.agent);
            sessions = sessions.child(
                layout::Sidebar::interactive(
                    self.plain_button(("host-session", s.id as usize), Act::Session(s.id), cx),
                    false,
                )
                .h(deck::button_height() + px(4.))
                .child(p.icon(16.))
                .child(label(p.name, MAIN, Role::Body))
                .child(fitted_label(name(&s.root), SUB, Role::Hint))
                .child(keycap(format!("#{}", s.id)))
                .child(icon("right", MUTED, 13.)),
            );
        }
        sessions
    }

    pub(super) fn host_confirm(&self, cfg: &Config, change: Pending, cx: &Cx) -> Stateful<Div> {
        let review = self
            .hosts
            .review
            .as_ref()
            .filter(|_| matches!(change, Pending::Launch(..)));
        let (title, action, hint) = match change {
            Pending::Launch(_, agent) => (
                if review.is_some_and(|draft| reconnect(cfg.kind, &draft.session)) {
                    "连接已有会话".ui_text().to_string()
                } else {
                    tr!("启动 {0}", preset(agent).name)
                },
                "确认连接",
                info(cfg.kind, cfg.network),
            ),
            Pending::Detect(_) => (
                "检测 Agent".ui_text().to_string(),
                "检测 Agent",
                if cfg.kind == Kind::Docker {
                    "启动只读、断网的临时容器检查命令路径，不挂载项目。"
                } else {
                    "通过已受信任的 SSH 连接检查命令路径，不会启动 Agent。"
                },
            ),
            Pending::Watch(_) => (
                "开始监控".ui_text().to_string(),
                "开始监控",
                if cfg.kind == Kind::Docker {
                    "每 15 秒向本机 Docker 查询该环境在本次运行中创建的容器资源。停止监控或退出 Stars 即结束。"
                } else {
                    "将每 15 秒建立只读 SSH 连接，读取 Linux 的 CPU 与内存计数。仅使用已受信任的主机和非交互式登录。监控设置不会跨重启保留。"
                },
            ),
            Pending::Remove(_) => (
                "移除环境".ui_text().to_string(),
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
            .when_some(review, |body, d| {
                body.child(label(d.root.display().to_string(), SUB, Role::Code).whitespace_normal())
            })
            .child(label(cfg.target.clone(), MAIN, Role::Code).whitespace_normal());
        if let Some(draft) = review {
            if !draft.directory.is_empty() {
                body =
                    body.child(label(draft.directory.clone(), SUB, Role::Code).whitespace_normal());
            }
            if !draft.session.is_empty() {
                body = body.child(deck_text(
                    format!("{}  {}", "会话".ui_text(), draft.session),
                    BLUE,
                ));
            }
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
