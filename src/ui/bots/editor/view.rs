use super::*;

fn template_width() -> Pixels {
    (Role::Body.width_for(15) + px(60.)).clamp(px(184.), px(235.))
}

fn field_label(key: &'static str) -> Div {
    label(key, SUB, Role::Emphasis).flex_none()
}

impl Workspace {
    fn bot_template_list(&self, cx: &Cx) -> Div {
        let mut list = col()
            .id("bot-editor-templates")
            .p(px(12.))
            .gap(px(5.))
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(label("角色模板", SUB, Role::Hint).p(px(8.)));
        for (key, index) in std::iter::once(None)
            .chain((0..TEMPLATES.len()).map(Some))
            .enumerate()
        {
            let selected = self.bots.creator.template == index;
            let (symbol, text) = index.map_or(("plus", "自定义助手"), |i| {
                (TEMPLATES[i].icon, TEMPLATES[i].name)
            });
            let button = self
                .plain_button(("bot-preset", key), edit(Edit::Template(index)), cx)
                .debug_selector(move || format!("bot-preset-{key}"))
                .when_some(index, |button, i| {
                    button.tooltip(layout::hint(TEMPLATES[i].summary.ui_text(), None))
                })
                .min_h(button_height() + px(8.))
                .h_auto()
                .py(px(7.))
                .gap(px(9.))
                .child(layout::Sidebar::symbol(symbol, selected, 16.))
                .child(
                    label(text, if selected { NAV_ACCENT } else { MAIN }, Role::Body)
                        .min_w_0()
                        .flex_1()
                        .whitespace_normal(),
                );
            list = list.child(layout::Sidebar::interactive(button, selected));
        }
        col()
            .w(template_width())
            .flex_none()
            .h_full()
            .child(scrollbars::page_viewport(list, cx))
    }

    fn bot_name_field(&self, cx: &Cx) -> Div {
        let form = &self.dialog.form;
        let chars = form.text.chars().count();
        let invalid = !form.text.is_empty() && crate::bots::validate_name(&form.text).is_err();
        let (line, index) = form.single_line(
            (!self.bot_editor_locked()).then_some(self.marked.as_str()),
            "例如 Reviewer".ui_text(),
            Some(self.dialog.form_scroll.clone()),
        );
        col()
            .flex_none()
            .gap(px(7.))
            .child(
                row()
                    .child(field_label("助手名称"))
                    .child(grow())
                    .child(label(
                        format!("{chars}/24"),
                        if invalid { RED } else { MUTED },
                        Role::Key,
                    )),
            )
            .child(
                row()
                    .id("bot-name")
                    .debug_selector(|| "bot-name".into())
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                            if w.bot_editor_locked() {
                                return;
                            }
                            w.focus.focus(win);
                            w.dropdown = None;
                            w.marked.clear();
                            w.dialog.form.click_at(index(e.position.x), e.click_count);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .h(button_height() + px(7.))
                    .px(px(11.))
                    .gap(px(6.))
                    .border_1()
                    .border_color(rgb(if invalid { RED } else { NAV_ACCENT }))
                    .rounded(px(7.))
                    .bg(rgb(CODE))
                    .child(label("@", MUTED, Role::Code))
                    .child(line),
            )
    }

