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
            "竞速任务 · 原文发送给所有选手",
            &self.race.prompt.clone(),
            Field::Race(Action::Prompt),
        )
    }

    pub(super) fn race_edit_command(&mut self) {
        self.field(
            "测试命令 · 用空格分隔，或填写 JSON 参数数组",
            &self.race.check.clone(),
            Field::Race(Action::Command),
        )
    }

    pub(super) fn race_toggle(&mut self, agent: String) {
        if self.race.selected.contains(&agent) {
            self.race.selected.retain(|v| v != &agent);
        } else if !self.launcher.available.contains(&agent.as_str()) {
            self.dialog.active = Some(Dialog::Programs);
        } else if self.race.selected.len() == 5 {
            self.error = Some("一次最多选择 5 个 Agent".into());
        } else {
            self.race.selected.push(agent);
        }
    }

    fn race_agents(&self, cx: &Cx) -> Div {
        let r = &self.race;
        let mut choices = row().flex_wrap().gap(px(8.)).w_full();
        for p in AGENTS {
            let ready = self.launcher.available.contains(&p.id);
            let selected = r.selected.iter().any(|s| s == p.id);
            let tint = if selected {
                GOLD
            } else if ready {
                MAIN
            } else {
                MUTED
            };
            choices = choices.child(
                self.button(
                    SharedString::from(format!("race-{}", p.id)),
                    Act::Race(Action::Toggle(p.id.into())),
                    cx,
                )
                .w(px(150.))
                .h(px(44.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if selected { 0x866327 } else { LINE }))
                .bg(rgb(if selected { 0x2e241b } else { CODE }))
                .child(icon(p.id, if ready { p.color } else { MUTED }, 15.))
                .child(label(p.name, tint, 12.).flex_1().truncate())
                .when(selected, |d| d.child(icon("check", GOLD, 14.)))
                .when(!ready, |d| d.child(icon("open", MUTED, 12.))),
            );
        }
        choices
    }

    fn race_prompt_button(&self, cx: &Cx) -> Stateful<Div> {
        let r = &self.race;
        self.button("race-prompt", Act::Race(Action::Prompt), cx)
            .h(px(105.))
            .w_full()
            .items_start()
            .bg(rgb(CODE))
            .border_1()
            .border_color(rgb(LINE))
            .p(px(14.))
            .rounded(px(8.))
            .overflow_hidden()
            .child(icon("logo", GOLD, 16.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_color(rgb(if r.prompt.is_empty() { MUTED } else { MAIN }))
                    .line_height(px(21.))
                    .child(if r.prompt.is_empty() {
                        "输入竞速任务与验收标准…".ui_text().to_string()
                    } else {
                        cut(&r.prompt, 240)
                    }),
            )
    }

    pub(super) fn race_form(&self, cx: &Cx) -> AnyElement {
        let r = &self.race;
        let target = self
            .project
            .as_ref()
            .filter(|p| p.is_git)
            .map(|p| format!("{}   ·   {}", name(&p.root), p.branch))
            .unwrap_or_else(|| "打开 Git 仓库".ui_text().to_string());
        let body = deck_card()
            .w_full()
            .max_w(px(850.))
            .flex_shrink_0()
            .p(px(21.))
            .gap(px(15.))
            .child(
                row()
                    .gap(px(10.))
                    .child(icon("branch", BLUE, 16.))
                    .child(
                        label(target, MAIN, 15.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .flex_1(),
                    )
                    .child(self.button("race-root", Act::Open, cx).child(label(
                        "选择项目",
                        BLUE,
                        12.,
                    ))),
            )
            .child(
                label(
                    "同一任务从相同提交出发，每个 Agent 使用独立分支和工作目录。",
                    SUB,
                    12.,
                )
                .truncate(),
            )
            .child(self.race_prompt_button(cx))
            .child(
                row()
                    .child(label(
                        format!("选择 2–5 个 Agent   ·   已选 {}", r.selected.len()),
                        MAIN,
                        13.,
                    ))
                    .child(grow())
                    .child(
                        self.button("race-programs", Act::Modal(Dialog::Programs), cx)
                            .child(label("配置 CLI", SUB, 12.)),
                    ),
            )
            .child(self.race_agents(cx))
            .child(
                row()
                    .gap(px(8.))
                    .child(label("灰色选项尚未检测到 CLI", MUTED, 11.))
                    .child(grow())
                    .child(
                        self.button("race-submit", Act::Race(Action::Create), cx)
                            .h(px(36.))
                            .px(px(16.))
                            .bg(rgb(0x49341c))
                            .child(label("开始竞速", GOLD, 13.).font_weight(FontWeight::SEMIBOLD))
                            .child(icon("right", GOLD, 14.)),
                    ),
            );
        col()
            .id("race-form")
            .size_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .items_center()
            .p(px(18.))
            .child(body)
            .into_any_element()
    }
}
