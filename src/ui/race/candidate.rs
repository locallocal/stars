use super::*;

// Persisted states include diagnostic text. Localize the fixed part only.
fn entry_state(state: &str) -> SharedString {
    let (name, detail) = state.split_once(" · ").unwrap_or((state, ""));
    if !detail.is_empty() {
        return match (name, detail) {
            ("创建失败", reason) => tr!("创建失败 · {0}", reason).into(),
            ("失败", reason) => tr!("失败 · {0}", reason).into(),
            ("已退出", code) => tr!("已退出 · {0}", code).into(),
            ("已清理", "保留分支") => "已清理 · 保留分支".ui_text(),
            ("未派发", "就绪不足两人") => "未启动 · 就绪的 Agent 不足两个".ui_text(),
            _ => state.to_owned().into(),
        };
    }
    if matches!(state, "已交付" | "已完成") {
        return "已完成".ui_text();
    }
    [
        "准备中",
        "就绪",
        "启动中",
        "启动失败",
        "已停止",
        "运行中",
        "等待答复",
    ]
    .into_iter()
    .find(|&key| state == key)
    .map_or_else(|| state.to_owned().into(), UiText::ui_text)
}

fn race_diff_line(text: &str) -> Div {
    let tint = |ink| Hsla::from(rgb(CODE)).blend(Hsla::from(rgb(ink)).opacity(0.1));
    let (bg, fg) = if text.starts_with("diff --git")
        || text.starts_with("index ")
        || text.starts_with("--- ")
        || text.starts_with("+++ ")
    {
        (Hsla::from(rgb(SURFACE)), SUB)
    } else if text.starts_with("@@") {
        (tint(BLUE), BLUE)
    } else if text.starts_with('+') {
        (tint(GREEN), GREEN)
    } else if text.starts_with('-') {
        (tint(RED), RED)
    } else {
        (Hsla::from(rgb(CODE)), SUB)
    };
    row()
        .h(Role::Code.line_height() + px(1.))
        .min_w_full()
        .px(px(10.))
        .bg(bg)
        .child(label(text.to_owned(), fg, Role::Code).flex_shrink_0())
}

fn race_score(c: &Card, checking: bool) -> Div {
    let review = &c.review;
    let mut stats = row()
        .flex_wrap()
        .gap(px(7.))
        .child(label(tr!("文件 {0}", review.files), SUB, Role::Caption))
        .child(label(format!("+{}", review.added), GREEN, Role::Number))
        .child(label(format!("−{}", review.deleted), RED, Role::Number))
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
        stats = stats.child(label(
            stat,
            if score.ok { GREEN } else { RED },
            if score.total == 0 {
                Role::Badge
            } else {
                Role::Number
            },
        ));
    } else {
        stats = stats.child(label(
            if checking {
                "测试中…"
            } else {
                "未测试"
            },
            MUTED,
            Role::Badge,
        ));
    }
    stats
}

fn race_diff(c: &Card, handle: UniformListScrollHandle, cx: &Cx) -> Div {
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
            Role::Hint,
        ));
    } else {
        let eid = e.id;
        let scroll = handle.0.borrow().base_handle.clone();
        let list = uniform_list(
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
        .track_scroll(handle)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(review.widest)
        .size_full();
        code = code.child(scrollbars::inline_viewport(list, scroll, cx));
    }
    code
}

impl Workspace {
    fn race_candidate_header(&self, c: &Card, selected: bool, cx: &Cx) -> Div {
        let e = &c.entry;
        let key = e.id as usize;
        let (agent, name) = self.execution_target(&e.agent);
        let mut head = row()
            .gap(px(8.))
            .child(agent.icon(17.))
            .child(deck_title(name).truncate())
            .child(grow())
            .when(selected, |d| {
                d.child(icon("check", GREEN, 14.))
                    .child(label("已采纳方案", GREEN, Role::Badge))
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
                        .child(label(format!("#{id}"), BLUE, Role::Key))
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
            .h(deck::button_height() + px(16.))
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
                let id = (mode.name(), key);
                let action = Act::Race(Action::Choose(e.id, mode));
                let button = if mode == Method::Merge {
                    self.page_primary(id, action, cx).child(label(
                        mode.name(),
                        CANVAS,
                        Role::Emphasis,
                    ))
                } else {
                    self.page_secondary(id, action, cx)
                        .child(label(mode.name(), SUB, Role::Body))
                };
                bottom = bottom.child(button);
            }
        } else {
            bottom = bottom.child(label(
                if selected {
                    "已采纳方案"
                } else if b.summary.winner.is_some() {
                    "保留原始分支"
                } else if b.checking {
                    "等待测试完成"
                } else {
                    "刷新后可审阅并采纳"
                },
                MUTED,
                Role::Hint,
            ));
        }
        bottom
    }

    pub(super) fn race_card(&self, b: &Board, c: &Card, cx: &Cx) -> Div {
        let e = &c.entry;
        let agent = self.execution_target(&e.agent).0;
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
                    .child(label(entry_state(&e.state), SUB, Role::Badge).truncate())
                    .child(grow())
                    .child(label(e.branch.clone(), MUTED, Role::Code).truncate()),
            )
            .child(race_score(c, b.checking))
            .when_some(c.score.as_ref(), |d, s| {
                d.when(!s.detail.is_empty(), |d| {
                    d.child(
                        label(
                            s.detail.clone(),
                            if s.ok { SUB } else { RED },
                            Role::Caption,
                        )
                        .truncate(),
                    )
                })
            })
            .when(!review.problem.is_empty(), |d| {
                d.child(
                    div()
                        .typography(Role::Hint)
                        .text_color(rgb(RED))
                        .child(cut(&review.problem, 110)),
                )
            });
        deck::card()
            .p_0()
            .gap_0()
            .min_w((Role::Body.width_for(23) + px(104.)).max(px(320.)))
            .h_full()
            .flex_1()
            .overflow_hidden()
            .border_color(rgb(if selected { NAV_ACCENT } else { BORDER }))
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .flex_shrink_0()
                    .bg(rgb(agent.color)),
            )
            .child(top)
            .child(race_diff(
                c,
                self.race
                    .diff_scrolls
                    .get(&e.id)
                    .cloned()
                    .unwrap_or_default(),
                cx,
            ))
            .child(self.race_candidate_actions(b, c, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{UiText, entry_state};
    use crate::extensions::locale;

    #[test]
    fn recorded_comparison_status_uses_the_current_language() {
        for language in 0..locale::LANGUAGES.len() {
            locale::activate(language, Default::default());
            assert_eq!(entry_state("已交付"), "已完成".ui_text());
            assert_eq!(entry_state("已完成"), "已完成".ui_text());
            assert!(entry_state("失败 · user/星使").ends_with("user/星使"));
        }
        locale::activate(0, Default::default());
    }
}
