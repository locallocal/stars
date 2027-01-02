use super::*;

pub(super) const EXAMPLE: &str = r#"[{"id":"code","prompt":"只读检查代码边界和风险"},{"id":"tests","prompt":"只读检查测试覆盖"},{"id":"review","prompt":"汇总两份报告，按风险排序","after":["code","tests"]}]"#;
impl Workspace {
    pub(super) fn edit_run_goal(&mut self) {
        self.field(
            &"任务目标".ui_text(),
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
        let agent = if let Some(id) = self.runs.assistant
            && !self.runs.plan.is_empty()
        {
            let key = format!("bot-{id}");
            if !self.target_available(&key) {
                self.error = Some("未找到该助手".ui_text().to_string());
                return;
            }
            key
        } else {
            self.run_agent().id.into()
        };
        let d = Dispatch {
            root: project.root.clone(),
            goal: self.runs.goal.clone(),
            agent,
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

    fn run_agent_grid(&self, width: f32, cx: &Cx) -> Div {
        let agent = self.run_agent();
        let mut grid = deck::agent_grid(width);
        for (i, a) in AGENTS.iter().enumerate() {
            grid = grid.child(
                self.page_agent(
                    ("run-agent", i),
                    Act::Runs(Action::Agent(i)),
                    *a,
                    a.id == agent.id
                        && (self.runs.plan.is_empty() || self.runs.assistant.is_none()),
                    cx,
                )
                .when(!self.launcher.available.contains(&a.id), |d| {
                    d.child(dot(MUTED))
                }),
            );
        }
        if self.runs.plan.is_empty() {
            return grid;
        }
        self.assistant_tiles(
            grid,
            |id| {
                (
                    Act::Runs(Action::Assistant(id)),
                    self.runs.assistant == Some(id),
                )
            },
            cx,
        )
    }

    fn run_parallel_controls(&self, cx: &Cx) -> Div {
        let mut controls = row().gap(px(5.)).child(label("并发上限", SUB, Role::Body));
        for n in 1usize..=5 {
            let on = n == self.runs.slots.unwrap_or(3);
            controls = controls.child(
                layout::Sidebar::interactive(
                    self.plain_button(("run-cap", n), Act::Runs(Action::Slots(n)), cx),
                    on,
                )
                .size(deck::button_height())
                .px_0()
                .justify_center()
                .child(label(
                    n.to_string(),
                    if on { NAV_ACCENT } else { SUB },
                    Role::Number,
                )),
            );
        }
        row()
            .flex_wrap()
            .justify_between()
            .gap(px(10.))
            .child(controls)
            .child(
                self.page_primary("run-create", Act::Runs(Action::Start), cx)
                    .debug_selector(|| "run-create".into())
                    .h(deck::button_height() + px(4.))
                    .child(label(
                        if self.runs.plan.is_empty() {
                            "自动拆解任务"
                        } else {
                            "按依赖关系执行"
                        },
                        CANVAS,
                        Role::Emphasis,
                    ))
                    .child(icon("right", CANVAS, 14.)),
            )
    }

    fn run_plan_controls(&self, cx: &Cx) -> Div {
        let mut plan = row()
            .flex_wrap()
            .gap(px(9.))
            .child(deck_title("任务依赖"))
            .child(grow());
        if self.runs.plan.is_empty() {
            plan = plan.child(
                self.page_secondary("run-template", Act::Runs(Action::Template), cx)
                    .child(label("填入只读示例", BLUE, Role::Body)),
            );
        } else {
            plan = plan.child(
                self.page_secondary("run-clear", Act::Runs(Action::Clear), cx)
                    .child(label("改为自动拆解", BLUE, Role::Body)),
            );
        }
        plan.child(
            self.page_secondary("run-plan", Act::Runs(Action::EditPlan), cx)
                .child(label("编辑 JSON", MAIN, Role::Body)),
        )
    }

    pub(super) fn run_editor(&self, page: Stateful<Div>, width: f32, cx: &Cx) -> Stateful<Div> {
        let goal = card()
            .flex_shrink_0()
            .debug_selector(|| "run-goal-card".into())
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("branch", NAV_ACCENT, 18.))
                    .child(deck_title("新建编排"))
                    .child(grow())
                    .child(small(
                        self.root()
                            .as_deref()
                            .map_or_else(|| "未选择项目".ui_text().to_string(), name),
                    ))
                    .child(
                        tag(self.profile_label(self.profile))
                            .max_w(relative(0.32))
                            .truncate(),
                    ),
            )
            .child(
                layout::Sidebar::interactive(
                    self.plain_button("run-goal", Act::Runs(Action::EditGoal), cx),
                    false,
                )
                .w_full()
                .h(px(52.))
                .bg(rgb(CODE))
                .border_1()
                .border_color(rgb(LINE))
                .child(icon("logo", NAV_ACCENT, 16.))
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
            .child(
                deck_title(if self.runs.plan.is_empty() {
                    "规划 Agent · 负责拆解任务"
                } else {
                    "默认执行 Agent · 可按任务单独指定"
                })
                .whitespace_normal(),
            )
            .child(self.run_agent_grid(width, cx));
        let mut content = card()
            .flex_shrink_0()
            .debug_selector(|| "run-plan-card".into())
            .child(self.run_plan_controls(cx));
        if self.runs.plan.is_empty() {
            content = content.child(label(
                "规划 Agent 会通过 stars run plan 提交任务与依赖。也可以直接提供 JSON 任务依赖图。",
                SUB, Role::Hint,
            ).whitespace_normal());
        } else {
            let json = div()
                .id("run-json")
                .p(px(10.))
                .rounded(px(6.))
                .bg(rgb(CODE))
                .typography(Role::Code)
                .text_color(rgb(SUB))
                .child(self.runs.plan.clone());
            content = content.child(
                scrollbars::page_viewport(json, cx)
                    .flex_auto()
                    .max_h(px(150.)),
            );
        }
        let plan = content
            .child(
                label(
                    "每个任务在独立工作树执行。等待人工审批时暂停后续调度，运行中的终端会保留。",
                    SUB,
                    Role::Hint,
                )
                .whitespace_normal(),
            )
            .child(self.run_parallel_controls(cx));
        page.child(goal).child(plan)
    }
}