    fn bot_agent_picker(&self, cx: &Cx) -> Div {
        let selected = self.bot_agent();
        let form = &self.bots.creator;
        let session = form
            .editing
            .and_then(|id| self.bots.data.bot(id))
            .filter(|bot| {
                selected == Some(bot.agent.as_str())
                    && form.profile == bot.profile
                    && form.host == bot.host
            })
            .and_then(|bot| self.bot_session(bot));
        let mut list = row().flex_wrap().gap(px(7.));
        let mut any = false;
        for agent in AGENTS.iter().filter(|p| self.agent_available_for_bot(p.id)) {
            any = true;
            let active = selected == Some(agent.id);
            let btn = self
                .plain_button(
                    SharedString::from(format!("bot-agent-{}", agent.id)),
                    edit(Edit::Agent(agent.id)),
                    cx,
                )
                .debug_selector(move || format!("bot-agent-{}", agent.id))
                .h(button_height() + px(4.))
                .border_1()
                .border_color(rgb(if active { NAV_ACCENT } else { LINE }))
                .bg(rgb(CODE))
                .child(agent.icon(17.))
                .child(label(agent.name, MAIN, Role::Body))
                .child(icon("check", NAV_ACCENT, 13.).opacity(if active { 1. } else { 0. }));
            list = list.child(layout::Sidebar::interactive(btn, active));
        }
        let configure = layout::Sidebar::interactive(
            self.plain_button("bot-programs", edit(Edit::Programs), cx),
            false,
        )
        .debug_selector(|| "bot-programs".into())
        .child(icon("gear", NAV_ACCENT, 14.))
        .child(label("配置 CLI", NAV_ACCENT, Role::Hint));
        col()
            .flex_none()
            .gap(px(4.))
            .child(
                row()
                    .gap(px(10.))
                    .child(field_label("Agent"))
                    .when_some(selected, |d, _| {
                        let model = runtime::model_name(session);
                        let name: SharedString =
                            if session.is_some_and(|s| !s.metrics.model.trim().is_empty()) {
                                format!("{} · {model}", "模型".ui_text()).into()
                            } else {
                                model
                            };
                        d.child(
                            label(name.clone(), SUB, Role::Hint)
                                .id("bot-editor-model")
                                .debug_selector(|| "bot-editor-model".into())
                                .tooltip(layout::hint(name, None))
                                .min_w_0()
                                .truncate(),
                        )
                    })
                    .child(grow())
                    .child(configure),
            )
            .when(any, |d| d.child(list))
            .when(!any, |d| d.child(deck_text("请先配置可用的 Agent", GOLD)))
    }

    fn bot_picker(&self, kind: Picker, cx: &Cx) -> Div {
        let form = &self.bots.creator;
        let active = self.dropdown_open(dropdown::Kind::Bot(kind));
        let (id, title, symbol, value) = match kind {
            Picker::Host => (
                "bot-host",
                "运行环境",
                "hosts",
                self.bot_host_name(form.host),
            ),
            Picker::Account => (
                "bot-account",
                "账号",
                "profile",
                if form.host.is_some() {
                    "环境默认账号".ui_text().to_string()
                } else {
                    self.profile_label(form.profile)
                },
            ),
            _ => return div(),
        };
        let control = self
            .dropdown_button(id, dropdown::Kind::Bot(kind), cx)
            .debug_selector(move || id.into())
            .gap(px(8.))
            .w_full()
            .tooltip(layout::hint(value.clone().into(), None))
            .h(button_height() + px(7.))
            .border_1()
            .border_color(rgb(if active { NAV_ACCENT } else { LINE }))
            .bg(rgb(CODE))
            .child(icon(symbol, SUB, 15.))
            .child(fitted_label(value, MAIN, Role::Body))
            .child(icon("down", SUB, 15.));
        col()
            .min_w_0()
            .gap(px(7.))
            .child(field_label(title))
            .child(control)
    }

    pub(in crate::ui) fn bot_dropdown_available(&self, kind: Picker) -> bool {
        match kind {
            Picker::Host | Picker::Account => self.bot_editor_open() && !self.bot_editor_locked(),
            _ => {
                (self.on_project() || self.deck == Some(Deck::Bots))
                    && !self.bot_confirming()
                    && self.dialog.active.is_none()
            }
        }
    }

