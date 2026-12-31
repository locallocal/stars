use super::*;

impl Workspace {
    pub(super) fn bots_crews(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        let state = &self.bots;
        if state.count() < 2 {
            body = body.child(info(
                "profile",
                "组建协作群组",
                "添加至少两位星使后，可用 @everyone 下发联合目标。",
            ));
        } else {
            body = body.child(self.bot_create_crew(cx));
            for crew in &state.data.crews {
                body = body.child(self.bot_crew_card(crew, cx));
            }
        }
        body
    }

    fn bot_create_crew(&self, cx: &Cx) -> Div {
        let mut members = row().flex_wrap().gap(px(7.));
        for b in &self.bots.data.bots {
            let selected = self.bots.members.contains(&b.id);
            members = members.child(
                self.bot_btn(
                    ("crew-member", b.id as usize),
                    Action::Member(b.id),
                    format!("@{}", b.name),
                    if selected { BLUE } else { SUB },
                    cx,
                )
                .when(selected, |d| {
                    d.bg(rgb(0x123043)).child(icon("check", BLUE, 13.))
                }),
            );
        }
        card()
            .child(
                row()
                    .child(title("组建 Crew"))
                    .child(grow())
                    .child(self.bot_main(
                        "crew-new",
                        Action::NewCrew,
                        format!("创建群组  ·  {}", self.bots.members.len()),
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
            let p = preset(&b.agent);
            mentions = mentions.child(self.bot_btn(
                SharedString::from(format!("crew-{key}-{}", b.id)),
                Action::SendGroup(crew.id, b.name.clone()),
                format!("@{}", b.name),
                p.color,
                cx,
            ));
        }
        let mut panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("chat", BLUE, 17.))
                    .child(title(crew.name.clone()))
                    .child(tag(format!("{} 人", crew.members.len())))
                    .child(grow())
                    .child(self.bot_btn(
                        ("crew-dismiss", key),
                        Action::Ask(Change::Disband(crew.id)),
                        "解散",
                        MUTED,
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
