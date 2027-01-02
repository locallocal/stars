use super::*;

impl Workspace {
    // An active terminal may be parked behind the project page. Its draft
    // must not receive excerpts, prompt history, review notes or browser picks.
    pub(in crate::ui) fn stage_inspector_feedback(&mut self, text: &str) -> bool {
        if !self.on_project() {
            return self.stage_feedback(text);
        }
        let Some(id) = self.home_coordinator().map(|bot| bot.id) else {
            return false;
        };
        if self.dialog.active.is_some() && !self.project_composing() {
            return false;
        }
        self.save_project_draft();
        let draft = self.workspace.project_drafts.entry(id).or_default();
        if draft.text.len() + text.len() + usize::from(!draft.text.is_empty()) > 16_384 {
            self.error = Some("草稿已满，请缩短内容后重试".ui_text().to_string());
            return false;
        }
        if !draft.text.is_empty() {
            draft.text.push('\n');
        }
        draft.text.push_str(text);
        self.inspector.park_preview();
        self.begin_project_message(id);
        true
    }

    pub(in crate::ui) fn project_composing(&self) -> bool {
        self.on_project()
            && matches!(
                self.dialog.active,
                Some(Dialog::Field(_, Field::Bots(Action::Message(_))))
            )
    }

    pub(in crate::ui) fn save_project_draft(&mut self) {
        if let Some(Dialog::Field(_, Field::Bots(Action::Message(id)))) =
            self.dialog.active.as_ref()
        {
            self.workspace.project_drafts.entry(*id).or_default().text =
                std::mem::take(&mut self.dialog.form.text);
            self.dismiss_dialog();
        }
    }

    pub(in crate::ui::bots) fn begin_project_message(&mut self, id: i64) {
        if self.home_coordinator().is_some_and(|b| b.id == id) {
            if self.deck == Some(Deck::ProjectAgent) {
                self.bots.conversation.show_chat = true;
            }
            let draft = self.workspace.project_drafts.entry(id).or_default();
            let value = std::mem::take(&mut draft.text);
            self.field(
                &"项目管理 Bot".ui_text(),
                &value,
                Field::Bots(Action::Message(id)),
            );
        }
    }

    pub(in crate::ui::bots) fn submit_project_message(&mut self, id: i64, value: String) {
        self.workspace.project_drafts.entry(id).or_default().text = value;
        let Some(bot) = self.home_coordinator().filter(|b| b.id == id) else {
            return;
        };
        let draft = &self.workspace.project_drafts[&id];
        if draft.text.trim().is_empty() {
            self.begin_project_message(id);
            return;
        }
        let mut message = String::new();
        for reference in &draft.references {
            let Some(context) = reference.resolve(bot, &self.bots) else {
                self.bots.notice = Some(("引用已失效".ui_text().to_string(), RED));
                self.begin_project_message(id);
                return;
            };
            message.push_str(&context);
            message.push('\n');
        }
        message.push_str(&draft.text);
        if let Err(e) = crate::bots::prompt(&message) {
            self.bots.notice = Some((editor::message(&e.to_string()), RED));
            self.begin_project_message(id);
            return;
        }
        // A question holds the coordinator slot. Route the answer to the
        // waiting job instead of queueing a new turn behind its own question.
        if let Some(job) = self
            .bots
            .active_job(id)
            .filter(|job| job.state == "waiting")
        {
            self.bots.pending = Some(Change::Reply(job.id, message));
        } else {
            let root = bot.root.clone();
            self.bot_submit(Change::Run(id, message, root));
            if self.error.is_none() {
                self.workspace.project_drafts.remove(&id);
                if self.deck == Some(Deck::ProjectAgent) && self.project_live_session().is_none() {
                    // Follow the first live PTY unless the user starts another draft.
                    self.bots.conversation.show_chat = false;
                }
            }
        }
        if self.deck == Some(Deck::ProjectAgent) {
            self.bots.project_scroll.scroll_to_bottom();
        } else {
            self.expand_project_chat(id);
        }
    }

    pub(in crate::ui::bots) fn confirmed_project_reply(&mut self, job: i64) {
        if let Some(id) = self.home_coordinator().map(|b| b.id)
            && self
                .bots
                .active_job(id)
                .is_some_and(|j| j.id == job && j.state == "waiting")
        {
            self.workspace.project_drafts.remove(&id);
        }
    }

