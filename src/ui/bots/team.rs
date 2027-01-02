use super::*;

impl Workspace {
    pub(super) fn assistant_list(&self, page: deck::PageLayout, cx: &Cx) -> Stateful<Div> {
        let state = &self.bots;
        let body = deck::body(page, "bot-list").gap(px(10.));
        let mut assistants = state.listed_assistants().peekable();
        if assistants.peek().is_none() {
            return body.child(
                card()
                    .items_center()
                    .py(px(26.))
                    .gap(px(8.))
                    .child(deck::orbit(
                        ["codex", "claude", "agy"]
                            .map(|agent| preset(agent).icon(19.).into_any_element()),
                    ))
                    .child(title("暂无助手"))
                    .child(
                        label("点击右上角的新建助手，创建第一位助手。", MUTED, Role::Hint)
                            .whitespace_normal(),
                    ),
            );
        }
        let agent_title = self.assistant_titles();
        body.children(assistants.map(|bot| {
            let id = bot.id;
            self.plain_button(("bot-card", id as usize), Act::Bots(Action::Detail(id)), cx)
                .debug_selector(move || format!("bot-card-{id}"))
                .w_full()
                .h_auto()
                .min_w_0()
                .gap(px(14.))
                .p(px(15.))
                .rounded(px(10.))
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(BORDER))
                .when(state.recent == Some(id), |d| {
                    d.border_color(tint(NAV_ACCENT, 0.6))
                })
                .hover(|d| d.bg(rgb(RAISED)).border_color(tint(NAV_ACCENT, 0.5)))
                .child(self.bot_avatar(bot, 42.))
                .child(self.assistant_identity(bot, agent_title(bot)))
                .child(self.assistant_status(bot))
                .child(icon("right", MUTED, 16.))
        }))
    }

    fn assistant_identity(&self, bot: &Bot, runtime: String) -> Div {
        let id = bot.id as usize;
        let summary = format!(
            "{runtime}  ·  {}  ·  {}",
            self.bot_host_name(bot.host),
            self.bot_profile_name(bot)
        );
        col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(label(format!("@{}", bot.name), MAIN, Role::Heading).truncate())
            .child(
                label(summary.clone(), SUB, Role::Caption)
                    .id(("assistant-runtime", id))
                    .debug_selector(move || format!("assistant-runtime-{id}"))
                    .tooltip(layout::hint(summary.into(), None))
                    .truncate(),
            )
    }

    fn assistant_status(&self, bot: &Bot) -> Div {
        if let Some(job) = self
            .bots
            .first_job(bot.id)
            .filter(|j| bot.enabled || j.executing())
        {
            pill(job.label(), tone(job))
        } else if !bot.enabled {
            pill("已暂停", MUTED)
        } else {
            pill("就绪", GREEN)
        }
    }

    pub(super) fn assistant_detail(
        &self,
        bot: &Bot,
        page: deck::PageLayout,
        cx: &Cx,
    ) -> Stateful<Div> {
        let id = bot.id as usize;
        let profile = card()
            .debug_selector(move || format!("bot-detail-{id}"))
            .child(
                row()
                    .gap(px(16.))
                    .child(self.avatar_button(bot, 64., cx))
                    .child(self.assistant_identity(bot, self.bot_agent_title(bot)))
                    .child(self.assistant_status(bot)),
            )
            .child(div().h(px(1.)).bg(rgb(BORDER)))
            .child(self.bot_controls(bot, cx));
        let body = deck::body(page, ("bot-detail", id)).child(profile);
        self.assistant_queue(body, bot, cx)
    }

    fn bot_controls(&self, b: &Bot, cx: &Cx) -> Div {
        let id = b.id as usize;
        let mut actions = row().flex_wrap().gap(px(7.)).child(self.bot_btn(
            ("bot-config", id),
            Action::Configure(b.id),
            "运行配置",
            SUB,
            cx,
        ));
        for (key, doc) in [
            ("bot-soul", Document::Soul),
            ("bot-memory", Document::Memory),
        ] {
            actions = actions.child(
                self.bot_btn(
                    (key, id),
                    Action::Read(b.id, doc),
                    document_label(doc),
                    MAIN,
                    cx,
                )
                .tooltip(layout::hint(doc.name().into(), None)),
            );
            if let Some(text) = self.bots.unsaved.get(&(b.id, doc)) {
                actions = actions.child(self.bot_btn(
                    SharedString::from(format!("bot-draft-{id}-{key}")),
                    Action::Copy(text.clone()),
                    tr!("复制 {0} 未保存草稿", document_label(doc)),
                    GOLD,
                    cx,
                ));
            }
        }
        actions = actions
            .child(
                self.bot_btn(
                    ("bot-tools", id),
                    Action::Tools(b.id),
                    "Skill 与 MCP",
                    NAV_ACCENT,
                    cx,
                )
                .debug_selector(move || format!("bot-tools-{id}")),
            )
            .child(self.bot_btn(
                ("bot-home", id),
                Action::Copy(b.home.display().to_string()),
                "复制目录路径",
                SUB,
                cx,
            ))
            .child(self.bot_btn(
                ("bot-toggle", id),
                Action::Apply(Change::Toggle(b.id, !b.enabled)),
                if b.enabled { "暂停" } else { "恢复" },
                SUB,
                cx,
            ));
        if !b.enabled && !self.bots.queues.contains_key(&b.id) {
            actions = actions.child(self.bot_btn(
                ("bot-archive", id),
                Action::Ask(Change::Archive(b.id)),
                "归档",
                RED,
                cx,
            ));
        }
        actions
    }
}
