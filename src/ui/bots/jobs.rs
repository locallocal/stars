use super::*;

pub(super) fn job_detail(job: &Record) -> String {
    match job.state.as_str() {
        "running" | "unassigned" | "failed" | "interrupted" | "cancelled" => {
            crate::extensions::locale::diagnostic(&job.detail)
        }
        _ => job.detail.clone(),
    }
}

// Compiled prompts from orchestration can be several pages long. Keep the
// history list cheap to lay out while retaining full task details on demand.
fn history_excerpt(s: &str) -> &str {
    let end = s
        .char_indices()
        .enumerate()
        .find_map({
            let mut lines = 0;
            move |(i, (offset, c))| {
                if c == '\n' {
                    lines += 1;
                }
                (i >= 1200 || lines > 16).then_some(offset)
            }
        })
        .unwrap_or(s.len());
    &s[..end]
}

impl Workspace {
    pub(super) fn bots_jobs(
        &self,
        mut body: Stateful<Div>,
        needs: usize,
        cx: &Cx,
    ) -> Stateful<Div> {
        let state = &self.bots;
        let inbox = state.page == Page::Inbox;
        let mut records: Vec<_> = state
            .data
            .jobs
            .iter()
            .filter(|j| (!inbox || j.waiting()) && state.queue.is_none_or(|id| id == j.bot))
            .collect();
        if let Some(bot) = state.queue.and_then(|id| state.data.bot(id)) {
            records.sort_by_key(|j| {
                (
                    if j.executing() {
                        0
                    } else if j.state == "queued" {
                        1
                    } else if j.active() {
                        2
                    } else {
                        3
                    },
                    j.position,
                )
            });
            body = body.child(
                row()
                    .flex_none()
                    .gap(px(10.))
                    .child(title(format!("@{}", bot.name)))
                    .child(pill(
                        tr!("任务队列 · {0}", state.queue_len(bot.id)),
                        NAV_ACCENT,
                    ))
                    .child(grow())
                    .when(bot.enabled, |d| {
                        d.child(self.bot_main("queue-new", Action::Run(bot.id), "分配任务", cx))
                    })
                    .child(self.bot_btn(
                        "all-assistant-history",
                        Action::History,
                        "全部助手",
                        SUB,
                        cx,
                    )),
            );
        }
        if (inbox && needs == 0) || records.is_empty() {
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
        for job in records.iter().take(32 + state.board.more) {
            body = body.child(self.bot_job_card(job, cx));
        }
        body.when(records.len() > 32 + state.board.more, |d| {
            d.child(self.bot_btn(
                "show-more-jobs",
                Action::ShowMore,
                "显示更多",
                NAV_ACCENT,
                cx,
            ))
        })
    }

    pub(super) fn bot_job_card(&self, j: &Record, cx: &Cx) -> Div {
        let id = j.id as usize;
        let clipped = self.deck == Some(Deck::Bots) && !j.waiting();
        let expanded = self.bots.expanded_jobs.contains(&j.id);
        let excerpt = if clipped && !expanded {
            history_excerpt(&j.goal)
        } else {
            &j.goal
        };
        let source = source_label(&j.source);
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
            .debug_selector(move || format!("job-detail-{id}"))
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
                            .child(title(assignee(j)))
                            .child(
                                label(
                                    format!(
                                        "{} · {}",
                                        self.workspace.project_name(&j.root),
                                        source
                                    ),
                                    SUB,
                                    Role::Caption,
                                )
                                .truncate(),
                            ),
                    )
                    .child(
                        label(
                            format!("#{id}   {}", schedule::time(j.started)),
                            MUTED,
                            Role::Key,
                        )
                        .flex_none(),
                    )
                    .child(pill(status(j), ink)),
            )
            .child(deck_text(
                if excerpt.len() < j.goal.len() {
                    format!("{excerpt}…")
                } else {
                    excerpt.to_owned()
                },
                if j.waiting() { SUB } else { MAIN },
            ))
            .when(clipped && (expanded || excerpt.len() < j.goal.len()), |d| {
                d.child(row().child(self.bot_btn(
                    ("expand-goal", id),
                    Action::ExpandJob(j.id),
                    if expanded { "收起" } else { "展开" },
                    NAV_ACCENT,
                    cx,
                )))
            });
        if let Some(bot) = self.bots.data.bot(j.bot) {
            let mut context = format!(
                "{} · {} · {}",
                self.bot_host_name(bot.host),
                preset(&bot.agent).name,
                self.bot_profile_name(bot)
            );
            if let Some(session) = j
                .session
                .and_then(|id| self.library.items.iter().find(|s| s.id == id))
            {
                context.push_str(&format!(
                    " · #{} · {}",
                    session.id,
                    tr!("{0} Token", session.metrics.tokens)
                ));
                if let Some(ms) = session.metrics.response_ms {
                    context.push_str(&format!(" · {ms} ms"));
                }
            }
            panel = panel.child(label(context, SUB, Role::Caption).whitespace_normal());
        }
        if let Some(parent) = j.parent {
            panel = panel.child(label(
                tr!("项目 Bot · 请求 #{0}", parent),
                NAV_ACCENT,
                Role::Hint,
            ));
        }
        if !j.dependencies.is_empty() {
            let dependencies = j
                .dependencies
                .iter()
                .map(|id| {
                    let state = self
                        .bots
                        .data
                        .jobs
                        .iter()
                        .find(|p| p.id == *id)
                        .map(status)
                        .unwrap_or_default();
                    format!("#{id} {state}")
                })
                .collect::<Vec<_>>()
                .join(" · ");
            panel = panel.child(
                label(tr!("前置任务 · {0}", dependencies), SUB, Role::Hint).whitespace_normal(),
            );
        }
        if !j.detail.is_empty() {
            let detail = job_detail(j);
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
        let mut controls = row().flex_wrap().gap(px(6.));
        if self
            .project
            .as_ref()
            .is_some_and(|p| p.root == j.root && p.is_git)
            && j.session.is_some()
        {
            controls = controls.child(
                self.page_secondary(("task-diff", id), Act::Tab(InspectorTab::Diff), cx)
                    .child(icon("diff", NAV_ACCENT, 15.))
                    .child(label("文件与变更", SUB, Role::Body)),
            );
        }
        let coordinated = matches!(j.source.as_str(), "任务编排" | "方案对比");
        let can_assign = !coordinated
            && matches!(j.state.as_str(), "queued" | "blocked" | "unassigned")
            && !self.bots.data.bot(j.bot).is_some_and(Bot::is_project);
        if can_assign {
            controls = controls.child(
                self.dropdown_button(
                    ("task-assign", id),
                    dropdown::Kind::Bot(Picker::Assign(j.id)),
                    cx,
                )
                .debug_selector(move || format!("task-assign-{id}"))
                .child(label(
                    if j.bot == 0 {
                        "分配任务"
                    } else {
                        "改派助手"
                    },
                    NAV_ACCENT,
                    Role::Body,
                ))
                .child(icon("down", SUB, 14.)),
            );
        }
        if j.position > 1 && j.state == "queued" {
            controls = controls.child(self.bot_btn(
                ("prioritize-job", id),
                Action::Apply(Change::Prioritize(j.id)),
                "移至队首",
                NAV_ACCENT,
                cx,
            ));
        }
        if j.active() {
            controls = controls.child(self.bot_btn(
                ("cancel-job", id),
                Action::Ask(Change::Cancel(j.id)),
                "取消任务",
                RED,
                cx,
            ));
        } else if !coordinated
            && matches!(
                j.state.as_str(),
                "failed" | "closed" | "interrupted" | "cancelled"
            )
            && self.bots.data.bot(j.bot).is_some_and(|b| b.enabled)
            && !self
                .bots
                .data
                .jobs
                .iter()
                .any(|child| child.parent == Some(j.id))
        {
            controls = controls.child(self.bot_btn(
                ("retry-job", id),
                Action::Ask(Change::Retry(j.id)),
                "重试",
                NAV_ACCENT,
                cx,
            ));
        }
        panel.child(
            controls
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

    pub(super) fn bot_job_session(&self, job: &Record, cx: &Cx) -> Option<Stateful<Div>> {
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

pub(super) fn status(j: &Record) -> String {
    let text = j.label().ui_text();
    if j.state == "queued" && j.position > 0 {
        format!("{text} #{}", j.position)
    } else {
        text.to_string()
    }
}

pub(super) fn assignee(j: &Record) -> String {
    if j.bot == 0 {
        "待分配".ui_text().to_string()
    } else {
        format!("@{}", j.name)
    }
}

// Only translate fixed labels. Group names are user data.
pub(super) fn source_label(source: &str) -> String {
    if matches!(source, "任务编排" | "方案对比" | "外部任务") {
        crate::extensions::locale::translate(source).unwrap_or_else(|| source.to_string())
    } else if source == "手动" {
        "手动".ui_text().to_string()
    } else if let Some(name) = source.strip_prefix("Crew · ") {
        tr!("助手群组 · {0}", name)
    } else if let Some((plan, title)) = source
        .strip_prefix("计划 #")
        .and_then(|s| s.split_once(" · "))
    {
        tr!("自动化 #{0} · {1}", plan, schedule_title(title))
    } else if source == "项目 Bot" {
        "项目 Bot".ui_text().to_string()
    } else {
        source.to_owned()
    }
}
