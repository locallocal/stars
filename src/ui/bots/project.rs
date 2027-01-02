//! The project thread and the board read the same scheduler snapshot. Only a
//! coordinator's own turns appear in the thread; worker output stays on cards.
use super::*;

impl Workspace {
    pub(in crate::ui) fn project_composing(&self) -> bool {
        self.deck == Some(Deck::ProjectBot)
            && matches!(
                self.dialog.active,
                Some(Dialog::Field(_, Field::Bots(Action::Message(_))))
            )
    }

    pub(in crate::ui) fn save_project_draft(&mut self) {
        if let Some(Dialog::Field(_, Field::Bots(Action::Message(id)))) =
            self.dialog.active.as_ref()
        {
            self.workspace
                .project_drafts
                .insert(*id, std::mem::take(&mut self.dialog.form.text));
            self.dismiss_dialog();
        }
    }

    pub(super) fn begin_project_message(&mut self, id: i64) {
        if self.deck == Some(Deck::ProjectBot)
            && self
                .project_root()
                .is_some_and(|root| self.bots.project_bot(&root).is_some_and(|b| b.id == id))
        {
            let draft = self
                .workspace
                .project_drafts
                .remove(&id)
                .unwrap_or_default();
            self.field(
                &"项目 Bot".ui_text(),
                &draft,
                Field::Bots(Action::Message(id)),
            );
        }
    }

