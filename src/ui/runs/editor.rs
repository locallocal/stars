use super::*;

pub(super) const EXAMPLE: &str = r#"[{"id":"code","prompt":"只读检查代码边界和风险"},{"id":"tests","prompt":"只读检查测试覆盖"},{"id":"review","prompt":"汇总两份报告，按风险排序","after":["code","tests"]}]"#;
impl Workspace {
    pub(super) fn edit_run_goal(&mut self) {
        self.field(
            &"编排目标".ui_text(),
            &self.runs.goal.clone(),
            Field::Runs(Action::EditGoal),
        )
    }

    pub(super) fn start_run(&mut self) {
        let Some(project) = self.project.as_ref().filter(|p| p.is_git) else {
            self.error = Some("请先打开有初始提交的 Git 项目".ui_text().to_string());
            return;
        };
        if self.runs.goal.is_empty() {
            self.edit_run_goal();
            return;
        }
        let agent = self.run_agent();
        let d = Dispatch {
            root: project.root.clone(),
            goal: self.runs.goal.clone(),
            agent: agent.id.into(),
            profile: self.profile,
            parallel: self.runs.slots.unwrap_or(3),
            plan: (!self.runs.plan.is_empty()).then(|| self.runs.plan.clone()),
        };
        self.send(Cmd::Runs(Request::Dispatch(d)));
    }

    fn run_agent(&self) -> Preset {
        let idx = self
            .runs
            .agent
            .or_else(|| {
                AGENTS
                    .iter()
                    .position(|p| self.launcher.available.contains(&p.id))
            })
            .unwrap_or(1);
        AGENTS[idx]
    }

    fn run_agent_grid(&self, cx: &Cx) -> Div {
        let agent = self.run_agent();
        let mut grid = row().gap(px(5.)).flex_wrap();
        for (i, a) in AGENTS.iter().enumerate() {
            let on = a.id == agent.id;
            grid = grid.child(
                self.button(("run-agent", i), Act::Runs(Action::Agent(i)), cx)
                    .border_1()
                    .border_color(rgb(if on { a.color } else { LINE }))
                    .child(a.icon(14.))
                    .child(label(a.name, if on { MAIN } else { SUB }, Role::Body))
                    .when(!self.launcher.available.contains(&a.id), |d| {
                        d.child(dot(MUTED))
                    }),
            );
        }
        grid
    }

    fn run_parallel_controls(&self, cx: &Cx) -> Div {
        let mut controls = row().flex_wrap().gap(px(5.)).child(small("并发上限"));
        for n in 1usize..=5 {
            let on = n == self.runs.slots.unwrap_or(3);
            controls = controls.child(
                self.button(("run-cap", n), Act::Runs(Action::Slots(n)), cx)
                    .h((Role::Number.line_height() + px(4.)).max(px(25.)))
                    .when(on, |b| b.bg(rgb(LINE)))
                    .child(label(
                        n.to_string(),
                        if on { GOLD } else { SUB },
                        Role::Number,
                    )),
            );
        }
        controls.child(grow()).child(
            self.button("run-create", Act::Runs(Action::Start), cx)
                .h(px(33.))
                .bg(rgb(0x493722))
                .child(icon("logo", GOLD, 14.))
                .child(label(
                    if self.runs.plan.is_empty() {
                        "启动协调器"
                    } else {
                        "按任务图执行"
                    },
                    GOLD,
                    Role::Emphasis,
                )),
        )
    }

    fn run_plan_controls(&self, cx: &Cx) -> Div {
        let mut plan = row()
            .gap(px(9.))
            .child(deck_title("任务依赖"))
            .child(grow());
        if self.runs.plan.is_empty() {
            plan = plan.child(
                self.button("run-template", Act::Runs(Action::Template), cx)
                    .child(label("填入只读示例", BLUE, Role::Body)),
            );
        } else {
            plan = plan.child(
                self.button("run-clear", Act::Runs(Action::Clear), cx)
                    .child(label("改为自动拆解", BLUE, Role::Body)),
            );
        }
        plan.child(
            self.button("run-plan", Act::Runs(Action::EditPlan), cx)
                .bg(rgb(RAISED))
                .child(label("编辑 JSON", MAIN, Role::Body)),
        )
    }

    pub(super) fn run_editor(&self, cx: &Cx) -> Div {
        let mut content = card()
            .flex_shrink_0()
            .w_full()
            .max_w(px(860.))
            .p(px(22.))
            .gap(px(16.))
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("branch", BLUE, 18.))
                    .child(deck_title("新建 Run"))
                    .child(grow())
                    .child(small(
                        self.root()
                            .as_deref()
                            .map_or_else(|| "未选择项目".ui_text().to_string(), name),
                    ))
                    .child(tag(self.profile_label(self.profile))),
            )
            .child(
                self.button("run-goal", Act::Runs(Action::EditGoal), cx)
                    .w_full()
                    .h(px(52.))
                    .bg(rgb(CODE))
                    .border_1()
                    .border_color(rgb(LINE))
                    .child(icon("logo", GOLD, 14.))
                    .child(
                        label(
                            if self.runs.goal.is_empty() {
                                "描述目标，例如检查认证流程并补充回归测试"
                                    .ui_text()
                                    .to_string()
                            } else {
                                self.runs.goal.clone()
                            },
                            if self.runs.goal.is_empty() {
                                MUTED
                            } else {
                                MAIN
                            },
                            Role::Body,
                        )
                        .truncate(),
                    ),
            )
            .child(deck_title(if self.runs.plan.is_empty() {
                "Coordinator · 选择负责拆解的 Agent"
            } else {
                "默认 Worker · 各任务可单独指定 Agent"
            }))
            .child(self.run_agent_grid(cx))
            .child(self.run_plan_controls(cx));
        if self.runs.plan.is_empty() {
            content = content.child(small(
                "协调器会通过 stars run plan 提交任务与依赖。也可以直接提供 JSON 任务图。",
            ));
        } else {
            content = content.child(
                div()
                    .id("run-json")
                    .overflow_y_scroll()
                    .max_h(px(150.))
                    .p(px(10.))
                    .rounded(px(6.))
                    .bg(rgb(CODE))
                    .typography(Role::Code)
                    .text_color(rgb(SUB))
                    .child(self.runs.plan.clone()),
            );
        }
        content
            .child(small(
                "每个任务在独立工作树执行。门禁暂停后续调度，运行中的终端会保留。",
            ))
            .child(self.run_parallel_controls(cx))
    }
}
