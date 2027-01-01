use super::*;

impl Workspace {
    fn race_checks(&self, checking: bool, cx: &Cx) -> Div {
        row()
            .gap(px(8.))
            .h(deck::button_height())
            .flex_shrink_0()
            .child(
                self.page_secondary("race-check-edit", Act::Race(Action::Command), cx)
                    .flex_1()
                    .min_w_0()
                    .flex_shrink()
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
                self.page_primary("race-check", Act::Race(Action::Check), cx)
                    .child(icon("review", CANVAS, 14.))
                    .child(label(
                        if checking {
                            "测试中…"
                        } else {
                            "并行测试"
                        },
                        CANVAS,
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
            .gap(px(deck::GAP))
            .w_full()
            .flex_1()
            // Keep the diff and the candidate actions reachable in short windows.
            .min_h(Role::Body.line_height() * 9. + px(154.))
            .overflow_x_scroll();
        for c in &b.cards {
            lanes = lanes.child(self.race_card(b, c, cx));
        }
        deck::body("race-board")
            .child(
                row()
                    .gap(px(8.))
                    .flex_wrap()
                    .flex_shrink_0()
                    .child(label(tr!("对比 #{0}", s.id), NAV_ACCENT, Role::Heading))
                    .child(
                        label(name(&s.root), MAIN, Role::Emphasis)
                            .max_w(relative(0.25))
                            .truncate(),
                    )
                    .child(icon("branch", MUTED, 13.))
                    .child(
                        label(s.branch.clone(), SUB, Role::Code)
                            .max_w(relative(0.22))
                            .truncate(),
                    )
                    .child(keycap(cut(&s.base, 9)))
                    .child(grow())
                    .when(!s.outcome.is_empty(), |d| {
                        d.child(label(s.outcome.clone(), GREEN, Role::Badge).truncate())
                    })
                    .child(
                        self.page_secondary("clean-race", Act::Race(Action::Cleanup), cx)
                            .child(label("清理未采纳的工作树", SUB, Role::Body)),
                    ),
            )
            .child(self.race_checks(b.checking, cx))
            .child(lanes)
            .child(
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
