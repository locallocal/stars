//! Constellation view. Edits use the shared text field, and terminals are
//! projections of the same engine sessions used by the main cockpit.
use super::*;
use crate::runs::{Control, Decision, Dispatch, Event, Mode, Request, Review, Run, Stage, Task};
use chrono::{DateTime, Local};

const EXAMPLE: &str = r#"[{"id":"code","prompt":"只读检查代码边界和风险"},{"id":"tests","prompt":"只读检查测试覆盖"},{"id":"review","prompt":"汇总两份报告，按风险排序","after":["code","tests"]}]"#;

#[derive(Default)]
pub(super) struct State {
    list: Vec<Run>,
    selected: Option<i64>,
    history: bool,
    editing: bool,
    agent: Option<usize>,
    slots: Option<usize>,
    goal: String,
    plan: String,
    focus: Option<String>,
    full: Option<i64>,
    review: Option<Review>,
    target: Option<i64>,
    cancel: bool,
}

impl State {
    fn current(&self) -> Option<&Run> {
        self.list
            .iter()
            .find(|r| Some(r.id) == self.selected)
            .or_else(|| self.list.first())
    }
    pub(super) fn needs(&self) -> usize {
        self.list
            .iter()
            .filter(|r| !r.terminal())
            .map(|r| {
                r.tasks
                    .iter()
                    .filter(|t| t.pending() || t.stage == Stage::Failed)
                    .count()
                    .max(usize::from(r.mode == Mode::Recovery))
            })
            .sum()
    }
    pub(super) fn visible(&self) -> Vec<i64> {
        if self.editing {
            return vec![];
        }
        let Some(r) = self.current() else {
            return vec![];
        };
        let mut tasks = r
            .tasks
            .iter()
            .filter(|t| t.session.is_some())
            .collect::<Vec<_>>();
        tasks.sort_by_key(|t| {
            (
                t.session != self.full,
                Some(&t.spec.id) != self.focus.as_ref(),
                !t.active(),
                t.coordinator(),
            )
        });
        tasks
            .into_iter()
            .filter_map(|t| t.session)
            .take(if self.full.is_some() { 1 } else { 2 })
            .collect()
    }
    pub(super) fn show_surface(&self) -> bool {
        !self.editing
            && self.full.is_none()
            && self
                .current()
                .is_some_and(|r| r.tasks.iter().any(|t| t.session.is_some()))
    }
    fn belongs(&self, session: i64) -> bool {
        self.current()
            .is_some_and(|r| r.tasks.iter().any(|t| t.session == Some(session)))
    }
    fn select(&mut self, id: i64) {
        self.selected = Some(id);
        self.target = None;
        self.history = false;
        self.editing = false;
        self.cancel = false;
        self.focus = None;
        self.full = None;
        self.review = None;
    }
}

