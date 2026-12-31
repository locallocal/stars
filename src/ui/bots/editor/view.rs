use super::*;

fn field_label(key: &'static str) -> Div {
    label(key, SUB, Role::Emphasis).flex_none()
}

impl Workspace {
    fn bot_template_list(&self, cx: &Cx) -> Stateful<Div> {
        let mut list = col()
            .id("bot-editor-templates")
            .w((Role::Body.width_for(15) + px(60.)).clamp(px(184.), px(235.)))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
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
            let (symbol, text) = index.map_or(("plus", "从空白开始"), |i| {
                (TEMPLATES[i].icon, TEMPLATES[i].name)
            });
            let button = self
                .plain_button(("bot-preset", key), edit(Edit::Template(index)), cx)
                .debug_selector(move || format!("bot-preset-{key}"))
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
        list
    }

    fn bot_name_field(&self, cx: &Cx) -> Div {
        let form = &self.dialog.form;
        let chars = form.text.chars().count();
        let invalid = !form.text.is_empty() && crate::bots::validate_name(&form.text).is_err();
        let mut value = form.text.clone();
        let mut range = if form.all {
            0..value.len()
        } else {
            form.at..form.at
        };
        let mut head = form.at;
        if !self.marked.is_empty() {
            value.replace_range(range.clone(), &self.marked);
            head = range.start + self.marked.len();
            range.end = head;
        }
        let (text, ink) = if value.is_empty() {
            ("例如 Reviewer".ui_text(), MUTED)
        } else {
            (value.into(), MAIN)
        };
        let selection = single_line::Selection {
            viewport: self.bots.creator.viewport.clone(),
            scroll: self.dialog.form_scroll.clone(),
            head,
            range,
        };
        let (line, index) = single_line::render(text, ink, Role::Body, Some(selection));
        col()
            .flex_none()
            .gap(px(7.))
            .child(
                row()
                    .child(field_label("星使名称"))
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
                            w.close_bot_picker();
                            w.marked.clear();
                            let form = &mut w.dialog.form;
                            form.all = e.click_count > 1;
                            form.at = if form.all {
                                form.text.len()
                            } else {
                                form.text.floor_char_boundary(index(e.position.x))
                            };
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .typography(Role::Body)
                            .child(line),
                    ),
            )
    }

    fn bot_agent_picker(&self, cx: &Cx) -> Div {
        let selected = self.bot_agent();
        let mut list = row().flex_wrap().gap(px(7.));
        let mut any = false;
        for agent in AGENTS
            .iter()
            .filter(|p| self.launcher.available.contains(&p.id))
        {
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
                    .child(field_label("Agent"))
                    .child(grow())
                    .child(configure),
            )
            .when(any, |d| d.child(list))
            .when(!any, |d| d.child(deck_text("请先配置可用的 Agent", GOLD)))
    }

    fn bot_picker(&self, kind: Picker, cx: &Cx) -> Div {
        let form = &self.bots.creator;
        let active = form.picker == Some(kind);
        let (id, title, symbol, value) = match kind {
            Picker::Project => (
                "bot-project",
                "项目或工作树",
                "folder",
                form.root
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "选择项目".ui_text().to_string()),
            ),
            Picker::Account => (
                "bot-account",
                "账号",
                "profile",
                self.profile_label(form.profile),
            ),
        };
        let control = self
            .plain_button(id, edit(Edit::Pick(kind)), cx)
            .debug_selector(move || id.into())
            .gap(px(8.))
            .w_full()
            .tooltip(layout::hint(value.clone().into(), None))
            .h(button_height() + px(7.))
            .border_1()
            .border_color(rgb(if active { NAV_ACCENT } else { LINE }))
            .bg(rgb(CODE))
            .hover(|d| d.border_color(rgb(NAV_ACCENT)))
            .child(icon(symbol, SUB, 15.))
            .child(fitted_label(value, MAIN, Role::Body))
            .child(icon("down", SUB, 15.));
        col()
            .min_w_0()
            .gap(px(7.))
            .child(field_label(title))
            .child(control)
    }

    fn bot_choices(&self, kind: Picker, cx: &Cx) -> Stateful<Div> {
        let c = &self.bots.creator;
        let mut items = col()
            .id("bot-options")
            .flex_none()
            .max_h(px(142.))
            .overflow_y_scroll()
            .p(px(4.))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(8.))
            .bg(rgb(SURFACE))
            .gap(px(3.));
        let item = |i: usize, selected: bool, symbol: &'static str, value: String, choice: Edit| {
            let button = self
                .plain_button(("bot-option", i), edit(choice), cx)
                .debug_selector(move || format!("bot-option-{i}"))
                .h(button_height())
                .child(icon(symbol, SUB, 14.))
                .child(fitted_label(value, MAIN, Role::Body))
                .when(selected, |d| d.child(icon("check", NAV_ACCENT, 14.)));
            layout::Sidebar::interactive(button, selected)
        };
        match kind {
            Picker::Project => {
                items = items.child(item(
                    0,
                    false,
                    "plus",
                    "打开本地项目".ui_text().to_string(),
                    Edit::Browse,
                ));
                for (i, root) in self.roots.iter().enumerate() {
                    items = items.child(item(
                        i + 1,
                        c.root.as_ref() == Some(root),
                        "folder",
                        root.display().to_string(),
                        Edit::Root(root.clone()),
                    ));
                }
            }
            Picker::Account => {
                for (i, id) in std::iter::once(0)
                    .chain(self.profiles.iter().map(|p| p.id).filter(|&id| id != 0))
                    .enumerate()
                {
                    items = items.child(item(
                        i,
                        c.profile == id,
                        "profile",
                        self.profile_label(id),
                        Edit::Profile(id),
                    ));
                }
            }
        }
        items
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
        let h = (viewport.height - px(42.)).min(Role::Body.line_height() * 12. + px(398.));
        let heading = row()
            .flex_none()
            .px(px(20.))
            .py(px(15.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(icon("bots", NAV_ACCENT, 21.))
            .child(label("新建星使", MAIN, Role::Page))
            .child(grow())
            .child(self.nav_glyph("bot-close", "x", Act::Dismiss, cx));
        let fields = col()
            .id("bot-editor-form")
            .track_scroll(&self.dialog.form_scroll)
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .p(px(20.))
            .gap(px(15.))
            .child(self.bot_name_field(cx))
            .child(
                row()
                    .flex_none()
                    .gap(px(12.))
                    .child(self.bot_picker(Picker::Project, cx).flex_1())
                    .child(self.bot_picker(Picker::Account, cx).w(relative(0.33))),
            )
            .when_some(c.picker, |d, kind| d.child(self.bot_choices(kind, cx)))
            .child(self.bot_agent_picker(cx))
            .when_some(c.template, |d, i| d.child(self.bot_template_preview(i)))
            .when(c.template.is_none(), |d| {
                d.child(
                    deck_text(
                        "创建后可编辑 SOUL.md 设置角色，在 MEMORY.md 中记录项目经验。",
                        SUB,
                    )
                    .flex_none()
                    .rounded(px(9.))
                    .p(px(14.))
                    .bg(rgb(CODE)),
                )
            });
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
                    label("创建后不会自动派发任务或启用计划。", SUB, Role::Hint)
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
                    self.bot_primary("bot-create-submit", Act::Submit, cx)
                        .debug_selector(|| "bot-create-submit".into())
                        .when(c.saving, |d| d.opacity(0.65))
                        .child(label(
                            if c.saving {
                                "创建中…"
                            } else {
                                "创建星使"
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
                    .child(self.bot_template_list(cx))
                    .child(fields),
            )
            .child(footer);
        deck_overlay("bot-create-modal")
            .bg(if themes::is_light() {
                tint(MAIN, 0.26)
            } else {
                tint(CANVAS, 0.77)
            })
            .child(panel)
            .into_any_element()
    }
}
