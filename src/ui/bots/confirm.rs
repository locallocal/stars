use super::*;

impl Workspace {
    fn bot_context(&self, id: &i64) -> String {
        self.bots.data.bot(*id).map_or_else(
            || format!("#{id}"),
            |b| {
                format!(
                    "@{} · {} · {}\n{}",
                    b.name,
                    preset(&b.agent).name,
                    self.profile_label(b.profile),
                    b.root.display()
                )
            },
        )
    }

    fn bot_group_context(&self, id: &i64, goal: &str) -> String {
        self.bots
            .data
            .crews
            .iter()
            .find(|c| c.id == *id)
            .and_then(|c| c.targets(&self.bots.data.bots, goal).ok())
            .map(|(bots, _)| {
                bots.iter()
                    .map(|b| self.bot_context(&b.id))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    }

    fn bot_confirmation(&self, change: &Change) -> (&'static str, String, &'static str) {
        match change {
            Change::Run(id, goal) => (
                "派发任务",
                format!("{}\n\n{}", self.bot_context(id), goal),
                "启动并发送",
            ),
            Change::Group(id, goal) => {
                let members = self.bot_group_context(id, goal);
                (
                    "派发联合任务",
                    tr!(
                        "各成员将使用绑定的项目与账号独立运行。\n{0}\n\n{1}",
                        members,
                        goal
                    ),
                    "派发",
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
                    "回复星使",
                    tr!("任务 #{0}  {1}\n\n{2}", id, question, reply),
                    "发送回复",
                )
            }
            Change::Schedule {
                bot,
                goal,
                rule,
                filter,
            } => (
                "启用自动化",
                tr!(
                    "{0}\n{1}  {2}\n\n{3}\n\n触发后将自动启动 Agent 并发送指令。",
                    self.bot_context(bot),
                    rule,
                    filter,
                    goal
                ),
                "启用计划",
            ),
            Change::Archive(id) => (
                "归档星使",
                tr!(
                    "{0}\n将移除该星使的计划，保留认知文件和执行记录。",
                    self.bot_context(id)
                ),
                "归档",
            ),
            Change::Disband(id) => (
                "解散 Crew",
                tr!("群组 #{0} 将解散，成员和执行记录保留。", id),
                "解散",
            ),
            Change::Fire(id) => {
                let details = self
                    .bots
                    .data
                    .plans
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| format!("{}\n\n{}", self.bot_context(&p.bot), p.goal))
                    .unwrap_or_default();
                (
                    "立即运行一次",
                    tr!(
                        "独立执行计划 #{0}，不会改变原定触发时间。\n{1}",
                        id,
                        details
                    ),
                    "立即派发",
                )
            }
            Change::Remove(id) => (
                "移除计划",
                tr!("将停止并移除计划 #{0}，不影响已派发任务。", id),
                "移除",
            ),
            _ => ("确认操作", String::new(), "确认"),
        }
    }

    pub(super) fn bot_confirm(&self, change: &Change, cx: &Cx) -> Stateful<Div> {
        let (heading, body, accept) = self.bot_confirmation(change);
        deck_overlay("bot-confirmation").child(
            card()
                .w(px(470.))
                .max_w(relative(0.94))
                .max_h(relative(0.9))
                .gap(px(16.))
                .child(title(heading))
                .child(
                    div()
                        .id("bot-confirm-body")
                        .overflow_y_scroll()
                        .max_h(px(280.))
                        .child(deck_text(body, SUB)),
                )
                .child(
                    row()
                        .gap(px(8.))
                        .child(grow())
                        .child(self.bot_btn("bot-cancel", Action::Cancel, "取消", SUB, cx))
                        .child(self.bot_main("bot-confirm", Action::Confirm, accept, cx)),
                ),
        )
    }
}