    pub(in crate::ui) fn bot_choices(&self, kind: Picker) -> Vec<dropdown::Choice> {
        let form = &self.bots.creator;
        let mut choices = Vec::new();
        let mut add = |symbol: &'static str, title, selected, action| {
            let mut choice = dropdown::Choice::new(title, selected, action);
            choice.icon = Some(symbol);
            choices.push(choice);
        };
        match kind {
            Picker::Host => {
                add(
                    "hosts",
                    "本机".ui_text().to_string(),
                    form.host.is_none(),
                    edit(Edit::Host(None)),
                );
                for cfg in self.hosts.configs().iter().filter(|c| c.managed()) {
                    add(
                        "hosts",
                        cfg.name.clone(),
                        form.host == Some(cfg.id),
                        edit(Edit::Host(Some(cfg.id))),
                    );
                }
            }
            Picker::Account if form.host.is_some() => {
                add(
                    "profile",
                    "环境默认账号".ui_text().to_string(),
                    true,
                    edit(Edit::Profile(0)),
                );
            }
            Picker::Account => {
                for id in std::iter::once(0)
                    .chain(self.profiles.iter().map(|p| p.id).filter(|&id| id != 0))
                {
                    add(
                        "profile",
                        self.profile_label(id),
                        form.profile == id,
                        edit(Edit::Profile(id)),
                    );
                }
            }
            Picker::MentionAssistant | Picker::CiteTask => {
                return self.project_reference_choices(kind);
            }
            _ => return self.task_choices(kind),
        }
        choices
    }

    fn bot_template_preview(&self, i: usize) -> Div {
        let template = &TEMPLATES[i];
        col()
            .flex_none()
            .p(px(13.))
            .gap(px(8.))
            .rounded(px(9.))
            .bg(tint(NAV_ACCENT, 0.065))
            .child(
                row()
                    .gap(px(7.))
                    .child(icon(template.icon, NAV_ACCENT, 16.))
                    .child(fitted_label(template.name, NAV_ACCENT, Role::Emphasis))
                    .child(label(
                        schedule_title(schedule::label(template.rule)),
                        SUB,
                        Role::Caption,
                    )),
            )
            .child(label(template.soul, SUB, Role::Hint).whitespace_normal())
            .child(div().h(px(1.)).bg(tint(SUB, 0.16)))
            .child(label("建议任务", MAIN, Role::Emphasis))
            .child(label(template.goal, SUB, Role::Hint).whitespace_normal())
    }

    pub(in crate::ui) fn bot_editor(&self, viewport: Size<Pixels>, cx: &Cx) -> AnyElement {
        let c = &self.bots.creator;
        let w = (viewport.width - px(36.)).min(Role::Body.width_for(77) + px(220.));
        let h = (viewport.height - px(42.)).min(if c.editing.is_some() {
            Role::Body.line_height() * 11. + px(388.)
        } else {
            Role::Body.line_height() * 12. + px(490.)
        });
        let heading = row()
            .flex_none()
            .px(px(20.))
            .py(px(15.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(icon("bots", NAV_ACCENT, 21.))
            .child(label(
                if c.editing.is_some() {
                    "运行配置"
                } else {
                    "新建助手"
                },
                MAIN,
                Role::Page,
            ))
            .child(grow())
            .child(self.nav_glyph("bot-close", "x", Act::Dismiss, cx));
        // Wrapped agent and avatar rows need the final inner width before
        // GPUI measures their height inside the scrollable viewport.
        let fields = col()
            .id("bot-editor-form")
            .debug_selector(|| "bot-editor-form".into())
            .w(w - px(2.)
                - if c.editing.is_none() {
                    template_width()
                } else {
                    px(0.)
                })
            .min_w_0()
            .p(px(20.))
            .gap(px(15.))
            .when(c.editing.is_none(), |d| {
                d.child(self.bot_name_field(cx)).child(self.avatar_options(
                    &c.avatar,
                    self.bot_agent(),
                    cx,
                ))
            })
            .when_some(c.editing.and_then(|id| self.bots.data.bot(id)), |d, bot| {
                d.child(title(format!("@{}", bot.name)))
            })
            .child(
                row()
                    .flex_none()
                    .gap(px(12.))
                    .child(self.bot_picker(Picker::Host, cx).flex_1())
                    .child(self.bot_picker(Picker::Account, cx).w(relative(0.33))),
            )
            .child(self.bot_agent_picker(cx))
            .when(c.host.is_some(), |d| {
                d.child(deck_text(
                    "使用环境内已安装的 Agent 和已登录的账号，不会传输本机凭据。",
                    GOLD,
                ))
            })
            .when_some(c.template, |d, i| d.child(self.bot_template_preview(i)))
            .when(
                c.template.is_none() && c.editing.is_none() && c.host.is_none(),
                |d| {
                    d.child(
                        deck_text(
                            "创建后可在「角色设定」中定义职责，在「长期记忆」中记录项目经验。",
                            SUB,
                        )
                        .flex_none()
                        .rounded(px(9.))
                        .p(px(14.))
                        .bg(rgb(CODE)),
                    )
                },
            );
        let error = c
            .error
            .as_ref()
            .filter(|(name, _)| *name == self.dialog.form.text)
            .map(|(_, error)| error)
            .or(self.bots.stopped.as_ref());
        let mut footer = col()
            .flex_none()
            .gap(px(9.))
            .border_t_1()
            .border_color(rgb(BORDER))
            .px(px(18.))
            .py(px(13.));
        if let Some(error) = error {
            footer = footer.child(
                label(error.clone(), RED, Role::Hint)
                    .id("bot-create-message")
                    .max_h(Role::Hint.line_height() * 3.)
                    .overflow_y_scroll()
                    .debug_selector(|| "bot-create-error".into())
                    .whitespace_normal(),
            );
        }
        footer = footer.child(
            row()
                .gap(px(10.))
                .child(
                    label(
                        if c.editing.is_some() {
                            "配置仅影响后续任务。"
                        } else {
                            "创建助手不会自动分配任务或启用自动化。"
                        },
                        SUB,
                        Role::Hint,
                    )
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal(),
                )
                .child(
                    layout::Sidebar::interactive(
                        self.plain_button("bot-create-cancel", Act::Dismiss, cx),
                        false,
                    )
                    .debug_selector(|| "bot-create-cancel".into())
                    .child(label("取消", SUB, Role::Body)),
                )
                .child(
                    self.page_primary("bot-create-submit", Act::Submit, cx)
                        .debug_selector(|| "bot-create-submit".into())
                        .when(c.saving || c.avatar.loading(), |d| d.opacity(0.65))
                        .child(label(
                            if c.editing.is_some() {
                                "保存"
                            } else if c.saving {
                                "创建中…"
                            } else {
                                "创建助手"
                            },
                            CANVAS,
                            Role::Emphasis,
                        )),
                ),
        );
        let panel = col()
            .debug_selector(|| "bot-editor".into())
            .w(w)
            .h(h)
            .rounded(px(15.))
            .shadow_lg()
            .overflow_hidden()
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(SURFACE))
            .child(heading)
            .child(
                row()
                    .min_h_0()
                    .flex_1()
                    .when(c.editing.is_none(), |d| d.child(self.bot_template_list(cx)))
                    .child(
                        scrollbars::tracked_page_viewport(fields, &self.dialog.form_scroll, cx)
                            .h_full(),
                    ),
            )
            .child(footer);
        // The modal occludes the workspace mouse handlers. Continue a
        // scrollbar drag even if the pointer leaves the thumb or form.
        deck_overlay("bot-create-modal")
            .on_mouse_move(cx.listener(|w, event: &MouseMoveEvent, _, cx| {
                if w.move_scrollbar(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, _, _, cx| {
                    if w.finish_scrollbar(cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .bg(if themes::is_light() {
                tint(MAIN, 0.26)
            } else {
                tint(CANVAS, 0.77)
            })
            .child(panel)
            .into_any_element()
    }
}
