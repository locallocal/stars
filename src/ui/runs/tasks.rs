use super::*;

fn metric(t: &Task) -> (&'static str, u32) {
    match t.stage {
        Stage::Queued => ("待调度", MUTED),
        Stage::Starting => ("准备中", BLUE),
        Stage::Running => ("执行中", BLUE),
        Stage::Gate => ("待审批", GOLD),
        Stage::Question => ("待答复", GOLD),
        Stage::Rejected => ("已驳回", RED),
        Stage::Done => ("完成", GREEN),
        Stage::Interrupted => ("已中断", MUTED),
        Stage::Failed => ("失败", RED),
    }
}

impl Workspace {
    fn run_gate_controls(&self, r: &Run, t: &Task, i: usize, cx: &Cx) -> Div {
        let key = &t.spec.id;
        let action = |d| Control::Decision(key.clone(), d, String::new());
        let answer = t.stage == Stage::Question && t.instructions.is_empty();
        let approve = if answer {
            Action::Field(r.id, action(Decision::Approve))
        } else {
            Action::Signal(r.id, action(Decision::Approve))
        };
        let mut actions = row().flex_wrap().gap(px(6.)).child(
            self.button(("gate-approve", i), Act::Runs(approve), cx)
                .bg(rgb(0x493722))
                .child(icon("check", GOLD, 13.))
                .child(label(
                    if answer {
                        "答复并继续"
                    } else {
                        "批准继续"
                    },
                    GOLD,
                    Role::Emphasis,
                )),
        );
        if t.stage != Stage::Rejected {
            actions = actions.child(
                self.button(
                    ("gate-reject", i),
                    Act::Runs(Action::Signal(r.id, action(Decision::Reject))),
                    cx,
                )
                .border_1()
                .border_color(rgb(0x684537))
                .child(label("驳回并挂起", RED, Role::Body)),
            );
        }
        actions.child(
            self.button(
                ("gate-refine", i),
                Act::Runs(Action::Field(r.id, action(Decision::Revise))),
                cx,
            )
            .child(label("补充指示", GOLD, Role::Body)),
        )
    }

