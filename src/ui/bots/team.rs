use super::*;

fn template_tile(index: usize) -> Div {
    let colors = [BLUE, NAV_ACCENT, RED, GREEN, NAV_ACCENT, BLUE];
    deck::tile(TEMPLATES[index].icon, colors[index % colors.len()])
}

impl Workspace {
    fn bot_intro(&self, width: f32, cx: &Cx) -> Div {
        let show_art = px(width) >= Role::Body.width_for(48) + px(350.);
        deck::intro()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(9.))
                    .child(label("创建你的第一个任务助手", MAIN, Role::Page).whitespace_normal())
                    .child(deck_text(
                        "选择运行环境、Agent 和账号。助手在工作区内共享，拥有独立的角色和长期记忆。",
                        SUB,
                    ))
                    .child(
                        row().pt(px(4.)).child(
                            self.bot_btn("bot-blank", Action::New, "自定义助手", NAV_ACCENT, cx)
                                .child(icon("right", NAV_ACCENT, 14.)),
                        ),
                    ),
            )
            .when(show_art, |d| {
                d.child(deck::orbit(
                    ["codex", "claude", "agy"]
                        .map(|agent| preset(agent).icon(19.).into_any_element()),
                ))
            })
    }

    fn bot_gallery(&self, width: f32, cx: &Cx) -> Div {
        let columns = if px(width) >= Role::Body.width_for(78) + px(160.) {
            3
        } else {
            2
        };
        let mut grid = col()
            .flex_none()
            .gap(px(12.))
            .debug_selector(|| "bot-gallery".into());
        for group in (0..TEMPLATES.len()).step_by(columns) {
            let mut tiles = div().flex().flex_row().flex_none().gap(px(12.));
            for (i, t) in TEMPLATES.iter().enumerate().skip(group).take(columns) {
                let button = self
                    .plain_button(("bot-template", i), Act::Bots(Action::Template(i)), cx)
                    .debug_selector(move || format!("bot-template-{i}"))
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_auto()
                    .items_start()
                    .rounded(px(11.))
                    .p(px(16.))
                    .gap(px(11.))
                    .bg(rgb(SURFACE))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .hover(|d| d.border_color(tint(NAV_ACCENT, 0.75)).bg(rgb(RAISED)))
                    .active(|d| d.bg(gpui::rgb(themes::navigation().selected)))
                    .child(
                        row()
                            .w_full()
                            .gap(px(10.))
                            .child(template_tile(i))
                            .child(
                                label(t.name, MAIN, Role::Heading)
                                    .min_w_0()
                                    .flex_1()
                                    .whitespace_normal(),
                            )
                            .child(icon("open", MUTED, 15.)),
                    )
                    .child(
                        label(t.summary, SUB, Role::Body)
                            .w_full()
                            .whitespace_normal(),
                    )
                    .child(
                        row().w_full().flex_grow().items_end().child(
                            row()
                                .gap(px(6.))
                                .child(icon(
                                    if t.rule.starts_with("event:") {
                                        "activity"
                                    } else {
                                        "clock"
                                    },
                                    MUTED,
                                    14.,
                                ))
                                .child(
                                    label(
                                        schedule_title(schedule::label(t.rule)),
                                        SUB,
                                        Role::Caption,
                                    )
                                    .truncate(),
                                ),
                        ),
                    );
                tiles = tiles.child(button);
            }
            grid = grid.child(tiles);
        }
        grid
    }

    pub(super) fn bots_team(
        &self,
        mut body: Stateful<Div>,
        needs: usize,
        width: f32,
        cx: &Cx,
    ) -> Stateful<Div> {
        let state = &self.bots;
        let empty = state.count() == 0;
        if needs > 0 {
            body = body.child(
                layout::Sidebar::interactive(
                    self.plain_button("bot-unresolved", Act::Bots(Action::Inbox), cx),
                    false,
                )
                .bg(tint(GOLD, 0.09))
                .h(button_height() + px(10.))
                .child(dot(GOLD))
                .child(label(tr!("待办请求  {0}", needs), GOLD, Role::Emphasis))
                .child(grow())
                .child(label("查看待办", GOLD, Role::Body))
                .child(icon("right", GOLD, 15.)),
            );
        }
        if empty {
            body = body.child(self.bot_intro(width, cx));
        }
        let show = empty || state.templates_open;
        let heading = row()
            .flex_none()
            .gap(px(9.))
            .child(icon("grid", NAV_ACCENT, 16.))
            .child(title("助手模板"))
            .child(tag(TEMPLATES.len().to_string()))
            .child(fitted_label(
                "选择模板，预览角色和建议任务",
                SUB,
                Role::Hint,
            ))
            .when(!empty, |d| {
                d.child(
                    self.bot_btn(
                        "toggle-templates",
                        Action::ToggleTemplates,
                        if show { "收起" } else { "展开" },
                        SUB,
                        cx,
                    )
                    .debug_selector(|| "toggle-templates".into())
                    .child(icon(if show { "down" } else { "right" }, SUB, 14.)),
                )
            });
        body = body.child(heading);
        if show {
            body = body.child(self.bot_gallery(width, cx));
        }
        if !empty {
            let mut bots = state.assistants().collect::<Vec<_>>();
            bots.sort_by_key(|b| Some(b.id) != state.recent);
            let columns = if px(width) > Role::Body.width_for(100) + px(200.) {
                2
            } else {
                1
            };
            for group in bots.chunks(columns) {
                let cards = div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .gap(px(14.))
                    .children(group.iter().map(|b| self.bot_card(b, cx)))
                    .when(group.len() < columns, |d| d.child(grow()));
                body = body.child(cards);
            }
        }
        body
    }

    fn bot_controls(&self, b: &Bot, active: Option<&Record>, cx: &Cx) -> Div {
        let id = b.id as usize;
        let mut actions = row().flex_wrap().gap(px(6.));
        if b.enabled {
            actions =
                actions.child(self.bot_main(("bot-run", id), Action::Run(b.id), "分配任务", cx));
        }
        if let Some(j) = active {
            if j.waiting() {
                actions =
                    actions.child(self.bot_main(("bot-answer", id), Action::Inbox, "处理请求", cx));
            }
            if let Some(session) = j.session {
                actions = actions.child(
                    self.button(("bot-live", id), Act::Session(session), cx)
                        .child(icon("terminal", BLUE, 14.))
                        .child(label("打开会话", BLUE, Role::Body)),
                );
            }
        }
        actions = actions
            .child(self.bot_btn(
                ("bot-queue", id),
                Action::Queue(b.id),
                tr!("任务队列 · {0}", self.bots.queue_len(b.id)),
                NAV_ACCENT,
                cx,
            ))
            .child(self.bot_btn(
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
                ("bot-plans", id),
                Action::Target(b.id),
                "添加自动化",
                BLUE,
                cx,
            ))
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
        if !b.enabled
            && !self
                .bots
                .data
                .jobs
                .iter()
                .any(|j| j.bot == b.id && j.active())
        {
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

    fn bot_card(&self, b: &Bot, cx: &Cx) -> Div {
        let id = b.id as usize;
        let agent = preset(&b.agent);
        let latest = self
            .bots
            .latest_jobs
            .get(&b.id)
            .map(|&index| &self.bots.data.jobs[index]);
        let active = self.bots.active_job(b.id);
        let (status, ink) = if let Some(j) = active {
            (j.label(), tone(j))
        } else if !b.enabled {
            ("已暂停", MUTED)
        } else {
            ("就绪", GREEN)
        };
        let mut card = card()
            .debug_selector(move || format!("bot-card-{id}"))
            .flex_1()
            .min_w_0()
            .when(self.bots.recent == Some(b.id), |d| {
                d.border_color(tint(NAV_ACCENT, 0.6))
            })
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        row()
                            .size(px(36.))
                            .justify_center()
                            .bg(rgb(CODE))
                            .rounded(px(9.))
                            .child(agent.icon(20.)),
                    )
                    .child(
                        col()
                            .min_w_0()
                            .gap(px(2.))
                            .child(label(format!("@{}", b.name), MAIN, Role::Heading).truncate())
                            .child(
                                label(
                                    format!("{}  ·  {}", agent.name, self.bot_profile_name(b)),
                                    SUB,
                                    Role::Caption,
                                )
                                .truncate(),
                            ),
                    )
                    .child(grow())
                    .when_some(template_for(b), |d, t| {
                        d.child(label(t.name, SUB, Role::Hint).truncate())
                    })
                    .child(pill(status, ink)),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(icon("hosts", MUTED, 14.))
                    .child(label(self.bot_host_name(b.host), SUB, Role::Body).truncate())
                    .when_some(active, |d, job| {
                        d.child(icon("folder", MUTED, 14.)).child(fitted_label(
                            name(&job.root),
                            SUB,
                            Role::Body,
                        ))
                    }),
            );
        if let Some(job) = active.or(latest) {
            card = card.child(
                row().gap(px(7.)).child(dot(tone(job))).child(
                    label(
                        format!(
                            "{}  ·  {}",
                            schedule::time(job.started),
                            line(&job.goal, 90)
                        ),
                        SUB,
                        Role::Hint,
                    )
                    .truncate(),
                ),
            );
        }
        if latest.is_none() && !b.goal.is_empty() {
            card = card.child(
                row()
                    .gap(px(6.))
                    .child(icon("chat", MUTED, 14.))
                    .child(fitted_label(line(&b.goal, 100), SUB, Role::Hint)),
            );
        }
        card.child(div().h(px(1.)).bg(rgb(BORDER)))
            .child(self.bot_controls(b, active, cx))
    }
}