    fn project_composer(&self, bot: &Bot, cx: &Cx) -> Div {
        let id = bot.id;
        let focused = self.project_composing()
            && matches!(self.dialog.active, Some(Dialog::Field(_,Field::Bots(Action::Message(current)))) if current==id);
        let placeholder = "输入问题或描述任务，项目 Bot 将协调助手执行…".ui_text();
        let draft = self
            .workspace
            .project_drafts
            .get(&id)
            .filter(|s| !s.is_empty());
        let mut panel = col()
            .flex_none()
            .mx(px(16.))
            .mb(px(14.))
            .p(px(10.))
            .gap(px(6.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(if focused { NAV_ACCENT } else { LINE }))
            .bg(self.background_options().chat_surface());
        if focused {
            let (body, index) = self.dialog.form.multiline(
                Some(&self.marked),
                placeholder,
                &self.dialog.form_scroll,
            );
            panel = panel.child(
                div()
                    .id("project-message")
                    .debug_selector(|| "project-message".into())
                    .cursor_text()
                    .min_h(px(44.))
                    .max_h(px(130.))
                    .overflow_y_scroll()
                    .track_scroll(&self.dialog.form_scroll)
                    .p(px(4.))
                    .child(body)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, e: &MouseDownEvent, window, cx| {
                            w.focus.focus(window);
                            w.marked.clear();
                            w.dialog.form.click_at(index(e.position), e.click_count);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            );
        } else {
            panel = panel.child(
                div()
                    .id("project-input")
                    .debug_selector(|| "project-input".into())
                    .cursor_text()
                    .min_h(px(44.))
                    .max_h(px(130.))
                    .overflow_hidden()
                    .p(px(4.))
                    .child(
                        label(
                            draft.map_or(placeholder, |s| s.clone().into()),
                            if draft.is_some() { MAIN } else { MUTED },
                            Role::Body,
                        )
                        .whitespace_normal(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, _, win, cx| {
                            w.focus.focus(win);
                            w.begin_project_message(id);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            );
        }
        let send = if focused {
            Act::Submit
        } else {
            Act::Bots(Action::Message(id))
        };
        panel.child(
            row()
                .gap(px(6.))
                .child(preset(&bot.agent).icon(17.))
                .child(fitted_label(
                    format!(
                        "{} · {} · {}",
                        preset(&bot.agent).name,
                        self.bot_host_name(bot.host),
                        self.bot_profile_name(bot)
                    ),
                    SUB,
                    Role::Caption,
                ))
                .when(focused, |d| d.child(label("⇧↵ 换行", MUTED, Role::Key)))
                .child(
                    self.page_primary("submit-project-message", send, cx)
                        .debug_selector(|| "submit-project-message".into())
                        .child(label(
                            if focused {
                                "发送 ↵"
                            } else {
                                "输入消息"
                            },
                            CANVAS,
                            Role::Emphasis,
                        )),
                ),
        )
    }

    fn project_turn(&self, job: &Record, children: &[&Record], cx: &Cx) -> Div {
        let id = job.id as usize;
        let mut turn = col()
            .flex_none()
            .gap(px(10.))
            .debug_selector(move || format!("project-turn-{id}"))
            .child(
                row().justify_end().child(
                    deck_text(job.goal.clone(), MAIN)
                        .max_w(relative(0.9))
                        .p(px(13.))
                        .rounded(px(12.))
                        .bg(tint(NAV_ACCENT, 0.11)),
                ),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("logo", NAV_ACCENT, 20.))
                    .child(label("项目 Bot", MAIN, Role::Emphasis))
                    .child(label(
                        format!("#{id}  {}", schedule::time(job.started)),
                        SUB,
                        Role::Caption,
                    ))
                    .child(grow())
                    .child(pill(jobs::status(job), tone(job))),
            );
        if !children.is_empty() {
            let done = children.iter().filter(|j| j.state == "done").count();
            let total = children.len();
            let mut progress = card()
                .gap(px(9.))
                .child(
                    row()
                        .gap(px(8.))
                        .child(icon("runs", NAV_ACCENT, 16.))
                        .child(label("任务进度", MAIN, Role::Emphasis))
                        .child(grow())
                        .child(label(format!("{done} / {total}"), SUB, Role::Number)),
                )
                .child(
                    div().w_full().h(px(4.)).rounded_full().bg(rgb(LINE)).child(
                        div()
                            .w(relative(done as f32 / total as f32))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(GREEN)),
                    ),
                );
            for child in children.iter().rev() {
                let key = child.id;
                progress = progress.child(
                    self.plain_button(
                        ("project-step", key as usize),
                        Act::Bots(Action::SelectTask(key)),
                        cx,
                    )
                    .debug_selector(move || format!("project-step-{key}"))
                    .w_full()
                    .gap(px(8.))
                    .h(button_height())
                    .child(dot(tone(child)))
                    .child(fitted_label(line(&child.goal, 160), MAIN, Role::Body))
                    .child(
                        label(jobs::assignee(child), SUB, Role::Hint)
                            .max_w(relative(0.28))
                            .truncate(),
                    )
                    .child(label(jobs::status(child), tone(child), Role::Hint))
                    .child(icon("right", MUTED, 14.)),
                );
            }
            turn = turn.child(progress);
        }
        if !job.detail.is_empty() && job.state != "planning" {
            turn = turn.child(deck_text(jobs::job_detail(job), MAIN));
        }
        let mut actions = row()
            .flex_wrap()
            .gap(px(6.))
            .children(self.bot_job_session(job, cx));
        if job.state == "waiting" {
            actions = actions.child(self.bot_main(
                ("project-reply", id),
                Action::Reply(job.id),
                "回复",
                cx,
            ));
        }
        if job.active() {
            actions = actions.child(self.bot_btn(
                ("project-cancel", id),
                Action::Ask(Change::Cancel(job.id)),
                "取消任务",
                RED,
                cx,
            ));
        } else if job.state != "done" && children.is_empty() {
            actions = actions.child(self.bot_btn(
                ("project-retry", id),
                Action::Ask(Change::Retry(job.id)),
                "重试",
                NAV_ACCENT,
                cx,
            ));
        }
        if !job.detail.is_empty() && job.state != "planning" {
            actions = actions.child(self.bot_btn(
                ("project-copy", id),
                Action::Copy(job.detail.clone()),
                "复制执行结果",
                SUB,
                cx,
            ));
        }
        turn.child(actions)
    }

    pub(in crate::ui) fn project_bot_view(&self, width: f32, cx: &Cx) -> AnyElement {
        let Some(root) = self.project_root() else {
            return info("folder", "项目 Bot", "请先打开项目或工作树").into_any_element();
        };
        let Some(bot) = self.bots.project_bot(&root) else {
            return self
                .bot_notices(
                    info("bots", "项目 Bot", "正在准备项目助手…").child(self.page_refresh(
                        "bot-refresh",
                        Act::Bots(Action::Refresh),
                        cx,
                    )),
                    cx,
                )
                .into_any_element();
        };
        let header = deck::header(
            "bots",
            "项目 Bot",
            "在主会话中讨论项目、拆分任务并查看执行结果。",
        )
        .child(
            self.page_secondary("project-open-tasks", Act::Deck(Some(Deck::Tasks)), cx)
                .debug_selector(|| "project-open-tasks".into())
                .child(icon("runs", NAV_ACCENT, 16.))
                .when(width > 480., |d| {
                    d.child(label("任务面板", MAIN, Role::Body))
                })
                .child(tag(self.bots.task_count(&root).to_string())),
        )
        .child(
            self.nav_glyph(
                "project-config",
                "gear",
                Act::Bots(Action::Configure(bot.id)),
                cx,
            )
            .debug_selector(|| "project-config".into())
            .tooltip(layout::hint("运行配置".ui_text(), None)),
        );
        let mut links = deck::tabs("project-links", width).child(
            label(
                self.workspace.project_name(&root),
                NAV_ACCENT,
                Role::Emphasis,
            )
            .max_w(relative(0.35))
            .truncate(),
        );
        for (key, doc) in [
            ("project-role", Document::Soul),
            ("project-memory", Document::Memory),
        ] {
            links = links.child(self.bot_btn(
                key,
                Action::Read(bot.id, doc),
                document_label(doc),
                SUB,
                cx,
            ));
        }
        links = links.child(self.bot_btn(
            "project-tools",
            Action::Tools(bot.id),
            "Skill 与 MCP",
            SUB,
            cx,
        ));
        let page = self.bot_notices(deck::page().child(header).child(links), cx);
        let mut body = deck::body(("project-thread", bot.id as usize)).gap(px(22.));
        if self.bots.current_thread.replace(Some(bot.id)) != Some(bot.id) {
            self.bots.project_scroll.scroll_to_bottom();
        }
        let mut turns = Vec::new();
        let mut children: HashMap<i64, Vec<&Record>> = HashMap::new();
        for job in self.bots.project_jobs(&root) {
            if job.bot == bot.id {
                turns.push(job);
            } else if let Some(parent) = job.parent {
                children.entry(parent).or_default().push(job);
            }
        }
        if turns.is_empty() {
            body=body.child(deck::intro().child(deck::tile("sparkle",NAV_ACCENT))
                .child(col().flex_1().min_w_0().gap(px(8.))
                    .child(title(self.workspace.project_name(&root)))
                    .child(deck_text("直接提问，或描述开发目标。需要执行时，项目 Bot 会将任务发送给工作区助手。",SUB))
                    .when(self.bots.count()==0,|d|d.child(row().child(self.bot_btn("project-add-assistant",Action::New,"新建助手",NAV_ACCENT,cx))))));
        }
        let shown = 24 + self.bots.board.more;
        if turns.len() > shown {
            body =
                body.child(self.bot_btn("project-history", Action::ShowMore, "显示更多", SUB, cx));
        }
        for job in turns.into_iter().take(shown).rev() {
            body = body.child(self.project_turn(
                job,
                children.get(&job.id).map_or(&[], Vec::as_slice),
                cx,
            ));
        }
        self.bot_overlays(
            page.child(scrollbars::tracked_page_viewport(
                body,
                &self.bots.project_scroll,
                cx,
            ))
            .child(self.project_composer(bot, cx)),
            cx,
        )
    }
}
