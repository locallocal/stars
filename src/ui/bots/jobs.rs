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
            return body.child(if inbox {
                info(
                    "check",
                    "暂无待办请求",
                    "助手发来的问题和授权请求会在此集中显示。",
                )
            } else {
                info(
                    "activity",
                    "暂无执行记录",
                    "分配任务后，可在这里查看进度和执行结果。",
                )
                .when(state.count() == 0, |d| {
                    d.child(self.bot_main("history-add-bot", Action::New, "新建助手", cx))
                })
            });
        }
        for job in state.data.jobs.iter().filter(|j| !inbox || j.waiting()) {
            body = body.child(self.bot_job_card(job, cx));
        }
        body
    }

    fn bot_job_card(&self, j: &Record, cx: &Cx) -> Div {
        let id = j.id as usize;
        // Only translate the source label. Stored identifiers and group names stay intact.
        let source = if j.source == "手动" {
            "手动".ui_text().to_string()
        } else if let Some(name) = j.source.strip_prefix("Crew · ") {
            tr!("助手群组 · {0}", name)
        } else if let Some((plan, title)) = j
            .source
            .strip_prefix("计划 #")
            .and_then(|s| s.split_once(" · "))
        {
            tr!("自动化 #{0} · {1}", plan, schedule_title(title))
        } else {
            j.source.clone()
        };
        let ink = tone(j);
        let identity = row()
            .size(px(36.))
            .flex_none()
            .justify_center()
            .rounded(px(9.))
            .bg(rgb(CODE));
        let identity = match self.bots.data.bot(j.bot) {
            Some(bot) => identity.child(preset(&bot.agent).icon(20.)),
            None => identity.child(icon("bots", MUTED, 18.)),
        };
        let mut panel = card()
            .when(j.waiting(), |d| d.border_color(tint(ink, 0.52)))
            .child(
                row()
                    .gap(px(11.))
                    .child(identity)
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(title(format!("@{}", j.name)))
                            .child(label(source, SUB, Role::Caption).truncate()),
                    )
                    .child(
                        label(
                            format!("#{id}   {}", schedule::time(j.started)),
                            MUTED,
                            Role::Key,
                        )
                        .flex_none(),
                    )
                    .child(pill(j.label(), ink)),
            )
            .child(deck_text(
                j.goal.clone(),
                if j.waiting() { SUB } else { MAIN },
            ));
        if !j.detail.is_empty() {
            let detail = match (j.state.as_str(), j.detail.as_str()) {
                ("running", "已完成原生确认，等待执行结果") => {
                    "已完成原生确认，等待执行结果".ui_text().to_string()
                }
                ("running", "已提交回复，等待执行结果") => {
                    "已提交回复，等待执行结果".ui_text().to_string()
                }
                _ => j.detail.clone(),
            };
            panel = panel.child(
                deck_text(detail, MAIN)
                    .bg(if j.waiting() {
                        tint(ink, 0.08)
                    } else {
                        rgb(CODE).into()
                    })
                    .p(px(12.))
                    .rounded(px(7.)),
            );
        }
        let session = self.bot_job_session(j, cx);
        if j.state != "waiting" && session.is_none() && j.detail.is_empty() {
            return panel;
        }
        panel.child(
            row()
                .flex_wrap()
                .gap(px(6.))
                .when(j.state == "waiting", |d| {
                    d.child(self.bot_main(("bot-reply", id), Action::Reply(j.id), "回复", cx))
                })
                .children(session)
                .when(!j.detail.is_empty(), |d| {
                    d.child(self.bot_btn(
                        ("job-copy", id),
                        Action::Copy(j.detail.clone()),
                        "复制执行结果",
                        SUB,
                        cx,
                    ))
                }),
        )
    }

    fn bot_job_session(&self, job: &Record, cx: &Cx) -> Option<Stateful<Div>> {
        let id = job.id as usize;
        let session = job.session?;
        let current = self.library.items.iter().find(|s| s.id == session)?;
        if current.pid.is_some() && job.state == "approval" {
            return Some(
                self.page_primary(("job-session", id), Act::Session(session), cx)
                    .child(icon("shield", CANVAS, 15.))
                    .child(label("在原生会话确认", CANVAS, Role::Emphasis)),
            );
        }
        let (key, action, symbol, text) = if current.pid.is_some() {
            ("job-session", Act::Session(session), "terminal", "打开会话")
        } else if current.metrics.transcript.is_some() {
            ("job-history", Act::History(session), "chat", "历史对话")
        } else {
            return None;
        };
        Some(
            layout::Sidebar::interactive(self.plain_button((key, id), action, cx), false)
                .h(button_height())
                .child(icon(symbol, NAV_ACCENT, 15.))
                .child(label(text, NAV_ACCENT, Role::Body)),
        )
    }
}
