//! A project's configuration and task board share one scroll surface. The
//! coordinator stays in reach while the board or its detail view scrolls.
use super::*;

fn summary_card() -> Div {
    deck_card().flex_1().py(px(9.)).px(px(16.)).gap(px(5.))
}

fn summary_heading(symbol: &'static str, title: &'static str) -> Div {
    row()
        .gap(px(9.))
        .pb(px(5.))
        .border_b_1()
        .border_color(rgb(BORDER))
        .child(icon(symbol, NAV_ACCENT, 19.))
        .child(label(title, MAIN, Role::Emphasis).min_w_0().truncate())
}

fn summary_row() -> Div {
    row()
        .h(button_height())
        .gap(px(10.))
        .min_w_0()
        .overflow_hidden()
}

fn branch_tag(branch: &str) -> Div {
    row()
        .min_w_0()
        .max_w(relative(0.36))
        .px(px(9.))
        .py(px(4.))
        .gap(px(6.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(6.))
        .child(icon("branch", SUB, 14.))
        .child(
            label(branch.to_owned(), MAIN, Role::Hint)
                .min_w_0()
                .truncate(),
        )
}

fn display_path(root: &Path) -> String {
    static HOME: std::sync::LazyLock<Option<PathBuf>> =
        std::sync::LazyLock::new(std::env::home_dir);
    if let Some(home) = HOME.as_deref()
        && let Ok(relative) = root.strip_prefix(home)
    {
        return Path::new("~").join(relative).display().to_string();
    }
    root.display().to_string()
}

impl Workspace {
    pub(in crate::ui) fn back_from_project_panel(&mut self) -> bool {
        if self.bots.selected_task().is_some() {
            self.bots.close_task();
            return true;
        }
        self.collapse_project_chat()
    }

    pub(in crate::ui) fn home_coordinator(&self) -> Option<&Bot> {
        if self.deck != Some(Deck::ProjectHome) {
            return None;
        }
        self.bots.project_bot(&self.project.as_ref()?.root)
    }

    // A temporary terminal can stay selected behind the project page. Keep its
    // usage, account and model out of the coordinator's status capsule.
    pub(in crate::ui) fn status_session(&self) -> Option<&Session> {
        if self.deck != Some(Deck::ProjectHome) {
            return self.library.active();
        }
        let bot = self.home_coordinator()?;
        let session = self
            .bots
            .project_jobs(&bot.root)
            .filter(|job| job.bot == bot.id)
            .find_map(|job| job.session)?;
        self.library.items.iter().find(|s| {
            s.id == session
                && s.bot_managed()
                && s.root == bot.root
                && s.agent == bot.agent
                && s.link.profile == bot.profile
                && self.hosts.belongs(session, bot.host)
        })
    }

    pub(in crate::ui) fn project_home(&self, width: f32, height: f32, cx: &Cx) -> AnyElement {
        let Some(project) = self.project.as_deref() else {
            return info("folder", "项目主页", "请先打开项目").into_any_element();
        };
        let root = &project.root;
        let Some(bot) = self.bots.project_bot(root) else {
            return self
                .bot_notices(
                    info("bots", "项目管理 Bot", "正在准备项目助手…").child(self.page_refresh(
                        "bot-refresh",
                        Act::Bots(Action::Refresh),
                        cx,
                    )),
                    cx,
                )
                .into_any_element();
        };
        let inset = if width < 830. { 14. } else { 20. };
        let inner = width - 2. * inset;
        let name = self.workspace.project_name(root);
        let branch = project.branch.as_str();
        let git = project.is_git && !branch.is_empty();
        let title = row()
            .debug_selector(|| "project-title".into())
            .min_w_0()
            .flex_none()
            .gap(px(12.))
            .child(icon("folder", NAV_ACCENT, 27.))
            .child(label(name, MAIN, Role::Page).min_w_0().truncate())
            .when(git, |d| d.child(branch_tag(branch)))
            .child(grow())
            .child(
                self.page_secondary(
                    "project-chat-history",
                    Act::Bots(Action::ChatHistory(bot.id)),
                    cx,
                )
                .debug_selector(|| "project-chat-history".into())
                .child(icon("clock", SUB, 16.))
                .child(label("对话记录", MAIN, Role::Body)),
            );
        let summary = div()
            .flex()
            .flex_row()
            .debug_selector(|| "project-summary".into())
            .flex_none()
            .gap(px(14.))
            .child(self.project_settings(root, git.then_some(branch), cx))
            .child(self.coordinator_settings(bot, inner, cx));
        let scroll_key = self
            .bots
            .selected_task()
            .map_or(("project-home", bot.id as usize), |task| {
                ("project-task-detail", task as usize)
            });
        let body = deck::body(scroll_key)
            .debug_selector(|| "project-home".into())
            .px(px(inset))
            .pt(px(16.))
            .gap(px(18.))
            .child(title)
            .child(summary)
            .child(self.project_kanban(inner, cx));
        let page = self
            .bot_notices(deck::page(), cx)
            .child(scrollbars::page_viewport(body, cx))
            .child(self.project_conversation(bot, width, height, cx));
        self.bot_overlays(page, cx)
    }

    fn project_settings(&self, root: &Path, branch: Option<&str>, cx: &Cx) -> Div {
        let edit = self
            .nav_glyph(
                "project-edit",
                "edit-file",
                Act::Space(spaces::Action::Form(spaces::Form::RenameProject(
                    root.to_owned(),
                ))),
                cx,
            )
            .debug_selector(|| "project-edit".into())
            .tooltip(layout::hint("重命名项目".ui_text(), None));
        let path = root.display().to_string();
        let directory = self
            .plain_button(
                "project-directory",
                Act::Space(spaces::Action::Reveal(root.to_owned())),
                cx,
            )
            .debug_selector(|| "project-directory".into())
            .px_0()
            .min_w_0()
            .flex_1()
            .tooltip(layout::hint(
                path.clone().into(),
                Some("打开目录".ui_text().to_string()),
            ))
            .child(fitted_label(display_path(root), MAIN, Role::Body));
        let copy = self
            .nav_glyph("project-copy", "copy", Act::Bots(Action::Copy(path)), cx)
            .debug_selector(|| "project-copy".into())
            .tooltip(layout::hint("复制路径".ui_text(), None));
        let field = |text| {
            label(text, SUB, Role::Body)
                .min_w_0()
                .max_w(relative(0.4))
                .truncate()
        };
        summary_card()
            .child(
                summary_heading("folder", "项目配置")
                    .child(grow())
                    .child(edit),
            )
            .child(
                summary_row()
                    .child(field("项目目录"))
                    .child(directory)
                    .child(copy),
            )
            .child(
                summary_row()
                    .child(field("工作区"))
                    .child(fitted_label(self.workspace.title(), MAIN, Role::Body))
                    .when_some(branch, |d, name| d.child(branch_tag(name))),
            )
    }

    fn coordinator_settings(&self, bot: &Bot, inner: f32, cx: &Cx) -> Div {
        let (status, ink) = if self.bots.stopped.is_some() || !bot.enabled {
            ("已暂停", MUTED)
        } else if let Some(job) = self.bots.active_job(bot.id) {
            (job.label(), tone(job))
        } else if self.bots.queue_len(bot.id) > 0 {
            ("排队中", GOLD)
        } else {
            ("就绪", GREEN)
        };
        let edit = self
            .nav_glyph(
                "project-config",
                "gear",
                Act::Bots(Action::Configure(bot.id)),
                cx,
            )
            .debug_selector(|| "project-config".into())
            .tooltip(layout::hint("运行配置".ui_text(), None));
        let agent = preset(&bot.agent);
        let account = if bot.profile == 0 && bot.host.is_none() {
            "默认账号".ui_text().to_string()
        } else {
            self.bot_profile_name(bot)
        };
        let configuration = format!(
            "{}   ·   {}   ·   {}",
            agent.name,
            self.bot_host_name(bot.host),
            account
        );
        let mut actions = summary_row().gap(px(4.));
        for (key, text, action) in [
            (
                "project-role",
                document_label(Document::Soul),
                Action::Read(bot.id, Document::Soul),
            ),
            (
                "project-memory",
                document_label(Document::Memory),
                Action::Read(bot.id, Document::Memory),
            ),
            (
                "project-tools",
                "Skill 与 MCP".ui_text(),
                Action::Tools(bot.id),
            ),
        ] {
            let button = self
                .plain_button(key, Act::Bots(action), cx)
                .debug_selector(move || key.into())
                .tooltip(layout::hint(text.clone(), None))
                .when(px(inner) < Role::Body.width_for(86) + px(240.), |d| {
                    d.flex_1()
                })
                .min_w_0()
                .flex_shrink()
                .justify_center()
                .px(px(6.))
                .child(label(text, SUB, Role::Body).min_w_0().truncate());
            actions = actions.child(layout::Sidebar::interactive(button, false));
        }
        summary_card()
            .child(
                summary_heading("bots", "项目管理 Bot")
                    .child(dot(ink))
                    .child(
                        label(status, ink, Role::Hint)
                            .max_w(relative(0.32))
                            .min_w_0()
                            .truncate(),
                    )
                    .child(grow())
                    .child(edit),
            )
            .child(summary_row().child(agent.icon(18.)).child(fitted_label(
                configuration,
                MAIN,
                Role::Body,
            )))
            .child(actions)
    }
}
