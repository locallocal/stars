use super::*;

impl Workspace {
    pub(in crate::ui) fn runs_event(&mut self, e: Event, cx: &mut Cx) {
        match e {
            Event::Snapshot(mut list) => {
                let current = self.project_root();
                list.retain(|r| current.as_deref() == Some(self.workspace.project_root(&r.root)));
                self.runs.replace_runs(list);
                if self
                    .run_preview
                    .as_ref()
                    .is_some_and(|(id, _)| !self.runs.belongs(*id))
                {
                    self.close_run_preview();
                }
            }
            Event::Created(id) => {
                if self.run_preview.is_some() {
                    self.close_run_preview();
                }
                self.runs.goal.clear();
                self.runs.plan.clear();
                self.runs.select(id);
            }
            Event::Review(r) => {
                if self.runs.current().is_some_and(|s| s.id == r.run)
                    && self.runs.focus.as_deref() == Some(&r.task)
                {
                    self.runs.review = Some(r);
                }
            }
            Event::Error(msg) => self.error = Some(crate::extensions::locale::diagnostic(&msg)),
        }
        cx.notify();
    }

    pub(in crate::ui) fn runs_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        let text = value.trim().to_string();
        match a {
            Action::SurfaceAddress(id) => self.submit_run_address(id, text),
            Action::EditGoal => self.runs.goal = text,
            Action::EditPlan => self.runs.plan = text,
            Action::Annotate(mark) => self.send(Cmd::Runs(Request::Annotate(mark, text))),
            Action::Field(id, mut control) => {
                if text.is_empty() {
                    self.error = Some("请输入内容后再提交".ui_text().to_string());
                    return;
                }
                match &mut control {
                    Control::Decision(_, _, v) | Control::Complete(_, v) | Control::Plan(v) => {
                        *v = text
                    }
                    _ => return,
                }
                self.send(Cmd::Runs(Request::Control(id, control)));
            }
            _ => {}
        }
        cx.notify();
    }

    fn prompt_run_control(&mut self, id: i64, control: Control) {
        let (name, prefill) = match &control {
            Control::Decision(k, decision, _) => {
                let prev = self
                    .runs
                    .current()
                    .and_then(|r| r.task(k))
                    .map_or(String::new(), |t| t.instructions.clone());
                (
                    if *decision == Decision::Approve {
                        "答复并批准继续"
                    } else {
                        "补充指示 · 保存后仍需批准"
                    },
                    prev,
                )
            }
            Control::Complete(..) => ("人工验收 · 填写已核对的结果以推进依赖", String::new()),
            Control::Plan(_) => ("代规划 Agent 提交任务计划 · JSON 数组", String::new()),
            _ => return,
        };
        self.field(
            &name.ui_text(),
            &prefill,
            Field::Runs(Action::Field(id, control)),
        );
    }

    fn open_run_session(&mut self, id: i64, view: &str) {
        if !self.library.items.iter().any(|s| s.id == id) {
            self.error = Some("关联会话已被移除".ui_text().to_string());
            return;
        }
        self.deck = None;
        self.history(id);
        if view == "terminal" {
            self.change_view(false, false);
        }
        match view {
            "diff" => self.open_tab(InspectorTab::Diff),
            "browser" => self.open_tab(InspectorTab::Browser),
            _ => {}
        }
    }

    pub(in crate::ui) fn runs_action(&mut self, a: Action, cx: &mut Cx) {
        use self::Action::*;
        if !matches!(a, CancelConfirm) {
            self.runs.cancel = false;
        }
        if self.run_preview.is_some() && matches!(a, Select(_) | New | Enlarge(_) | Open(..)) {
            self.close_run_preview();
        }
        match a {
            SurfaceTarget(id) => self.select_run_preview(id, false),
            SurfaceAddress(id) => self.select_run_preview(id, true),
            SurfaceClose => self.close_run_preview(),
            Annotate(mark) => {
                let title = tr!(
                    "发送批注给 {0} · {1} 行 {2}",
                    mark.task,
                    cut(&mark.path, 32),
                    mark.anchor.line
                );
                self.field(&title, "", super::Field::Runs(Annotate(mark)));
            }
            Select(id) => self.runs.select(id),
            New => {
                self.runs.editing = true;
                self.runs.full = None;
            }
            Browse => self.runs.editing = false,
            EditGoal => self.edit_run_goal(),
            EditPlan => self.field(
                &"任务依赖图 · JSON 数组".ui_text(),
                &self.runs.plan.clone(),
                super::Field::Runs(EditPlan),
            ),
            Template => self.runs.plan = editor::EXAMPLE.to_string(),
            Clear => {
                self.runs.plan.clear();
                self.runs.assistant = None;
            }
            Agent(i) => {
                self.runs.agent = Some(i);
                self.runs.assistant = None;
            }
            Assistant(i) => {
                if self.target_available(&format!("bot-{i}")) {
                    self.runs.assistant = Some(i);
                } else {
                    self.dialog.active = Some(Dialog::Programs);
                }
            }
            Slots(n) => self.runs.slots = Some(n),
            Start => self.start_run(),
            Signal(id, control) => self.send(Cmd::Runs(Request::Control(id, control))),
            Field(id, control) => self.prompt_run_control(id, control),
            CancelConfirm => self.runs.cancel = !self.runs.cancel,
            Refresh => self.send(Cmd::Runs(Request::Refresh)),
            Focus(key) => self.runs.focus_task(key),
            Enlarge(id) => self.runs.full = (self.runs.full != Some(id)).then_some(id),
            Inspect(id, key) => {
                self.runs.focus_task(key.clone());
                self.send(Cmd::Runs(Request::Review(id, key)));
            }
            Back => self.runs.review = None,
            Open(id, view) => self.open_run_session(id, view),
        }
        cx.notify();
    }
}
