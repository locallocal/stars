use super::*;

impl Workspace {
    fn bot_context(&self, id: i64) -> String {
        self.bots.data.bot(id).map_or_else(
            || format!("#{id}"),
            |b| {
                format!(
                    "@{} · {} · {}\n{}",
                    b.name,
                    preset(&b.agent).name,
                    self.bot_profile_name(b),
                    self.bot_host_name(b.host)
                )
            },
        )
    }

    fn bot_group_context(&self, id: i64, goal: &str) -> String {
        self.bots
            .data
            .crews
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.targets(&self.bots.data.bots, goal).ok())
            .map(|(bots, _)| {
                bots.iter()
                    .map(|b| self.bot_context(b.id))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    }

    fn bot_plan_context(&self, id: i64) -> String {
        self.bots
            .data
            .plans
            .iter()
            .find(|p| p.id == id)
            .map(|p| {
                format!(
                    "{} · {}\n{}\n\n{}",
                    self.bot_context(p.bot),
                    p.root.display(),
                    automation::rule_summary(&p.rule),
                    p.goal
                )
            })
            .unwrap_or_default()
    }

    fn bot_confirmation(&self, change: &Change) -> (&'static str, String, &'static str) {
        match change {
            Change::Run(0, goal, root) | Change::External(goal, root) => (
                "新建任务",
                format!("{}\n{}\n\n{}", root.display(), "待分配".ui_text(), goal),
                "创建",
            ),
            Change::Run(id, goal, root) => (
                "分配任务",
                format!("{}\n{}\n\n{}", self.bot_context(*id), root.display(), goal),
                if self.bots.busy(*id) {
                    "加入队列"
                } else {
                    "启动并发送"
                },
            ),
            Change::Group(id, goal, root) => {
                let members = self.bot_group_context(*id, goal);
                (
                    "分配群组任务",
                    format!("{}\n{}\n\n{}", root.display(), members, goal),
                    "分配",
                )
            }
            Change::Reply(id, reply) => {
                let question = self
                    .bots
                    .data
                    .jobs
                    .iter()
                    .find(|j| j.id == *id)
                    .map(|j| format!("@{} · {}", j.name, j.detail))
                    .unwrap_or_default();
                (
                    "回复助手",
                    tr!("任务 #{0}  {1}\n\n{2}", id, question, reply),
                    "发送回复",
                )
            }
            Change::Schedule {
                bot,
                goal,
                rule,
                filter,
                root,
            } => (
                "启用自动化",
                tr!(
                    "{0}\n{1}  {2}\n\n{3}\n\n触发后将自动启动 Agent 并发送指令。",
                    format!("{} · {}", self.bot_context(*bot), root.display()),
                    automation::rule_summary(rule),
                    if !rule.starts_with("event:") {
                        String::new()
                    } else if filter.is_empty() {
                        "匹配此类型的所有事件".ui_text().to_string()
                    } else {
                        tr!("事件包含「{0}」", filter)
                    },
                    goal
                ),
                "启用自动化",
            ),
            Change::Cancel(id) | Change::Retry(id) | Change::Assign(id, _) => {
                let goal = self
                    .bots
                    .data
                    .jobs
                    .iter()
                    .find(|j| j.id == *id)
                    .map_or_else(String::new, |j| {
                        format!("{} · {}\n\n{}", j.root.display(), jobs::assignee(j), j.goal)
                    });
                let (heading, context) = match change {
                    Change::Assign(_, bot) => ("分配任务", self.bot_context(*bot)),
                    Change::Retry(_) => ("重试", String::new()),
                    _ => ("取消任务", String::new()),
                };
                (heading, format!("#{id}  {context}\n\n{goal}"), "确认")
            }
            Change::Archive(id) => (
                "归档助手",
                tr!(
                    "{0}\n将移除该助手的自动化，保留角色与记忆文件和执行记录。",
                    self.bot_context(*id)
                ),
                "归档",
            ),
            Change::Disband(id) => (
                "解散群组",
                tr!("群组 #{0} 将解散，成员和执行记录保留。", id),
                "解散",
            ),
            Change::Fire(id) => (
                "立即运行一次",
                tr!(
                    "单独执行自动化 #{0}，不会改变原定触发时间。\n{1}",
                    id,
                    self.bot_plan_context(*id)
                ),
                "立即执行",
            ),
            Change::Remove(id) => (
                "移除自动化",
                format!(
                    "{}\n{}",
                    tr!("将停止并移除自动化 #{0}，不影响已分配的任务。", id),
                    self.bot_plan_context(*id)
                ),
                "移除",
            ),
            _ => ("确认操作", String::new(), "确认"),
        }
    }

    pub(super) fn bot_confirm(&self, change: &Change, cx: &Cx) -> Stateful<Div> {
        let (heading, body, accept) = self.bot_confirmation(change);
        let destructive = matches!(
            change,
            Change::Archive(_) | Change::Disband(_) | Change::Remove(_) | Change::Cancel(_)
        );
        let accent = if destructive { RED } else { NAV_ACCENT };
        let confirm = if destructive {
            self.bot_btn("bot-confirm", Action::Confirm, accept, RED, cx)
                .bg(tint(RED, 0.09))
                .border_color(tint(RED, 0.42))
        } else {
            self.bot_main("bot-confirm", Action::Confirm, accept, cx)
        };
        deck_overlay("bot-confirmation")
            .bg(black().opacity(if themes::is_light() { 0.25 } else { 0.52 }))
            .child(
                card()
                    .debug_selector(|| "bot-confirm-panel".into())
                    .w(px(520.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.9))
                    .p(px(20.))
                    .border_color(rgb(LINE))
                    .shadow_lg()
                    .gap(px(14.))
                    .child(
                        row()
                            .flex_none()
                            .gap(px(10.))
                            .child(
                                row()
                                    .size(px(32.))
                                    .flex_none()
                                    .justify_center()
                                    .rounded(px(9.))
                                    .bg(tint(accent, 0.11))
                                    .child(icon(
                                        if destructive { "info" } else { "shield" },
                                        accent,
                                        18.,
                                    )),
                            )
                            .child(title(heading).flex_1())
                            .child(self.nav_glyph(
                                "bot-confirm-close",
                                "x",
                                Act::Bots(Action::Cancel),
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .id("bot-confirm-body")
                            .debug_selector(|| "bot-confirm-body".into())
                            .min_h_0()
                            .p(px(13.))
                            .rounded(px(8.))
                            .bg(rgb(CODE))
                            .overflow_y_scroll()
                            .max_h(px(340.))
                            .child(deck_text(body, MAIN)),
                    )
                    .child(
                        row()
                            .flex_none()
                            .flex_wrap()
                            .gap(px(8.))
                            .justify_end()
                            .child(
                                self.bot_btn("bot-cancel", Action::Cancel, "取消", SUB, cx)
                                    .debug_selector(|| "bot-cancel".into()),
                            )
                            .child(confirm.debug_selector(|| "bot-confirm".into())),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Action, Change, Cmd, Request};
    use crate::ui::tests::{act, fixture};
    use gpui::{Modifiers, TestAppContext, px, size};

    #[gpui::test]
    fn long_schedule_confirmation_keeps_actions_visible_and_cancellable(cx: &mut TestAppContext) {
        let (view, cx, commands) = fixture(cx);
        cx.simulate_resize(size(px(720.), px(510.)));
        view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = 19));
        act(&view, cx, Act::Bots(Action::Schedule));
        let schedule = Change::Schedule {
            root: "/test".into(),
            bot: 42,
            goal: "Check the latest build.\n".repeat(90),
            rule: "event:github.ci".into(),
            filter: "org/repo".into(),
        };
        act(&view, cx, Act::Bots(Action::Ask(schedule.clone())));
        // A repeated Enter from the instruction field must not enable the plan.
        cx.simulate_keystrokes("enter");
        assert!(view.read_with(cx, |w, _| w.bot_confirming()));
        cx.simulate_keystrokes("escape");
        assert!(view.read_with(cx, |w, _| w.bots.pending.is_none()));
        act(&view, cx, Act::Bots(Action::Ask(schedule)));
        let panel = cx.debug_bounds("bot-confirm-panel").unwrap();
        let body = cx.debug_bounds("bot-confirm-body").unwrap();
        let cancel = cx.debug_bounds("bot-cancel").unwrap();
        let confirm = cx.debug_bounds("bot-confirm").unwrap();
        assert!(panel.right() <= px(720.) && panel.bottom() <= px(510.));
        assert!(body.size.height > px(0.) && body.bottom() <= cancel.top());
        assert!(panel.contains(&cancel.center()) && panel.contains(&confirm.center()));
        cx.simulate_click(cancel.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(view.read_with(cx, |w, _| w.bots.pending.is_none()));
        assert!(
            !commands
                .try_iter()
                .any(|cmd| matches!(cmd, Cmd::Bots(Request::Change(_))))
        );
    }
}
