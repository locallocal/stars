use super::*;

impl Workspace {
    pub(super) fn bots_team(
        &self,
        mut body: Stateful<Div>,
        needs: usize,
        cx: &Cx,
    ) -> Stateful<Div> {
        let state = &self.bots;
        if state.adding || state.count() == 0 {
            body = body.child(self.bot_create(cx));
        }
        if needs > 0 {
            body = body.child(
                self.button("bot-unresolved", Act::Bots(Action::Inbox), cx)
                    .bg(rgb(0x30251b))
                    .h(px(40.))
                    .child(dot(GOLD))
                    .child(label(
                        format!("{needs} 条请求等待处理"),
                        GOLD,
                        Role::Emphasis,
                    ))
                    .child(grow())
                    .child(label("查看收件箱", GOLD, Role::Body))
                    .child(icon("right", GOLD, 15.)),
            );
        }
        for bot in &state.data.bots {
            body = body.child(self.bot_card(bot, cx));
        }
        body
    }

    fn bot_create(&self, cx: &Cx) -> Div {
        let mut view = card()
            .gap(px(14.))
            .child(title("选择星使使用的 Agent"))
            .child(deck_text(
                "每位星使拥有独立的角色和长期记忆。派发时在绑定项目中启动原生 CLI。",
                SUB,
            ));
        let Some(root) = self.root() else {
            return view.child(
                self.button("bot-open", Act::Open, cx)
                    .child(icon("folder", GOLD, 16.))
                    .child(label("打开本地项目", GOLD, Role::Emphasis)),
            );
        };
        view = view.child(
            row()
                .gap(px(7.))
                .child(icon("folder", BLUE, 15.))
                .child(label(root.display().to_string(), SUB, Role::Code).truncate())
                .child(grow())
                .child(icon("profile", SUB, 14.))
                .child(label(self.profile_label(self.profile), SUB, Role::Hint)),
        );
        let mut choices = row().gap(px(7.)).flex_wrap();
        for p in AGENTS {
            let ready = self.launcher.available.contains(&p.id);
            let action = if ready {
                Act::Bots(Action::Choose(p.id))
            } else {
                Act::Modal(Dialog::Programs)
            };
            choices = choices.child(
                self.button(p.id, action, cx)
                    .h(px(35.))
                    .rounded(px(7.))
                    .bg(rgb(RAISED))
                    .child(p.icon(16.))
                    .child(label(p.name, if ready { MAIN } else { MUTED }, Role::Body))
                    .child(if ready { dot(GREEN) } else { dot(LINE) }),
            );
        }
        view.child(choices).child(label(
            "灰色表示未检测到程序，点击可配置路径。",
            MUTED,
            Role::Hint,
        ))
    }

    fn bot_controls(&self, b: &Bot, active: Option<&Record>, cx: &Cx) -> Div {
        let id = b.id as usize;
        let mut actions = row().flex_wrap().gap(px(6.));
        if b.enabled && active.is_none() {
            actions =
                actions.child(self.bot_main(("bot-run", id), Action::Run(b.id), "派发任务", cx));
        } else if let Some(j) = active {
            if j.waiting() {
                actions =
                    actions.child(self.bot_main(("bot-answer", id), Action::Inbox, "处理请求", cx));
            }
            if let Some(session) = j.session {
                actions = actions.child(
                    self.button(("bot-live", id), Act::Session(session), cx)
                        .child(icon("terminal", BLUE, 14.))
                        .child(label("打开会话", BLUE, Role::Body)),
                );
            }
        }
        for (key, doc) in [
            ("bot-soul", Document::Soul),
            ("bot-memory", Document::Memory),
        ] {
            actions = actions.child(self.bot_btn(
                (key, id),
                Action::Read(b.id, doc),
                doc.name(),
                MAIN,
                cx,
            ));
            if let Some(text) = self.bots.unsaved.get(&(b.id, doc)) {
                actions = actions.child(self.bot_btn(
                    SharedString::from(format!("bot-draft-{id}-{key}")),
                    Action::Copy(text.clone()),
                    format!("复制 {} 未保存草稿", doc.name()),
                    GOLD,
                    cx,
                ));
            }
        }
        actions = actions
            .child(self.bot_btn(
                ("bot-plans", id),
                Action::Target(b.id),
                "添加计划",
                BLUE,
                cx,
            ))
            .child(self.bot_btn(
                ("bot-home", id),
                Action::Copy(b.home.display().to_string()),
                "复制目录",
                SUB,
                cx,
            ))
            .child(self.bot_btn(
                ("bot-toggle", id),
                Action::Apply(Change::Toggle(b.id, !b.enabled)),
                if b.enabled { "暂停" } else { "恢复" },
                SUB,
                cx,
            ));
        if !b.enabled && active.is_none() {
            actions = actions.child(self.bot_btn(
                ("bot-archive", id),
                Action::Ask(Change::Archive(b.id)),
                "归档",
                RED,
                cx,
            ));
        }
        actions
    }

    fn bot_card(&self, b: &Bot, cx: &Cx) -> Div {
        let id = b.id as usize;
        let agent = preset(&b.agent);
        let latest = self.bots.data.jobs.iter().find(|j| j.bot == b.id);
        let active = latest.filter(|j| j.active());
        let (status, ink) = if let Some(j) = active {
            (j.label(), tone(j))
        } else if !b.enabled {
            ("已暂停", MUTED)
        } else {
            ("就绪", GREEN)
        };
        let mut card = card()
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        row()
                            .size(px(36.))
                            .justify_center()
                            .bg(rgb(CODE))
                            .rounded(px(9.))
                            .child(agent.icon(20.)),
                    )
                    .child(
                        col()
                            .min_w_0()
                            .gap(px(2.))
                            .child(title(format!("@{}", b.name)))
                            .child(
                                label(
                                    format!("{}  ·  {}", agent.name, self.profile_label(b.profile)),
                                    SUB,
                                    Role::Caption,
                                )
                                .truncate(),
                            ),
                    )
                    .child(grow())
                    .child(label(format!("#{id}"), MUTED, Role::Key))
                    .child(pill(status, ink)),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(icon("folder", MUTED, 14.))
                    .child(label(b.root.display().to_string(), SUB, Role::Code).truncate()),
            );
        if let Some(job) = latest {
            card = card.child(
                row().gap(px(7.)).child(dot(tone(job))).child(
                    label(
                        format!(
                            "{}  ·  {}",
                            schedule::time(job.started),
                            line(&job.goal, 90)
                        ),
                        SUB,
                        Role::Hint,
                    )
                    .truncate(),
                ),
            );
        }
        card.child(self.bot_controls(b, active, cx))
    }
}
