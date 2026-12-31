use super::*;

impl Workspace {
    fn race_checks(&self, checking: bool, cx: &Cx) -> Div {
        row()
            .gap(px(8.))
            .h(px(32.))
            .flex_shrink_0()
            .child(
                self.button("race-check-edit", Act::Race(Action::Command), cx)
                    .flex_1()
                    .min_w_0()
                    .flex_shrink()
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(CODE))
                    .child(icon("terminal", SUB, 14.))
                    .child(
                        label(
                            if self.race.check.is_empty() {
                                "设置测试命令，例如 cargo test".ui_text().to_string()
                            } else {
                                self.race.check.clone()
                            },
                            if self.race.check.is_empty() {
                                MUTED
                            } else {
                                MAIN
                            },
                            if self.race.check.is_empty() {
                                Role::Hint
                            } else {
                                Role::Code
                            },
                        )
                        .truncate(),
                    ),
            )
            .child(
                self.button("race-check", Act::Race(Action::Check), cx)
                    .bg(rgb(RAISED))
                    .child(icon("review", BLUE, 14.))
                    .child(label(
                        if checking {
                            "测试中…"
                        } else {
                            "并行测试"
                        },
                        BLUE,
                        Role::Emphasis,
                    )),
            )
    }

    pub(super) fn race_board(&self, b: &Board, cx: &Cx) -> AnyElement {
        let s = &b.summary;
        let verified = b
            .cards
            .iter()
            .filter_map(|c| c.score.as_ref())
            .collect::<Vec<_>>();
        let passed = verified.iter().filter(|r| r.ok).count();
        let mut lanes = row()
            .id("race-lanes")
            .items_start()
            .gap(px(10.))
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_x_scroll();
        for c in &b.cards {
            lanes = lanes.child(self.race_card(b, c, cx));
        }
        let mut body = col()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(14.))
            .gap(px(10.))
            .child(
                row()
                    .gap(px(8.))
                    .h((Role::Heading.line_height() + px(4.)).max(px(27.)))
                    .flex_shrink_0()
                    .child(label(format!("Race #{}", s.id), GOLD, Role::Heading))
                    .child(label(name(&s.root), MAIN, Role::Emphasis).truncate())
                    .child(icon("branch", MUTED, 13.))
                    .child(label(s.branch.clone(), SUB, Role::Code).truncate())
                    .child(keycap(cut(&s.base, 9)))
                    .child(grow())
                    .when(!s.outcome.is_empty(), |d| {
                        d.child(label(s.outcome.clone(), GREEN, Role::Badge).truncate())
                    })
                    .child(
                        self.button("clean-race", Act::Race(Action::Cleanup), cx)
                            .child(label("清理工作树", SUB, Role::Body)),
                    ),
            )
            .child(self.race_checks(b.checking, cx));
        body = body.child(lanes);
        body.child(
            row()
                .gap(px(6.))
                .flex_shrink_0()
                .when(!verified.is_empty(), |d| {
                    d.child(tag(tr!("验证成功  {0}/{1}", passed, verified.len())))
                })
                .child(icon("shield", MUTED, 12.))
                .child(
                    label(
                        "相对发起时 HEAD · 包含未提交与未跟踪文件 · 点击刷新获取最新差异",
                        MUTED,
                        Role::Caption,
                    )
                    .truncate(),
                ),
        )
        .into_any_element()
    }
}