    pub(super) fn project_composer(&self, bot: &Bot, width: f32, height: f32, cx: &Cx) -> Div {
        let id = bot.id;
        let focused = self.project_composing()
            && matches!(self.dialog.active, Some(Dialog::Field(_,Field::Bots(Action::Message(current)))) if current==id);
        let placeholder = if self
            .bots
            .active_job(id)
            .is_some_and(|job| job.state == "waiting")
        {
            "回答助手的问题"
        } else {
            "向项目管理 Bot 提问，或描述要完成的任务…"
        }
        .ui_text();
        let draft = self
            .workspace
            .project_drafts
            .get(&id)
            .map(|draft| &draft.text)
            .filter(|s| !s.is_empty());
        let max_input = if height > 550. { 90. } else { 45. };
        let mut panel = col()
            .flex_none()
            .debug_selector(|| "project-composer".into())
            .mb(px(14.))
            .p(px(10.))
            .gap(px(6.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(if focused { NAV_ACCENT } else { LINE }))
            .bg(self.background_options().chat_surface());
        if let Some(draft) = self.workspace.project_drafts.get(&id)
            && !draft.references.is_empty()
        {
            panel = panel.child(self.project_chips(bot, &draft.references, cx));
        }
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
                    .max_h(px(max_input))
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
                    .max_h(px(max_input))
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
        panel.child(self.project_chat_controls(bot, width, focused, cx))
    }

    fn project_chat_controls(&self, bot: &Bot, width: f32, focused: bool, cx: &Cx) -> Div {
        let send = if focused {
            Act::Submit
        } else {
            action(Chat::Send)
        };
        let has_assistants = self.bots.assistants().any(|b| b.enabled);
        let has_tasks = self.bots.project_tasks(&bot.root).next().is_some();
        let mut controls = row().gap(px(7.));
        if bot.host.is_none() {
            controls = controls.child(
                self.page_secondary("project-files", action(Chat::PickFiles), cx)
                    .debug_selector(|| "project-files".into())
                    .child(icon("paperclip", SUB, 16.))
                    .when(width > 480., |d| d.child(icon("plus", SUB, 11.)))
                    .tooltip(layout::hint("引用本机文件".ui_text(), None)),
            );
        }
        controls
            .child(
                self.dropdown_button(
                    "project-mention",
                    dropdown::Kind::Bot(Picker::MentionAssistant),
                    cx,
                )
                .debug_selector(|| "project-mention".into())
                .child(label(
                    "@",
                    if has_assistants { SUB } else { MUTED },
                    Role::Emphasis,
                ))
                .tooltip(layout::hint(
                    if has_assistants {
                        "提及助手"
                    } else {
                        "请先新建助手"
                    }
                    .ui_text(),
                    None,
                )),
            )
            .child(
                self.dropdown_button(
                    "project-cite-task",
                    dropdown::Kind::Bot(Picker::CiteTask),
                    cx,
                )
                .debug_selector(|| "project-cite-task".into())
                .child(icon("checklist", if has_tasks { SUB } else { MUTED }, 15.))
                .when(width > 450., |d| {
                    d.child(label("引用任务", SUB, Role::Hint))
                })
                .tooltip(layout::hint(
                    if has_tasks {
                        "引用任务"
                    } else {
                        "暂无任务"
                    }
                    .ui_text(),
                    None,
                )),
            )
            .when(self.deck == Some(Deck::ProjectHome), |d| {
                d.child(
                    self.page_secondary("project-open-agent", action(Chat::Agent), cx)
                        .debug_selector(|| "project-open-agent".into())
                        .child(icon("terminal", NAV_ACCENT, 16.))
                        .when(width > 650., |d| d.child(label("Agent", SUB, Role::Hint)))
                        .tooltip(layout::hint("打开项目 Agent".ui_text(), None)),
                )
            })
            .child(grow())
            .when(focused && width > 760., |d| {
                d.child(label("⇧↵ 换行", MUTED, Role::Key))
            })
            .child(
                self.page_primary("submit-project-message", send, cx)
                    .debug_selector(|| "submit-project-message".into())
                    .child(label("发送 ↵", CANVAS, Role::Emphasis)),
            )
    }
}
