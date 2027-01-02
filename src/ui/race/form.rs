use super::*;

impl Workspace {
    pub(in crate::ui) fn race_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        self.dialog.active = None;
        match a {
            Action::Prompt => self.race.prompt = value,
            Action::Command => self.race.check = value,
            _ => (),
        }
        cx.notify();
    }

    pub(super) fn race_edit_prompt(&mut self) {
        self.field(
            &"对比任务 · 将原文发送给所有参与的 Agent".ui_text(),
            &self.race.prompt.clone(),
            Field::Race(Action::Prompt),
        )
    }

    pub(super) fn race_edit_command(&mut self) {
        self.field(
            &"测试命令 · 用空格分隔，或填写 JSON 参数数组".ui_text(),
            &self.race.check.clone(),
            Field::Race(Action::Command),
        )
    }

    pub(super) fn race_toggle(&mut self, agent: String) {
        if self.race.selected.contains(&agent) {
            self.race.selected.retain(|v| v != &agent);
        } else if !self.target_available(&agent) {
            self.dialog.active = Some(Dialog::Programs);
        } else if self.race.selected.len() == 5 {
            self.error = Some("一次最多选择 5 个 Agent".ui_text().to_string());
        } else {
            self.race.selected.push(agent);
        }
    }

    fn race_agents(&self, width: f32, cx: &Cx) -> Div {
        let r = &self.race;
        let mut choices = deck::agent_grid(width);
        for p in AGENTS {
            let ready = self.launcher.available.contains(&p.id);
            let selected = r.selected.iter().any(|s| s == p.id);
            choices = choices.child(
                self.page_agent(
                    SharedString::from(format!("race-{}", p.id)),
                    Act::Race(Action::Toggle(p.id.into())),
                    *p,
                    selected,
                    cx,
                )
                .when(!ready, |d| d.child(icon("open", MUTED, 12.))),
            );
        }
        self.assistant_tiles(
            choices,
            |id| {
                let target = format!("bot-{id}");
                let selected = r.selected.contains(&target);
                (Act::Race(Action::Toggle(target)), selected)
            },
            cx,
        )
    }

    fn race_prompt_button(&self, cx: &Cx) -> Stateful<Div> {
        let r = &self.race;
        layout::Sidebar::interactive(
            self.plain_button("race-prompt", Act::Race(Action::Prompt), cx),
            false,
        )
        .h(Role::Body.line_height() * 4. + px(28.))
        .w_full()
        .items_start()
        .bg(rgb(CODE))
        .border_1()
        .border_color(rgb(LINE))
        .p(px(14.))
        .rounded(px(8.))
        .overflow_hidden()
        .child(icon("logo", NAV_ACCENT, 16.))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_color(rgb(if r.prompt.is_empty() { MUTED } else { MAIN }))
                .typography(Role::Body)
                .child(if r.prompt.is_empty() {
                    "输入对比任务与验收标准…".ui_text().to_string()
                } else {
                    cut(&r.prompt, 240)
                }),
        )
    }

    pub(super) fn race_form(&self, width: f32, cx: &Cx) -> Stateful<Div> {
        let r = &self.race;
        let target = self
            .project
            .as_ref()
            .filter(|p| p.is_git)
            .map(|p| format!("{}   ·   {}", name(&p.root), p.branch))
            .unwrap_or_else(|| "打开 Git 仓库".ui_text().to_string());
        let task = deck::card()
            .flex_shrink_0()
            .debug_selector(|| "race-task-card".into())
            .child(
                row()
                    .gap(px(10.))
                    .child(icon("branch", NAV_ACCENT, 18.))
                    .child(fitted_label(target, MAIN, Role::Heading))
                    .child(self.page_secondary("race-root", Act::Open, cx).child(label(
                        "选择项目",
                        MAIN,
                        Role::Body,
                    ))),
            )
            .child(
                label(
                    "同一任务从相同提交出发，每个 Agent 使用独立分支和工作目录。",
                    SUB,
                    Role::Hint,
                )
                .whitespace_normal(),
            )
            .child(self.race_prompt_button(cx));
        let agents = deck::card()
            .flex_shrink_0()
            .debug_selector(|| "race-agents-card".into())
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        label(
                            tr!("选择 2–5 个 Agent   ·   已选 {0}", r.selected.len()),
                            MAIN,
                            Role::Heading,
                        )
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal(),
                    )
                    .child(
                        self.page_secondary("race-programs", Act::Modal(Dialog::Programs), cx)
                            .child(label("配置 CLI", SUB, Role::Body)),
                    ),
            )
            .child(self.race_agents(width, cx))
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(8.))
                    .child(label("灰色选项尚未检测到 CLI", MUTED, Role::Hint))
                    .child(
                        self.page_primary("race-submit", Act::Race(Action::Create), cx)
                            .debug_selector(|| "race-submit".into())
                            .h(deck::button_height() + px(4.))
                            .child(label("开始并行执行", CANVAS, Role::Emphasis))
                            .child(icon("right", CANVAS, 14.)),
                    ),
            );
        deck::body("race-form").child(task).child(agents)
    }
}
