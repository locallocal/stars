use super::*;

fn trigger_heading(symbol: &'static str, text: &'static str) -> Div {
    row()
        .gap(px(7.))
        .child(icon(symbol, SUB, 15.))
        .child(label(text, MAIN, Role::Emphasis).whitespace_normal())
}

pub(super) fn rule_summary(rule: &str) -> String {
    let label = schedule::label(rule);
    if label == rule {
        rule.to_owned()
    } else {
        format!("{}  ·  {rule}", schedule_title(label))
    }
}

impl Workspace {
    pub(super) fn bots_schedules(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        let state = &self.bots;
        let Some(target) = state.target() else {
            return body.child(
                info(
                    "clock",
                    "暂无自动化",
                    "先创建一个助手，再选择定时或事件触发。",
                )
                .child(self.bot_main(
                    "schedule-add-bot",
                    Action::New,
                    "新建助手",
                    cx,
                )),
            );
        };
        body = body.child(self.bot_create_schedule(target, cx));
        for plan in &state.data.plans {
            if let Some(bot) = state.data.bot(plan.bot) {
                body = body.child(self.bot_schedule_card(plan, bot, cx));
            }
        }
        body
    }

    fn schedule_targets(&self, target: &Bot, cx: &Cx) -> Div {
        let mut bots = row().flex_wrap().gap(px(8.));
        for b in self.bots.assistants() {
            bots = bots.child(self.bot_member_button(
                ("schedule-bot", b.id as usize),
                b,
                Action::Target(b.id),
                b.id == target.id,
                cx,
            ));
        }
        col().gap(px(10.)).child(bots).child(
            row()
                .gap(px(7.))
                .child(icon("folder", MUTED, 15.))
                .child(fitted_label(
                    self.assignment_root()
                        .map(|root| root.display().to_string())
                        .unwrap_or_default(),
                    SUB,
                    Role::Code,
                ))
                .child(icon("profile", MUTED, 15.))
                .child(
                    label(self.bot_profile_name(target), SUB, Role::Hint)
                        .max_w(relative(0.36))
                        .truncate(),
                )
                .when(!target.enabled, |d| d.child(pill("助手已暂停", MUTED))),
        )
    }

    fn schedule_option(
        &self,
        key: &'static str,
        title: &'static str,
        action: Action,
        active: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        let button = self
            .plain_button(key, Act::Bots(action), cx)
            .debug_selector(move || format!("bot-rule-{key}"))
            .h(button_height())
            .border_1()
            .border_color(rgb(if active { NAV_ACCENT } else { BORDER }))
            .bg(rgb(RAISED))
            .child(label(
                title,
                if active { NAV_ACCENT } else { SUB },
                Role::Body,
            ));
        layout::Sidebar::interactive(button, active)
    }

    fn schedule_rules(&self, cx: &Cx) -> Div {
        let current = self.bots.selected_rule();
        let rrule = current.starts_with("RRULE:");
        let custom = !rrule
            && !current.starts_with("event:")
            && !schedule::PRESETS
                .iter()
                .any(|(_, _, rule)| *rule == current);
        row()
            .flex_wrap()
            .gap(px(7.))
            .children(schedule::PRESETS.into_iter().map(|(key, title, rule)| {
                self.schedule_option(key, title, Action::Rule(rule.into()), current == rule, cx)
            }))
            .child(self.schedule_option("schedule-cron", "自定义 Cron", Action::Cron, custom, cx))
            .child(self.schedule_option("schedule-rrule", "RRULE", Action::Rrule, rrule, cx))
    }

    fn schedule_events(&self, cx: &Cx) -> Div {
        let selected = self.bots.selected_rule().strip_prefix("event:");
        row()
            .flex_wrap()
            .gap(px(7.))
            .children(schedule::TRIGGERS.into_iter().map(|(kind, title)| {
                self.schedule_option(
                    kind,
                    title,
                    Action::Rule(format!("event:{kind}")),
                    selected == Some(kind),
                    cx,
                )
            }))
    }

    fn bot_create_schedule(&self, target: &Bot, cx: &Cx) -> Div {
        let current = self.bots.selected_rule();
        let event = current.starts_with("event:");
        let filter = if event {
            self.bots.filter.clone()
        } else {
            String::new()
        };
        let mut panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("clock", NAV_ACCENT, 17.))
                    .child(title("新建自动化")),
            )
            .child(self.schedule_targets(target, cx))
            .child(div().h(px(1.)).bg(rgb(BORDER)))
            .child(trigger_heading("clock", "按时间  ·  系统时区"))
            .child(self.schedule_rules(cx))
            .child(trigger_heading("activity", "按事件  ·  由本地入口触发"))
            .child(self.schedule_events(cx));
        if event {
            panel = panel.child(
                row()
                    .gap(px(8.))
                    .child(self.bot_btn("schedule-match", Action::Filter, "事件筛选词", BLUE, cx))
                    .child(fitted_label(
                        if filter.is_empty() {
                            "匹配此类型的所有事件".ui_text()
                        } else {
                            filter.clone().into()
                        },
                        SUB,
                        Role::Hint,
                    )),
            );
        }
        panel
            .child(
                row()
                    .gap(px(12.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(CODE))
                    .child(icon(
                        if event { "activity" } else { "clock" },
                        NAV_ACCENT,
                        16.,
                    ))
                    .child(
                        label(rule_summary(current), MAIN, Role::Code)
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal(),
                    )
                    .child(
                        self.bot_main(
                            "schedule-goal",
                            Action::Goal(target.id, current.into(), filter),
                            "填写指令",
                            cx,
                        )
                        .debug_selector(|| "schedule-goal".into()),
                    ),
            )
            .child(deck_text(
                "仅在 Stars 打开且助手启用时触发。离线期间错过的任务不会补发。",
                SUB,
            ))
    }

    fn bot_schedule_card(&self, p: &Plan, bot: &Bot, cx: &Cx) -> Div {
        let id = p.id as usize;
        let enabled = p.enabled && bot.enabled;
        let status = if !p.enabled {
            "已停用".ui_text().to_string()
        } else if !bot.enabled {
            "助手已暂停".ui_text().to_string()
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
                    .child(preset(&bot.agent).icon(19.))
                    .child(title(format!("@{}", bot.name)).flex_1())
                    .child(label(format!("#{id}"), MUTED, Role::Key).flex_none())
                    .child(pill(status, if enabled { GREEN } else { MUTED })),
            )
            .child(
                trigger_heading(
                    if p.rule.starts_with("event:") {
                        "activity"
                    } else {
                        "clock"
                    },
                    "自动化",
                )
                .child(
                    label(schedule_title(schedule::label(&p.rule)), SUB, Role::Code)
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal(),
                ),
            )
            .child(label(p.root.display().to_string(), SUB, Role::Code).truncate())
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