    fn run_gate(&self, r: &Run, t: &Task, i: usize, cx: &Cx) -> Div {
        let key = &t.spec.id;
        let mut gate = col()
            .gap(px(7.))
            .p(px(11.))
            .flex_shrink_0()
            .bg(rgb(0x251f19))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(0xa36d1b))
            .child(
                row()
                    .gap(px(7.))
                    .child(icon("shield", GOLD, 16.))
                    .child(label("人工审批", GOLD, Role::Heading))
                    .child(label(key.clone(), MAIN, Role::Code).truncate())
                    .child(grow())
                    .child(label(metric(t).0, GOLD, Role::Badge)),
            )
            .child(
                div()
                    .text_color(rgb(MAIN))
                    .typography(Role::Body)
                    .child(t.note.clone()),
            )
            .child(
                div()
                    .text_color(rgb(SUB))
                    .typography(Role::Hint)
                    .child(t.spec.prompt.clone()),
            );
        for k in &t.spec.after {
            if let Some(d) = r.task(k) {
                gate = gate.child(
                    div()
                        .text_color(rgb(GREEN))
                        .typography(Role::Caption)
                        .child(tr!(
                            "前置任务 {0} · {1}",
                            k,
                            if d.note.is_empty() {
                                "已完成".ui_text()
                            } else {
                                d.note.clone().into()
                            }
                        )),
                );
            }
        }
        if !t.instructions.is_empty() {
            gate = gate.child(
                div()
                    .text_color(rgb(GOLD))
                    .typography(Role::Hint)
                    .child(tr!("补充指示 · {0}", t.instructions)),
            );
        }
        gate.child(self.run_gate_controls(r, t, i, cx))
    }

    fn run_task_button(&self, id: (&'static str, usize), action: Action, cx: &Cx) -> Stateful<Div> {
        self.button(id, Act::Runs(action), cx)
            .h((Role::Body.line_height() + px(4.)).max(px(23.)))
            .px(px(5.))
    }

    fn run_task_header(&self, r: &Run, t: &Task, i: usize, cx: &Cx) -> Div {
        let key = &t.spec.id;
        let agent = preset(&t.spec.agent);
        let (name, color) = metric(t);
        let mut top = row()
            .flex_wrap()
            .gap(px(6.))
            .child(agent.icon(15.))
            .child(
                label(key.clone(), MAIN, Role::Code)
                    .max_w(relative(0.28))
                    .truncate(),
            )
            .child(small(agent.name))
            .child(grow())
            .child(dot(color))
            .child(label(name, color, Role::Badge))
            .child(label(format!("{}%", t.percent), color, Role::Number));
        if t.tree.is_some() {
            top = top.child(
                self.run_task_button(("review-task", i), Action::Inspect(r.id, key.clone()), cx)
                    .child(icon("diff", BLUE, 13.))
                    .child(label("变更", BLUE, Role::Body)),
            );
        }
        if !r.terminal() {
            if t.coordinator()
                && matches!(t.stage, Stage::Running | Stage::Failed | Stage::Interrupted)
            {
                top = top.child(
                    self.run_task_button(
                        ("run-submit-plan", i),
                        Action::Field(r.id, Control::Plan(String::new())),
                        cx,
                    )
                    .child(label("提交任务计划", GOLD, Role::Emphasis)),
                );
            } else if t.stage == Stage::Running {
                top = top.child(
                    self.run_task_button(
                        ("run-report", i),
                        Action::Field(r.id, Control::Complete(key.clone(), String::new())),
                        cx,
                    )
                    .child(label("人工验收", GOLD, Role::Emphasis)),
                );
            }
            if matches!(t.stage, Stage::Failed | Stage::Interrupted) && t.session.is_none() {
                top = top.child(
                    self.run_task_button(
                        ("run-retry", i),
                        Action::Signal(r.id, Control::Retry(key.clone())),
                        cx,
                    )
                    .child(label("重试", GOLD, Role::Body)),
                );
            }
        }
        top
    }

    fn run_task_tile(&self, r: &Run, t: &Task, i: usize, cx: &Cx) -> Stateful<Div> {
        let key = &t.spec.id;
        let on = self.runs.focus.as_ref() == Some(key);
        let (_, color) = metric(t);
        let deps = if t.spec.after.is_empty() {
            String::new()
        } else {
            format!("{} → ", t.spec.after.join(" + "))
        };
        let mut tile = col()
            .id(("run-focus", i))
            .cursor_pointer()
            .gap(px(5.))
            .rounded(px(7.))
            .border_1()
            .p(px(8.))
            .flex_shrink_0()
            .border_color(rgb(if on { BLUE } else { BORDER }))
            .bg(rgb(CODE))
            .hover(|s| s.border_color(rgb(0x376887)))
            .child(self.run_task_header(r, t, i, cx))
            .child(small(format!("{deps}{}", t.spec.prompt)).w_full());
        let focus = key.clone();
        tile = tile.on_click(
            cx.listener(move |w, _, _, cx| w.runs_action(Action::Focus(focus.clone()), cx)),
        );
        if !t.note.is_empty() && !t.pending() {
            tile = tile.child(
                div()
                    .typography(Role::Hint)
                    .text_color(rgb(if t.stage == Stage::Failed { RED } else { SUB }))
                    .child(if on || t.stage == Stage::Failed {
                        t.note.clone()
                    } else {
                        cut(&t.note, 75)
                    }),
            );
        }
        tile.child(
            div().w_full().h(px(3.)).bg(rgb(LINE)).rounded_full().child(
                div()
                    .rounded_full()
                    .bg(rgb(color))
                    .w(relative(t.percent as f32 / 100.))
                    .h_full(),
            ),
        )
    }

    pub(super) fn run_tasks(&self, r: &Run, cx: &Cx) -> Div {
        let count = r.tasks.iter().filter(|t| t.stage == Stage::Done).count();
        let mut list = col()
            .id(("run-tasks", r.id as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(8.));
        if r.mode == Mode::Recovery {
            let warning = "上次退出时仍有未完成任务。恢复任务调度会在原工作树重新启动中断的任务，请先核对已有改动。";
            list = list.child(
                div()
                    .typography(Role::Hint)
                    .text_color(rgb(GOLD))
                    .child(warning.ui_text()),
            );
        }
        if !r.terminal() {
            for (i, t) in r.tasks.iter().enumerate().filter(|(_, t)| t.pending()) {
                list = list.child(self.run_gate(r, t, i, cx));
            }
        }
        for (i, t) in r.tasks.iter().enumerate() {
            list = list.child(self.run_task_tile(r, t, i, cx));
        }
        card()
            .flex_1()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("runs", BLUE, 16.))
                    .child(deck_title("规划 Agent").truncate())
                    .child(grow())
                    .child(tag(tr!("{0}/{1} 已完成", count, r.tasks.len()))),
            )
            .child(list)
    }
}
