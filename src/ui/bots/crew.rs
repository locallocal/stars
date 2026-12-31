use super::*;

impl Workspace {
    pub(super) fn bots_crews(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        let state = &self.bots;
        if state.count() < 2 {
            return body.child(
                info(
                    "profile",
                    "组建协作群组",
                    "添加至少两位星使后，可用 @everyone 下发联合目标。",
                )
                .child(self.bot_main("crew-add-bot", Action::New, "新建星使", cx)),
            );
        }
        body = body.child(self.bot_create_crew(cx));
        for crew in &state.data.crews {
            body = body.child(self.bot_crew_card(crew, cx));
        }
        body
    }

    // Keep the selection marker's space when a group member or schedule
    // target is toggled, so the remaining buttons don't jump between rows.
    pub(super) fn bot_member_button(
        &self,
        id: impl Into<ElementId>,
        bot: &Bot,
        action: Action,
        selected: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        let agent = preset(&bot.agent);
        let selectable = matches!(action, Action::Member(_) | Action::Target(_));
        let button = self
            .plain_button(id, Act::Bots(action), cx)
            .h(button_height())
            .min_w_0()
            .max_w_full()
            .border_1()
            .rounded(px(8.))
            .border_color(rgb(if selected { NAV_ACCENT } else { LINE }))
            .bg(rgb(CODE))
            .child(agent.icon(16.))
            .child(
                label(
                    format!("@{}", bot.name),
                    if selected { NAV_ACCENT } else { MAIN },
                    Role::Emphasis,
                )
                .min_w_0()
                .truncate(),
            )
            .when(selectable, |d| {
                d.child(icon("check", NAV_ACCENT, 13.).when(!selected, |icon| icon.invisible()))
            })
            .tooltip(layout::hint(
                format!(
                    "{} · {} · {}",
                    agent.name,
                    self.profile_label(bot.profile),
                    name(&bot.root)
                )
                .into(),
                None,
            ));
        layout::Sidebar::interactive(button, selected)
    }

    fn bot_create_crew(&self, cx: &Cx) -> Div {
        let mut members = row().flex_wrap().gap(px(8.));
        for b in &self.bots.data.bots {
            members = members.child(self.bot_member_button(
                ("crew-member", b.id as usize),
                b,
                Action::Member(b.id),
                self.bots.members.contains(&b.id),
                cx,
            ));
        }
        card()
            .gap(px(14.))
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("profile", NAV_ACCENT, 17.))
                    .child(title("组建协作群组"))
                    .child(grow())
                    .child(self.bot_main(
                        "crew-new",
                        Action::NewCrew,
                        tr!("创建群组  ·  {0}", self.bots.members.len()),
                        cx,
                    )),
            )
            .child(deck_text(
                "选择成员后输入群组名。每位成员在自己的项目与账号中执行任务。",
                SUB,
            ))
            .child(members)
    }

    fn bot_crew_card(&self, crew: &crate::bots::Crew, cx: &Cx) -> Div {
        let key = crew.id as usize;
        let mut mentions = row().flex_wrap().gap(px(7.)).child(self.bot_main(
            ("crew-all", key),
            Action::SendGroup(crew.id, "everyone".into()),
            "@everyone",
            cx,
        ));
        for b in crew.members.iter().filter_map(|&id| self.bots.data.bot(id)) {
            mentions = mentions.child(self.bot_member_button(
                SharedString::from(format!("crew-{key}-{}", b.id)),
                b,
                Action::SendGroup(crew.id, b.name.clone()),
                false,
                cx,
            ));
        }
        let mut panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("chat", NAV_ACCENT, 17.))
                    .child(title(crew.name.clone()).flex_1())
                    .child(tag(tr!("成员  {0}", crew.members.len())).flex_none())
                    .child(self.bot_btn(
                        ("crew-dismiss", key),
                        Action::Ask(Change::Disband(crew.id)),
                        "解散",
                        RED,
                        cx,
                    )),
            )
            .child(deck_text(
                "点击 @成员 下发联合目标，多个成员名之间用空格分隔。",
                SUB,
            ))
            .child(mentions);
        for batch in self
            .bots
            .data
            .batches
            .iter()
            .filter(|item| item.crew == crew.id)
            .take(5)
        {
            panel = panel.child(self.crew_report(batch, cx));
        }
        panel
    }

    fn crew_report(&self, batch: &crate::bots::Batch, cx: &Cx) -> Div {
        let id = batch.id as usize;
        let expanded = self.bots.expanded.contains(&batch.id);
        let summary = if expanded {
            batch.summary.clone()
        } else {
            cut(&batch.summary, 250)
        };
        col()
            .gap(px(7.))
            .p(px(12.))
            .rounded(px(8.))
            .bg(rgb(CODE))
            .child(
                row()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(pill(
                        if batch.pending {
                            "协作中"
                        } else {
                            "联合回报"
                        },
                        if batch.pending { BLUE } else { MAIN },
                    ))
                    .child(label(schedule::time(batch.started), MUTED, Role::Key))
                    .child(grow())
                    .child(self.bot_btn(
                        ("crew-copy", id),
                        Action::Copy(batch.summary.clone()),
                        "复制汇总",
                        SUB,
                        cx,
                    ))
                    .when(summary.len() != batch.summary.len() || expanded, |d| {
                        d.child(self.bot_btn(
                            ("crew-expand", id),
                            Action::Expand(batch.id),
                            if expanded { "收起" } else { "展开" },
                            BLUE,
                            cx,
                        ))
                    }),
            )
            .child(deck_text(batch.goal.clone(), MAIN))
            .child(deck_text(summary, SUB))
    }
}
