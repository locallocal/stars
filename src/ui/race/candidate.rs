use super::*;

fn race_diff_line(text: &str) -> Div {
    let (bg, fg) = if text.starts_with("diff --git")
        || text.starts_with("index ")
        || text.starts_with("--- ")
        || text.starts_with("+++ ")
    {
        (SURFACE, SUB)
    } else if text.starts_with("@@") {
        (0x15253a, BLUE)
    } else if text.starts_with('+') {
        (0x112724, 0x8bebc8)
    } else if text.starts_with('-') {
        (0x2b1923, 0xff9c9c)
    } else {
        (CODE, 0xc9d5e9)
    };
    row()
        .h(px(20.))
        .min_w_full()
        .px(px(10.))
        .bg(rgb(bg))
        .child(mono(text.to_owned(), fg, 12.).flex_shrink_0())
}

fn race_score(c: &Card, checking: bool) -> Div {
    let review = &c.review;
    let mut stats = row()
        .gap(px(7.))
        .child(label(format!("{} 文件", review.files), SUB, 11.))
        .child(mono(format!("+{}", review.added), GREEN, 11.))
        .child(mono(format!("−{}", review.deleted), RED, 11.))
        .child(grow());
    if let Some(score) = &c.score {
        let stat = if score.total == 0 {
            if score.ok {
                "命令成功".ui_text().to_string()
            } else {
                "命令失败".ui_text().to_string()
            }
        } else {
            format!(
                "{}/{} · {:.0}%",
                score.passed,
                score.total,
                100. * score.passed as f64 / score.total as f64
            )
        };
        stats = stats.child(mono(stat, if score.ok { GREEN } else { RED }, 11.));
    } else {
        stats = stats.child(label(
            if checking {
                "测试中…"
            } else {
                "未测试"
            },
            MUTED,
            11.,
        ));
    }
    stats
}

fn race_diff(c: &Card, cx: &Cx) -> Div {
    let e = &c.entry;
    let key = e.id as usize;
    let review = &c.review;
    let mut code = col()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .bg(rgb(CODE))
        .border_y_1()
        .border_color(rgb(BORDER));
    if review.lines.is_empty() {
        code = code.items_center().justify_center().child(label(
            if e.removed {
                "工作树已清理"
            } else if review.problem.is_empty() {
                "暂无变更"
            } else {
                "无法显示差异"
            },
            MUTED,
            12.,
        ));
    } else {
        let eid = e.id;
        code = code.child(
            uniform_list(
                ("race-diff", key),
                review.lines.len(),
                cx.processor(move |w, range: std::ops::Range<usize>, _, _| {
                    let Some(card) = w
                        .race
                        .board
                        .as_ref()
                        .and_then(|b| b.cards.iter().find(|c| c.entry.id == eid))
                    else {
                        return vec![];
                    };
                    range
                        .filter_map(|i| card.review.lines.get(i))
                        .map(|line| race_diff_line(line))
                        .collect()
                }),
            )
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .with_width_from_item(review.widest)
            .size_full(),
        );
    }
    code
}

impl Workspace {
    fn race_candidate_header(&self, c: &Card, selected: bool, cx: &Cx) -> Div {
        let e = &c.entry;
        let key = e.id as usize;
        let agent = preset(&e.agent);
        let mut head = row()
            .gap(px(8.))
            .child(icon(agent.id, agent.color, 17.))
            .child(deck_title(agent.name))
            .child(grow())
            .when(selected, |d| {
                d.child(icon("check", GREEN, 14.))
                    .child(label("已采纳", GREEN, 12.))
            });
        if !e.removed {
            if let Some(id) = e
                .session
                .filter(|id| self.library.items.iter().any(|s| s.id == *id))
            {
                head = head.child(
                    self.button(("r-session", key), Act::Race(Action::Session(id)), cx)
                        .h(px(24.))
                        .px(px(6.))
                        .child(label(format!("#{id}"), BLUE, 11.))
                        .child(icon("open", BLUE, 12.)),
                );
            }
            if !e.path.as_os_str().is_empty() {
                head = head.child(
                    self.button(("r-wt", key), Act::Race(Action::Folder(e.path.clone())), cx)
                        .h(px(24.))
                        .px(px(5.))
                        .child(icon("folder", SUB, 14.)),
                );
            }
        }
        head
    }

    fn race_candidate_actions(&self, b: &Board, c: &Card, cx: &Cx) -> Div {
        let e = &c.entry;
        let key = e.id as usize;
        let selected = b.summary.winner == Some(e.id);
        let review = &c.review;
        let mut bottom = row()
            .h(px(46.))
            .flex_shrink_0()
            .px(px(9.))
            .gap(px(5.))
            .justify_center();
        if b.summary.winner.is_none()
            && !e.removed
            && review.problem.is_empty()
            && review.files > 0
            && !b.checking
        {
            for mode in [Method::Merge, Method::Squash, Method::Pr] {
                bottom = bottom.child(
                    self.button(
                        (mode.name(), key),
                        Act::Race(Action::Choose(e.id, mode)),
                        cx,
                    )
                    .bg(rgb(if mode == Method::Merge {
                        0x44321d
                    } else {
                        RAISED
                    }))
                    .child(label(
                        mode.name(),
                        if mode == Method::Merge { GOLD } else { SUB },
                        12.,
                    )),
                );
            }
        } else {
            bottom = bottom.child(label(
                if selected {
                    "已采纳此方案"
                } else if b.summary.winner.is_some() {
                    "保留原始分支"
                } else if b.checking {
                    "等待测试完成"
                } else {
                    "刷新后可审阅并采纳"
                },
                MUTED,
                11.,
            ));
        }
        bottom
    }

    pub(super) fn race_card(&self, b: &Board, c: &Card, cx: &Cx) -> Div {
        let e = &c.entry;
        let agent = preset(&e.agent);
        let selected = b.summary.winner == Some(e.id);
        let review = &c.review;
        let top = col()
            .gap(px(7.))
            .p(px(12.))
            .flex_shrink_0()
            .child(self.race_candidate_header(c, selected, cx))
            .child(
                row()
                    .gap(px(6.))
                    .child(dot(if e.active { BLUE } else { MUTED }))
                    .child(label(e.state.clone(), SUB, 11.).truncate())
                    .child(grow())
                    .child(mono(e.branch.clone(), MUTED, 10.5).truncate()),
            )
            .child(race_score(c, b.checking))
            .when_some(c.score.as_ref(), |d, s| {
                d.when(!s.detail.is_empty(), |d| {
                    d.child(label(s.detail.clone(), if s.ok { SUB } else { RED }, 11.).truncate())
                })
            })
            .when(!review.problem.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(RED))
                        .child(cut(&review.problem, 110)),
                )
            });
        deck_card()
            .p_0()
            .gap_0()
            .min_w(px(320.))
            .h_full()
            .flex_1()
            .overflow_hidden()
            .border_color(rgb(if selected { 0x836031 } else { LINE }))
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .flex_shrink_0()
                    .bg(rgb(agent.color)),
            )
            .child(top)
            .child(race_diff(c, cx))
            .child(self.race_candidate_actions(b, c, cx))
    }
}