#[derive(Clone)]
pub(super) enum Action {
    ToggleList,
    Select(i64),
    New,
    Browse,
    EditGoal,
    EditPlan,
    Template,
    Clear,
    Agent(usize),
    Slots(usize),
    Start,
    Signal(i64, Control),
    Field(i64, Control),
    CancelConfirm,
    Refresh,
    Focus(String),
    Enlarge(i64),
    Inspect(i64, String),
    SurfaceTarget(i64),
    SurfaceAddress(i64),
    SurfaceClose,
    Annotate(crate::runs::Mark),
    Back,
    Open(i64, &'static str),
}

fn card() -> Div {
    col()
        .min_w_0()
        .rounded(px(11.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .p(px(13.))
        .gap(px(9.))
}
fn title(s: impl Into<SharedString>) -> Div {
    label(s, MAIN, 14.).font_weight(FontWeight::SEMIBOLD)
}
fn small(s: impl Into<SharedString>) -> Div {
    label(s, SUB, 11.).truncate()
}
fn clock(ts: i64) -> String {
    DateTime::from_timestamp(ts, 0).map_or_else(String::new, |dt| {
        dt.with_timezone(&Local).format("%H:%M:%S").to_string()
    })
}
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
fn phase(run: &Run) -> (&'static str, u32) {
    match run.mode {
        Mode::Recovery => ("待恢复", GOLD),
        Mode::Cancelled => ("已停止调度", MUTED),
        Mode::Completed => ("已完成", GREEN),
        Mode::Paused => ("已暂停", GOLD),
        Mode::Live if run.blocked() => ("等待处理", GOLD),
        Mode::Live => ("Live", GREEN),
    }
}

impl Workspace {
    pub(super) fn runs_event(&mut self, e: Event, cx: &mut Cx) {
        match e {
            Event::Snapshot(list) => {
                let previous = self.runs.current().map(|r| r.id);
                self.runs.list = list;
                if self
                    .runs
                    .selected
                    .is_some_and(|id| !self.runs.list.iter().any(|r| r.id == id))
                {
                    self.runs.selected = None;
                }
                if previous != self.runs.current().map(|r| r.id) {
                    self.runs.target = None;
                    self.runs.full = None;
                    self.runs.focus = None;
                    self.runs.review = None;
                    self.runs.cancel = false;
                }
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
            Event::Error(msg) => self.error = Some(msg),
        }
        cx.notify();
    }
    pub(super) fn runs_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        let text = value.trim().to_string();
        match a {
            Action::SurfaceAddress(id) => {
                if self.compact
                    || !self.runs.show_surface()
                    || !self.runs.belongs(id)
                    || self.runs.target != Some(id)
                {
                    self.error = Some("预览目标已更改，请重新选择 Worker".into());
                } else if text.is_empty() || text.chars().any(char::is_control) {
                    self.error = Some("请输入单行本机地址或项目内路径".into());
                } else {
                    self.open_run_preview(id, text);
                }
            }
            Action::EditGoal => self.runs.goal = text,
            Action::EditPlan => self.runs.plan = text,
            Action::Annotate(mark) => self.send(Cmd::Runs(Request::Annotate(mark, text))),
            Action::Field(id, mut control) => {
                if text.is_empty() {
                    self.error = Some("请输入内容后再提交".into());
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
    pub(super) fn runs_action(&mut self, a: Action, cx: &mut Cx) {
        use self::Action::*;
        if !matches!(a, CancelConfirm) {
            self.runs.cancel = false;
        }
        if self.run_preview.is_some() && matches!(a, Select(_) | New | Enlarge(_) | Open(..)) {
            self.close_run_preview();
        }
        match a {
            SurfaceTarget(id) | SurfaceAddress(id) => {
                if !self.runs.belongs(id) || self.compact || !self.runs.show_surface() {
                    return;
                }
                if self.run_preview.as_ref().is_some_and(|(sid, _)| *sid != id) {
                    self.close_run_preview();
                }
                self.runs.target = Some(id);
                if matches!(a, SurfaceAddress(_)) {
                    let value = self
                        .run_preview
                        .as_ref()
                        .filter(|(sid, _)| *sid == id)
                        .map(|(_, address)| address.clone())
                        .unwrap_or_default();
                    self.field(
                        "Live Preview · localhost:3000 或项目内路径",
                        &value,
                        super::Field::Runs(SurfaceAddress(id)),
                    );
                }
            }
            SurfaceClose => self.close_run_preview(),
            ToggleList => self.runs.history = !self.runs.history,
            Annotate(mark) => {
                let title = format!(
                    "发送批注给 {} · {} 行 {}",
                    mark.task,
                    cut(&mark.path, 32),
                    mark.anchor.line
                );
                self.field(&title, "", super::Field::Runs(Annotate(mark)));
            }
            Select(id) => self.runs.select(id),
            New => {
                self.runs.editing = true;
                self.runs.history = false;
                self.runs.full = None;
            }
            Browse => self.runs.editing = false,
            EditGoal => self.field(
                "编排目标",
                &self.runs.goal.clone(),
                super::Field::Runs(EditGoal),
            ),
            EditPlan => self.field(
                "任务图 · JSON 数组",
                &self.runs.plan.clone(),
                super::Field::Runs(EditPlan),
            ),
            Template => self.runs.plan = EXAMPLE.to_string(),
            Clear => self.runs.plan.clear(),
            Agent(i) => self.runs.agent = Some(i),
            Slots(n) => self.runs.slots = Some(n),
            Start => {
                let Some(project) = self.project.as_ref().filter(|p| p.is_git) else {
                    self.error = Some("请先打开有初始提交的 Git 项目".into());
                    return;
                };
                if self.runs.goal.is_empty() {
                    self.runs_action(EditGoal, cx);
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
            Signal(id, control) => self.send(Cmd::Runs(Request::Control(id, control))),
            Field(id, control) => {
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
                    Control::Complete(..) => {
                        ("人工验收 · 填写已核对的结果以推进依赖", String::new())
                    }
                    Control::Plan(_) => ("替协调器提交任务图 · JSON 数组", String::new()),
                    _ => return,
                };
                self.field(name, &prefill, super::Field::Runs(Field(id, control)));
            }
            CancelConfirm => self.runs.cancel = !self.runs.cancel,
            Refresh => self.send(Cmd::Runs(Request::Refresh)),
            Focus(key) => {
                self.runs.focus = Some(key);
                self.runs.full = None;
                self.runs.review = None;
            }
            Enlarge(id) => self.runs.full = (self.runs.full != Some(id)).then_some(id),
            Inspect(id, key) => {
                self.runs.focus = Some(key.clone());
                self.runs.full = None;
                self.runs.review = None;
                self.send(Cmd::Runs(Request::Review(id, key)));
            }
            Back => self.runs.review = None,
            Open(id, view) => {
                if !self.sessions.iter().any(|s| s.id == id) {
                    self.error = Some("关联会话已被移除".into());
                    return;
                }
                self.deck = None;
                self.history(id);
                if view == "terminal" {
                    self.change_view(false, false);
                }
                if matches!(view, "diff" | "browser") {
                    self.drawer = Some(true);
                    self.diff = view == "diff";
                    self.panel = if self.diff { "" } else { "browser" };
                    if self.diff {
                        self.file_scroll = UniformListScrollHandle::new();
                        self.rebuild_tree();
                    }
                }
            }
        }
        cx.notify();
    }
    fn run_agent(&self) -> Preset {
        let idx = self
            .runs
            .agent
            .or_else(|| {
                PRESETS[..10]
                    .iter()
                    .position(|p| self.available.contains(&p.id))
            })
            .unwrap_or(1);
        PRESETS[idx]
    }
    fn run_editor(&self, cx: &Cx) -> Div {
        let agent = self.run_agent();
        let mut grid = row().gap(px(5.)).flex_wrap();
        for (i, a) in PRESETS[..10].iter().enumerate() {
            let on = a.id == agent.id;
            grid = grid.child(
                self.button(("run-agent", i), Act::Runs(Action::Agent(i)), cx)
                    .border_1()
                    .border_color(rgb(if on { a.color } else { LINE }))
                    .child(icon(a.id, a.color, 14.))
                    .child(label(a.name, if on { MAIN } else { SUB }, 12.))
                    .when(!self.available.contains(&a.id), |d| d.child(dot(MUTED))),
            );
        }
        let mut controls = row().gap(px(5.)).child(small("并发上限"));
        for n in 1usize..=5 {
            let on = n == self.runs.slots.unwrap_or(3);
            controls = controls.child(
                self.button(("run-cap", n), Act::Runs(Action::Slots(n)), cx)
                    .h(px(25.))
                    .when(on, |b| b.bg(rgb(LINE)))
                    .child(mono(n.to_string(), if on { GOLD } else { SUB }, 12.)),
            );
        }
        controls = controls.child(grow()).child(
            self.button("run-create", Act::Runs(Action::Start), cx)
                .h(px(33.))
                .bg(rgb(0x493722))
                .child(icon("logo", GOLD, 14.))
                .child(
                    label(
                        if self.runs.plan.is_empty() {
                            "启动协调器"
                        } else {
                            "按任务图执行"
                        },
                        GOLD,
                        13.,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                ),
        );
        let mut plan = row().gap(px(9.)).child(title("任务依赖")).child(grow());
        if self.runs.plan.is_empty() {
            plan = plan.child(
                self.button("run-template", Act::Runs(Action::Template), cx)
                    .child(label("填入只读示例", BLUE, 12.)),
            );
        } else {
            plan = plan.child(
                self.button("run-clear", Act::Runs(Action::Clear), cx)
                    .child(label("改为自动拆解", BLUE, 12.)),
            );
        }
        plan = plan.child(
            self.button("run-plan", Act::Runs(Action::EditPlan), cx)
                .bg(rgb(RAISED))
                .child(label("编辑 JSON", MAIN, 12.)),
        );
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
                    .child(title("新建 Run"))
                    .child(grow())
                    .child(small(
                        self.root().as_deref().map_or("未选择项目".into(), name),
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
                                "描述目标，例如检查认证流程并补充回归测试".into()
                            } else {
                                self.runs.goal.clone()
                            },
                            if self.runs.goal.is_empty() {
                                MUTED
                            } else {
                                MAIN
                            },
                            13.,
                        )
                        .truncate(),
                    ),
            )
            .child(title(if self.runs.plan.is_empty() {
                "Coordinator · 选择负责拆解的 Agent"
            } else {
                "默认 Worker · 各任务可单独指定 Agent"
            }))
            .child(grid)
            .child(plan);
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
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(rgb(SUB))
                    .child(self.runs.plan.clone()),
            );
        }
        content
            .child(small(
                "每个任务在独立工作树执行。门禁暂停后续调度，运行中的终端会保留。",
            ))
            .child(controls)
    }

    fn run_top(&self, cx: &Cx) -> Div {
        let mut top = row()
            .gap(px(9.))
            .child(icon("grid", GOLD, 18.))
            .child(title("星阵编排"))
            .child(tag(format!("{} Runs", self.runs.list.len())))
            .child(grow());
        if !self.runs.list.is_empty() {
            if self.runs.editing {
                top = top.child(
                    self.button("run-browse", Act::Runs(Action::Browse), cx)
                        .child(small("返回当前 Run")),
                );
            } else {
                top = top
                    .child(
                        self.button("run-list", Act::Runs(Action::ToggleList), cx)
                            .bg(rgb(RAISED))
                            .child(small("切换 Run"))
                            .child(icon("down", SUB, 12.)),
                    )
                    .child(
                        self.button("run-new", Act::Runs(Action::New), cx)
                            .bg(rgb(RAISED))
                            .child(icon("plus", GOLD, 13.))
                            .child(label("新建", GOLD, 12.)),
                    );
            }
        }
        top.child(self.glyph("run-refresh", "reload", Act::Runs(Action::Refresh), cx))
    }
    fn run_header(&self, r: &Run, cx: &Cx) -> Div {
        let (status, color) = phase(r);
        let sessions = self
            .sessions
            .iter()
            .filter(|s| r.tasks.iter().any(|t| t.session == Some(s.id)));
        let mut total = 0;
        let mut usd = None;
        let mut active = 0;
        for s in sessions {
            total += s.metrics.tokens;
            if let Some(cost) = s.metrics.cost_usd {
                *usd.get_or_insert(0.) += cost;
            }
            if s.pid.is_some() {
                active += 1;
            }
        }
        let ended = if r.terminal() {
            r.updated
        } else {
            Local::now().timestamp()
        };
        let dt = (ended - r.created).max(0);
        let mut top = row()
            .gap(px(8.))
            .child(dot(color))
            .child(mono(status, color, 12.))
            .child(
                title(format!("Run #{} · {}", r.id, cut(&r.goal, 62)))
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
        if !r.terminal() {
            let (action, text) = if r.mode == Mode::Live {
                (Control::Pause, "暂停调度")
            } else {
                (Control::Resume, "恢复调度")
            };
            top = top.child(
                self.button("run-toggle", Act::Runs(Action::Signal(r.id, action)), cx)
                    .bg(rgb(LINE))
                    .child(label(text, MAIN, 12.)),
            );
            let stop = if self.runs.cancel {
                Action::Signal(r.id, Control::Cancel)
            } else {
                Action::CancelConfirm
            };
            top = top.child(self.button("run-stop", Act::Runs(stop), cx).child(label(
                if self.runs.cancel {
                    "确认停止 · 保留终端"
                } else {
                    "停止"
                },
                RED,
                12.,
            )));
        }
        let line = row()
            .gap(px(12.))
            .child(small(cut(&name(&r.root), 20)))
            .child(mono(format!("{} Agents Active", active), BLUE, 11.))
            .child(mono(
                format!("{:02}:{:02}:{:02}", dt / 3600, dt / 60 % 60, dt % 60),
                SUB,
                11.,
            ))
            .child(mono(format!("{} tok", compact(total)), SUB, 11.))
            .child(mono(
                usd.map_or_else(|| "费用未上报".into(), |v| format!("${v:.2}")),
                SUB,
                11.,
            ))
            .child(grow())
            .child(small(format!(
                "并发上限 {} · {}",
                r.parallel,
                self.profile_label(r.profile)
            )));
        card().flex_shrink_0().child(top).child(line)
    }
    fn run_gate(&self, r: &Run, t: &Task, i: usize, cx: &Cx) -> Div {
        let key = &t.spec.id;
        let action = |d| Control::Decision(key.clone(), d, String::new());
        let answer = t.stage == Stage::Question && t.instructions.is_empty();
        let approve = if answer {
            Action::Field(r.id, action(Decision::Approve))
        } else {
            Action::Signal(r.id, action(Decision::Approve))
        };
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
                    .child(label("Decision Gate", GOLD, 13.).font_weight(FontWeight::SEMIBOLD))
                    .child(mono(key.clone(), MAIN, 12.).truncate())
                    .child(grow())
                    .child(label(metric(t).0, GOLD, 11.)),
            )
            .child(
                div()
                    .text_color(rgb(MAIN))
                    .text_size(px(13.))
                    .child(t.note.clone()),
            )
            .child(
                div()
                    .text_color(rgb(SUB))
                    .text_size(px(12.))
                    .child(t.spec.prompt.clone()),
            );
        for k in &t.spec.after {
            if let Some(d) = r.task(k) {
                gate = gate.child(
                    div()
                        .text_color(rgb(GREEN))
                        .text_size(px(11.))
                        .child(format!(
                            "前置任务 {k} · {}",
                            if d.note.is_empty() {
                                "已完成"
                            } else {
                                &d.note
                            }
                        )),
                );
            }
        }
        if !t.instructions.is_empty() {
            gate = gate.child(
                div()
                    .text_color(rgb(GOLD))
                    .text_size(px(12.))
                    .child(format!("补充指示 · {}", t.instructions)),
            );
        }
        let mut actions = row().flex_wrap().gap(px(6.)).child(
            self.button(("gate-approve", i), Act::Runs(approve), cx)
                .bg(rgb(0x493722))
                .child(icon("check", GOLD, 13.))
                .child(
                    label(
                        if answer {
                            "答复并继续"
                        } else {
                            "批准继续"
                        },
                        GOLD,
                        12.,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                ),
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
                .child(label("驳回并挂起", RED, 12.)),
            );
        }
        gate.child(
            actions.child(
                self.button(
                    ("gate-refine", i),
                    Act::Runs(Action::Field(r.id, action(Decision::Revise))),
                    cx,
                )
                .child(label("补充指示", GOLD, 12.)),
            ),
        )
    }
    fn run_tasks(&self, r: &Run, cx: &Cx) -> Div {
        let count = r.tasks.iter().filter(|t| t.stage == Stage::Done).count();
        let mut list = col()
            .id(("run-tasks", r.id as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(8.));
        if r.mode == Mode::Recovery {
            list=list.child(div().text_size(px(12.)).text_color(rgb(GOLD)).child("上次退出时仍有未完成任务。恢复调度会在原工作树重新启动中断的任务，请先核对已有改动。"));
        }
        if !r.terminal() {
            for (i, t) in r.tasks.iter().enumerate().filter(|(_, t)| t.pending()) {
                list = list.child(self.run_gate(r, t, i, cx));
            }
        }
        for (i, t) in r.tasks.iter().enumerate() {
            let key = &t.spec.id;
            let on = self.runs.focus.as_ref() == Some(key);
            let agent = preset(&t.spec.agent);
            let (name, color) = metric(t);
            let mut top = row()
                .gap(px(6.))
                .child(icon(agent.id, agent.color, 15.))
                .child(
                    mono(key.clone(), MAIN, 12.)
                        .max_w(relative(0.28))
                        .truncate(),
                )
                .child(small(agent.name))
                .child(grow())
                .child(dot(color))
                .child(label(name, color, 11.))
                .child(mono(format!("{}%", t.percent), color, 11.));
            if t.tree.is_some() {
                top = top.child(
                    self.button(
                        ("review-task", i),
                        Act::Runs(Action::Inspect(r.id, key.clone())),
                        cx,
                    )
                    .h(px(23.))
                    .px(px(5.))
                    .child(icon("diff", BLUE, 13.))
                    .child(label("变更", BLUE, 11.)),
                );
            }
            if !r.terminal() {
                if t.coordinator()
                    && matches!(t.stage, Stage::Running | Stage::Failed | Stage::Interrupted)
                {
                    top = top.child(
                        self.button(
                            ("run-submit-plan", i),
                            Act::Runs(Action::Field(r.id, Control::Plan(String::new()))),
                            cx,
                        )
                        .h(px(23.))
                        .px(px(5.))
                        .child(label("提交任务图", GOLD, 11.)),
                    );
                } else if t.stage == Stage::Running {
                    top = top.child(
                        self.button(
                            ("run-report", i),
                            Act::Runs(Action::Field(
                                r.id,
                                Control::Complete(key.clone(), String::new()),
                            )),
                            cx,
                        )
                        .h(px(23.))
                        .px(px(5.))
                        .child(label("人工验收", GOLD, 11.)),
                    );
                }
                if matches!(t.stage, Stage::Failed | Stage::Interrupted) && t.session.is_none() {
                    top = top.child(
                        self.button(
                            ("run-retry", i),
                            Act::Runs(Action::Signal(r.id, Control::Retry(key.clone()))),
                            cx,
                        )
                        .h(px(23.))
                        .px(px(5.))
                        .child(label("重试", GOLD, 11.)),
                    );
                }
            }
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
                .child(top)
                .child(small(format!("{deps}{}", t.spec.prompt)).w_full());
            let focus = key.clone();
            tile = tile.on_click(
                cx.listener(move |w, _, _, cx| w.runs_action(Action::Focus(focus.clone()), cx)),
            );
            if !t.note.is_empty() && !t.pending() {
                tile = tile.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(if t.stage == Stage::Failed { RED } else { SUB }))
                        .child(if on || t.stage == Stage::Failed {
                            t.note.clone()
                        } else {
                            cut(&t.note, 75)
                        }),
                );
            }
            list = list.child(
                tile.child(
                    div().w_full().h(px(3.)).bg(rgb(LINE)).rounded_full().child(
                        div()
                            .rounded_full()
                            .bg(rgb(color))
                            .w(relative(t.percent as f32 / 100.))
                            .h_full(),
                    ),
                ),
            );
        }
        card()
            .flex_1()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("runs", BLUE, 16.))
                    .child(title("Coordinator"))
                    .child(grow())
                    .child(tag(format!("{count}/{} 已完成", r.tasks.len()))),
            )
            .child(list)
    }
    fn run_inbox(&self, r: &Run, cx: &Cx) -> Div {
        if let Some(p) = self.runs.review.as_ref().filter(|p| p.run == r.id) {
            let mut head = row()
                .gap(px(8.))
                .child(icon("diff", GREEN, 15.))
                .child(title("Diff Review"))
                .child(grow())
                .child(self.glyph(
                    "run-patch-reload",
                    "reload",
                    Act::Runs(Action::Inspect(r.id, p.task.clone())),
                    cx,
                ))
                .child(self.glyph("run-patch-close", "x", Act::Runs(Action::Back), cx));
            if let Some(id) = r.task(&p.task).and_then(|t| t.session) {
                head = head.child(
                    self.button("run-annotate", Act::Runs(Action::Open(id, "diff")), cx)
                        .bg(rgb(LINE))
                        .child(label("展开", MAIN, 12.)),
                );
            }
            let mut patch = col()
                .id("run-patch")
                .flex_1()
                .min_h_0()
                .overflow_scroll()
                .bg(rgb(CODE))
                .rounded(px(6.))
                .p(px(7.));
            if p.lines.is_empty() {
                patch = patch.child(small("当前工作树没有待审阅改动"));
            }
            for (i, line) in p.lines.iter().enumerate() {
                let color = match line.chars().next() {
                    Some('+') => GREEN,
                    Some('-') => RED,
                    Some('@') => BLUE,
                    _ => SUB,
                };
                let mut ln = row().flex_shrink_0().gap(px(6.)).h(px(19.));
                if let Some(mark) = p.marks.get(i).and_then(Option::as_ref) {
                    ln = ln.child(
                        self.button(
                            ("run-line", i),
                            Act::Runs(Action::Annotate(mark.clone())),
                            cx,
                        )
                        .h(px(18.))
                        .w(px(42.))
                        .px(px(4.))
                        .bg(rgb(0x342918))
                        .justify_end()
                        .child(mono(
                            mark.anchor.line.to_string(),
                            GOLD,
                            10.,
                        )),
                    );
                } else {
                    ln = ln.child(div().w(px(42.)).flex_shrink_0());
                }
                patch = patch.child(ln.child(mono(line.clone(), color, 11.).flex_shrink_0()));
            }
            return card()
                .child(head)
                .child(small(format!("{} · {}", p.task, p.summary)))
                .child(patch);
        }
        let mut list = col()
            .id(("run-inbox", r.id as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(7.));
        if r.inbox.is_empty() {
            list = list.child(small("等待 Worker 报告进度、问题与结果"));
        }
        for item in r.inbox.iter().rev() {
            let (color, name) = match item.kind.as_str() {
                "worker_done" => (GREEN, "已完成"),
                "gate" => (GOLD, "待审批"),
                "question" => (GOLD, "提问"),
                "failed" => (RED, "失败"),
                "rejected" => (RED, "驳回"),
                "approved" => (GREEN, "批准"),
                "heartbeat" => (BLUE, "进度"),
                "starting" => (SUB, "准备中"),
                "started" => (BLUE, "执行中"),
                "plan" => (GREEN, "计划"),
                "revision" => (GOLD, "补充"),
                "retry" => (BLUE, "重试"),
                "exited" => (SUB, "已退出"),
                _ => (SUB, item.kind.as_str()),
            };
            list = list.child(
                col()
                    .flex_shrink_0()
                    .gap(px(3.))
                    .pb(px(7.))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(dot(color))
                            .child(label(name.to_string(), color, 11.))
                            .child(mono(item.task.clone(), MAIN, 11.).truncate())
                            .child(grow())
                            .child(mono(clock(item.time), MUTED, 10.)),
                    )
                    .child(
                        div()
                            .text_color(rgb(SUB))
                            .text_size(px(12.))
                            .child(item.body.clone()),
                    ),
            );
        }
        card()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("chat", BLUE, 16.))
                    .child(title("Worker Inbox"))
                    .child(grow())
                    .child(tag(r.inbox.len().to_string())),
            )
            .child(list)
    }
    fn run_preview_panel(&self, r: &Run, cx: &Cx) -> Div {
        let mut choices = r
            .tasks
            .iter()
            .filter_map(|t| t.session.map(|id| (id, t)))
            .filter(|(id, _)| self.sessions.iter().any(|s| s.id == *id))
            .collect::<Vec<_>>();
        choices.sort_by_key(|(_, t)| t.coordinator());
        let selected = self
            .run_preview
            .as_ref()
            .map(|(id, _)| *id)
            .or(self.runs.target)
            .or_else(|| self.runs.visible().first().copied());
        let index = choices
            .iter()
            .position(|(id, _)| Some(*id) == selected)
            .unwrap_or(0);
        let mut head = row()
            .gap(px(6.))
            .flex_shrink_0()
            .child(icon("browser", BLUE, 14.))
            .child(label("Live Preview", MAIN, 12.).font_weight(FontWeight::SEMIBOLD));
        if let Some(&(session, task)) = choices.get(index) {
            let key = cut(&task.spec.id, 10);
            if choices.len() > 1 {
                let next = choices[(index + 1) % choices.len()].0;
                head = head.child(
                    self.button(
                        "run-surface-target",
                        Act::Runs(Action::SurfaceTarget(next)),
                        cx,
                    )
                    .h(px(24.))
                    .px(px(6.))
                    .gap(px(4.))
                    .bg(rgb(RAISED))
                    .child(mono(key, BLUE, 11.))
                    .child(icon("right", BLUE, 11.)),
                );
            } else {
                head = head.child(tag(key));
            }
            let target = self
                .run_preview
                .as_ref()
                .filter(|(id, _)| *id == session)
                .map(|(_, url)| url.split(['?', '#']).next().unwrap_or_default().to_string());
            let open = target.is_some();
            head = head.child(
                self.button(
                    "run-surface-address",
                    Act::Runs(Action::SurfaceAddress(session)),
                    cx,
                )
                .h(px(25.))
                .px(px(7.))
                .bg(rgb(CODE))
                .border_1()
                .border_color(rgb(LINE))
                .flex_1()
                .min_w_0()
                .child(
                    mono(
                        target.unwrap_or_else(|| "打开页面".into()),
                        if open { MAIN } else { GOLD },
                        11.,
                    )
                    .min_w_0()
                    .flex_1()
                    .truncate(),
                )
                .child(icon("open", SUB, 11.)),
            );
        }
        if self.run_preview.is_some() {
            head = head.child(self.glyph(
                "run-surface-close",
                "x",
                Act::Runs(Action::SurfaceClose),
                cx,
            ));
        }
        card()
            .w(relative(0.37))
            .min_w(px(360.))
            .flex_shrink_0()
            .p(px(10.))
            .gap(px(8.))
            .child(head)
            .child(self.run_surface(cx))
    }
    fn run_terminals(&self, r: &Run, cx: &Cx) -> Div {
        let ids = self.runs.visible();
        let dock = !self.compact && self.runs.show_surface();
        let mut panes = div()
            .flex()
            .flex_row()
            .flex_shrink_0()
            .gap(px(10.))
            .h(px(if self.runs.full.is_some() { 475. } else { 254. }));
        if ids.is_empty() {
            return card()
                .flex_shrink_0()
                .h(px(108.))
                .items_center()
                .justify_center()
                .child(icon("terminal", MUTED, 19.))
                .child(small(if r.terminal() {
                    "没有关联终端"
                } else {
                    "工作树与会话就绪后，将在此显示实时终端"
                }));
        }
        for (i, id) in ids.into_iter().enumerate() {
            let Some(t) = r.tasks.iter().find(|t| t.session == Some(id)) else {
                continue;
            };
            let a = preset(&t.spec.agent);
            let top = row()
                .gap(px(6.))
                .child(icon(a.id, a.color, 16.))
                .child(mono(t.spec.id.clone(), MAIN, 12.).truncate())
                .child(grow())
                .child(
                    self.button(
                        ("run-preview", i),
                        Act::Runs(if dock {
                            Action::SurfaceAddress(id)
                        } else {
                            Action::Open(id, "browser")
                        }),
                        cx,
                    )
                    .h(px(25.))
                    .px(px(5.))
                    .child(icon("browser", BLUE, 13.))
                    .child(label("预览", BLUE, 11.)),
                )
                .child(
                    self.button(
                        ("run-takeover", i),
                        Act::Runs(Action::Open(id, "terminal")),
                        cx,
                    )
                    .bg(rgb(LINE))
                    .h(px(25.))
                    .child(label("接管", MAIN, 12.)),
                )
                .child(
                    self.button(("run-max", i), Act::Runs(Action::Enlarge(id)), cx)
                        .size(px(24.))
                        .px_0()
                        .justify_center()
                        .child(icon(
                            if self.runs.full.is_some() {
                                "split"
                            } else {
                                "max"
                            },
                            SUB,
                            14.,
                        )),
                );
            let mut panel = card().flex_1().p(px(10.)).child(top);
            if self.sessions.iter().any(|s| s.id == id && s.pid.is_some()) {
                panel = panel.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.monitor(id, cx)),
                );
            } else {
                panel = panel.child(
                    col()
                        .flex_1()
                        .justify_center()
                        .items_center()
                        .bg(rgb(CODE))
                        .child(small("终端已离线，可在会话中查看历史")),
                );
            }
            panes = panes.child(
                panel.child(
                    row()
                        .gap(px(6.))
                        .child(icon("branch", SUB, 12.))
                        .child(mono(t.branch.clone(), SUB, 10.).truncate())
                        .child(grow())
                        .child(mono(format!("#{id} · {}", a.name), MUTED, 10.)),
                ),
            );
        }
        if dock {
            panes = panes.child(self.run_preview_panel(r, cx));
        }
        panes
    }
    pub(super) fn runs_view(&mut self, cx: &mut Cx) -> AnyElement {
        let mut page = col()
            .id("runs-page")
            .size_full()
            .bg(rgb(CANVAS))
            .overflow_y_scroll()
            .p(px(14.))
            .gap(px(10.))
            .child(self.run_top(cx));
        if self.runs.history {
            let mut list = col()
                .id("run-history")
                .max_h(px(183.))
                .flex_shrink_0()
                .overflow_y_scroll()
                .p(px(7.))
                .gap(px(2.))
                .bg(rgb(SURFACE))
                .rounded(px(8.));
            for (i, r) in self.runs.list.iter().enumerate() {
                let (name, c) = phase(r);
                let selected = self.runs.current().is_some_and(|s| s.id == r.id);
                list = list.child(
                    self.button(("run-pick", i), Act::Runs(Action::Select(r.id)), cx)
                        .when(selected, |d| d.bg(rgb(LINE)))
                        .child(dot(c))
                        .child(mono(format!("#{}", r.id), MAIN, 12.))
                        .child(small(r.goal.clone()).flex_1().min_w_0())
                        .child(label(name, c, 11.))
                        .child(mono(clock(r.updated), MUTED, 10.)),
                );
            }
            page = page.child(list);
        }
        if let Some(r) = self.runs.current().filter(|_| !self.runs.editing) {
            let middle = div()
                .flex()
                .flex_row()
                .flex_shrink_0()
                .h(px(327.))
                .gap(px(10.))
                .child(self.run_tasks(r, cx))
                .child(
                    self.run_inbox(r, cx)
                        .w(relative(0.37))
                        .when(!self.compact, |panel| panel.min_w(px(360.)).flex_shrink_0()),
                );
            page = page
                .child(self.run_header(r, cx))
                .child(middle)
                .child(self.run_terminals(r, cx));
        } else {
            page = page.child(
                col()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .pt(px(24.))
                    .child(self.run_editor(cx)),
            );
        }
        page.into_any_element()
    }
}

#[cfg(test)]
mod tests;
