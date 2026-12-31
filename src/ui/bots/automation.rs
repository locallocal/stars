use super::*;

impl Workspace {
    pub(super) fn bots_schedules(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        let state = &self.bots;
        if state.count() == 0 {
            body = body.child(info(
                "clock",
                "还没有自动任务",
                "先新建一位星使，再选择定时或事件触发。",
            ));
        } else {
            body = body.child(self.bot_create_schedule(cx));
            for plan in &state.data.plans {
                body = body.child(self.bot_schedule_card(plan, cx));
            }
        }
        body
    }

    fn schedule_targets(&self, target: &Bot, cx: &Cx) -> Div {
        let mut bots = row().flex_wrap().gap(px(5.));
        for b in &self.bots.data.bots {
            bots = bots.child(
                self.bot_btn(
                    ("schedule-bot", b.id as usize),
                    Action::Target(b.id),
                    format!("@{}", b.name),
                    if b.id == target.id { GOLD } else { SUB },
                    cx,
                )
                .when(b.id == target.id, |d| d.bg(rgb(0x36291e))),
            );
        }
        bots
    }

    fn schedule_option(
        &self,
        key: &'static str,
        title: &'static str,
        rule: String,
        cx: &Cx,
    ) -> Stateful<Div> {
        let active = self.bots.selected_rule() == rule;
        self.bot_btn(
            key,
            Action::Rule(rule),
            title,
            if active { BLUE } else { SUB },
            cx,
        )
        .when(active, |d| d.bg(rgb(0x123043)))
    }

    fn schedule_rules(&self, cx: &Cx) -> Div {
        row()
            .flex_wrap()
            .gap(px(5.))
            .children(
                schedule::PRESETS
                    .into_iter()
                    .map(|(key, title, rule)| self.schedule_option(key, title, rule.into(), cx)),
            )
            .child(self.bot_btn("schedule-cron", Action::Cron, "自定义 Cron", MAIN, cx))
            .child(self.bot_btn("schedule-rrule", Action::Rrule, "RRULE", MAIN, cx))
    }

    fn schedule_events(&self, cx: &Cx) -> Div {
        row().flex_wrap().gap(px(5.)).children(
            schedule::TRIGGERS.into_iter().map(|(kind, title)| {
                self.schedule_option(kind, title, format!("event:{kind}"), cx)
            }),
        )
    }

    fn bot_create_schedule(&self, cx: &Cx) -> Div {
        let Some(target) = self.bots.target() else {
            return card();
        };
        let current = self.bots.selected_rule();
        let event = current.starts_with("event:");
        let filter = if event {
            self.bots.filter.clone()
        } else {
            String::new()
        };
        let mut panel = card()
            .child(title("新建自动化"))
            .child(self.schedule_targets(target, cx))
            .child(
                label(
                    format!(
                        "{}  ·  {}",
                        preset(&target.agent).name,
                        target.root.display()
                    ),
                    SUB,
                    Role::Code,
                )
                .truncate(),
            )
            .child(label("按时间  ·  系统时区", SUB, Role::Emphasis))
            .child(self.schedule_rules(cx))
            .child(label("按事件  ·  由本地入口触发", SUB, Role::Emphasis))
            .child(self.schedule_events(cx));
        if event {
            panel = panel.child(
                row()
                    .gap(px(8.))
                    .child(self.bot_btn("schedule-match", Action::Filter, "事件筛选词", BLUE, cx))
                    .child(
                        label(
                            if filter.is_empty() {
                                "匹配此类型的所有事件".ui_text()
                            } else {
                                filter.clone().into()
                            },
                            SUB,
                            Role::Hint,
                        )
                        .truncate(),
                    ),
            );
        }
        panel
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("clock", BLUE, 15.))
                    .child(label(current.to_owned(), MAIN, Role::Code).truncate())
                    .child(grow())
                    .child(self.bot_main(
                        "schedule-goal",
                        Action::Goal(target.id, current.into(), filter),
                        "填写指令",
                        cx,
                    )),
            )
            .child(deck_text(
                "仅在 Stars 打开且星使启用时触发。离线期间错过的任务不会补发。",
                MUTED,
            ))
    }

    fn bot_schedule_card(&self, p: &Plan, cx: &Cx) -> Div {
        let id = p.id as usize;
        let Some(bot) = self.bots.data.bot(p.bot) else {
            return card();
        };
        let enabled = p.enabled && bot.enabled;
        let status = if !p.enabled {
            "已停用".ui_text().to_string()
        } else if !bot.enabled {
            "星使已暂停".ui_text().to_string()
        } else {
            p.next.map_or_else(
                || "等待事件".ui_text().to_string(),
                |t| tr!("下次 {0}", schedule::time(t)),
            )
        };
        let mut panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("clock", if enabled { GREEN } else { MUTED }, 16.))
                    .child(title(format!(
                        "@{}  ·  {}",
                        bot.name,
                        schedule_title(schedule::label(&p.rule))
                    )))
                    .child(grow())
                    .child(label(format!("#{id}"), MUTED, Role::Key))
                    .child(pill(status, if enabled { GREEN } else { MUTED })),
            )
            .child(deck_text(cut(&p.goal, 250), MAIN));
        if !p.filter.is_empty() {
            panel = panel.child(deck_text(tr!("事件包含「{0}」", p.filter), BLUE));
        }
        if !p.note.is_empty() {
            let time = p.last.map(schedule::time).unwrap_or_default();
            panel = panel.child(deck_text(format!("{time}  {}", bot_notice(&p.note)), SUB));
        }
        panel.child(
            row()
                .flex_wrap()
                .gap(px(6.))
                .child(self.bot_btn(
                    ("plan-now", id),
                    Action::Ask(Change::Fire(p.id)),
                    "运行一次",
                    BLUE,
                    cx,
                ))
                .child(self.bot_btn(
                    ("plan-toggle", id),
                    Action::Apply(Change::Enable(p.id, !p.enabled)),
                    if p.enabled { "暂停" } else { "启用" },
                    SUB,
                    cx,
                ))
                .child(self.bot_btn(
                    ("plan-copy", id),
                    Action::Copy(p.goal.clone()),
                    "复制指令",
                    SUB,
                    cx,
                ))
                .child(self.bot_btn(
                    ("plan-remove", id),
                    Action::Ask(Change::Remove(p.id)),
                    "移除",
                    RED,
                    cx,
                )),
        )
    }
}
