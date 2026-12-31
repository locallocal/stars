use super::*;

impl Workspace {
    pub(super) fn bots_jobs(
        &self,
        mut body: Stateful<Div>,
        needs: usize,
        cx: &Cx,
    ) -> Stateful<Div> {
        let state = &self.bots;
        let inbox = state.page == Page::Inbox;
        if (inbox && needs == 0) || state.data.jobs.is_empty() {
            body = body.child(if inbox {
                info(
                    "check",
                    "没有待处理请求",
                    "星使发来的问题和授权请求会在此集中显示。",
                )
            } else {
                info(
                    "activity",
                    "尚无运行记录",
                    "派发任务后，可在这里查看执行状态和回报。",
                )
            });
        }
        for job in state.data.jobs.iter().filter(|j| !inbox || j.waiting()) {
            body = body.child(self.bot_job_card(job, cx));
        }
        body
    }

    fn bot_job_card(&self, j: &Record, cx: &Cx) -> Div {
        let id = j.id as usize;
        let mut panel = card()
            .when(j.waiting(), |d| d.border_color(rgb(0x644824)))
            .child(
                row()
                    .gap(px(8.))
                    .child(dot(tone(j)))
                    .child(title(format!("@{}", j.name)))
                    .child(label(j.source.clone(), SUB, Role::Caption).truncate())
                    .child(grow())
                    .child(label(
                        format!("#{id}   {}", schedule::time(j.started)),
                        MUTED,
                        Role::Key,
                    ))
                    .child(pill(j.label(), tone(j))),
            )
            .child(deck_text(j.goal.clone(), SUB));
        if !j.detail.is_empty() {
            panel = panel.child(
                deck_text(j.detail.clone(), MAIN)
                    .bg(rgb(CODE))
                    .p(px(11.))
                    .rounded(px(7.)),
            );
        }
        let mut actions = row().flex_wrap().gap(px(6.));
        if j.state == "waiting" {
            actions =
                actions.child(self.bot_main(("bot-reply", id), Action::Reply(j.id), "回复", cx));
        }
        if let Some(session) = j.session
            && let Some(s) = self.library.items.iter().find(|s| s.id == session)
        {
            if s.pid.is_some() {
                actions = actions.child(
                    self.button(("job-session", id), Act::Session(session), cx)
                        .child(icon("terminal", BLUE, 14.))
                        .child(label(
                            if j.state == "approval" {
                                "在原生会话确认"
                            } else {
                                "打开会话"
                            },
                            BLUE,
                            Role::Body,
                        )),
                );
            } else if s.metrics.transcript.is_some() {
                actions = actions.child(
                    self.button(("job-history", id), Act::History(session), cx)
                        .child(label("历史对话", BLUE, Role::Body)),
                );
            }
        }
        if !j.detail.is_empty() {
            actions = actions.child(self.bot_btn(
                ("job-copy", id),
                Action::Copy(j.detail.clone()),
                "复制回报",
                SUB,
                cx,
            ));
        }
        panel.child(actions)
    }
}
