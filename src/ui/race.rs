//! Active comparisons are snapshots. Clicking an adoption method only opens a
//! confirmation, whose payload is pinned to the exact diff that was displayed.
use super::*;
use crate::race::{Approval, Board, Card, Event, Method, Request, Summary};

#[derive(Default)]
pub(super) struct State {
    recent: Vec<Summary>,
    board: Option<Box<Board>>,
    selected: Vec<String>,
    prompt: String,
    check: String,
    pending: Option<Confirmation>,
    notice: Option<String>,
    loading: bool,
}
struct Confirmation {
    title: String,
    description: String,
    submit: &'static str,
    request: Request,
}
#[derive(Clone)]
pub(super) enum Action {
    Back,
    Select(Option<i64>),
    Refresh,
    Toggle(String),
    Prompt,
    Command,
    Create,
    Check,
    Choose(i64, Method),
    Cleanup,
    Confirm,
    Cancel,
    Session(i64),
    Folder(PathBuf),
    Dismiss,
}

fn card_box() -> Div {
    col()
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(12.))
}
impl Workspace {
    pub(super) fn race_event(&mut self, event: Event, cx: &mut Cx) {
        match event {
            Event::Board(recent, board) => {
                if self.race.board.as_ref().map(|b| b.summary.id)
                    != board.as_ref().map(|b| b.summary.id)
                {
                    self.race.pending = None;
                }
                self.race.recent = recent;
                self.race.board = board;
                self.race.loading = false;
            }
            Event::Notice(msg) => self.race.notice = Some(msg),
            Event::Error(msg) => {
                self.race.loading = false;
                if matches!(self.deck, Some(Deck::Race)) {
                    self.error = Some(msg);
                } else {
                    self.race.notice = Some(msg);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn race_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        self.dialog = None;
        match a {
            Action::Prompt => self.race.prompt = value,
            Action::Command => self.race.check = value,
            _ => (),
        }
        cx.notify();
    }

    fn race_send(&mut self, req: Request) {
        if self.tx.try_send(Cmd::Race(req)).is_ok() {
            self.race.loading = true;
            self.race.notice = None;
        } else {
            self.error = Some("后台忙，操作尚未提交".into());
        }
    }

    pub(super) fn race_action(&mut self, a: Action, cx: &mut Cx) {
        use self::Action::*;
        if self.race.loading && matches!(a, Create | Check | Choose(..) | Cleanup | Confirm) {
            return;
        }
        if !matches!(a, Confirm) {
            self.race.pending = None;
        }
        match a {
            Back => self.deck = None,
            Select(id) => self.race_send(Request::Select(id)),
            Refresh => self.race_send(Request::Refresh),
            Dismiss => self.race.notice = None,
            Cancel => (),
            Prompt => self.field(
                "竞速任务 · 原文发送给所有选手",
                &self.race.prompt.clone(),
                Field::Race(Prompt),
            ),
            Command => self.field(
                "测试命令 · 用空格分隔，或填写 JSON 参数数组",
                &self.race.check.clone(),
                Field::Race(Command),
            ),
            Toggle(agent) => {
                if self.race.selected.contains(&agent) {
                    self.race.selected.retain(|v| v != &agent);
                } else if !self.available.contains(&agent.as_str()) {
                    self.dialog = Some(Dialog::Programs);
                } else if self.race.selected.len() == 5 {
                    self.error = Some("一次最多选择 5 个 Agent".into());
                } else {
                    self.race.selected.push(agent);
                }
            }
            Create => {
                let Some(project) = self.project.as_ref().filter(|p| p.is_git) else {
                    self.error = Some("请先打开一个 Git 仓库".into());
                    return;
                };
                if !(2..=5).contains(&self.race.selected.len())
                    || self
                        .race
                        .selected
                        .iter()
                        .any(|a| !self.available.contains(&a.as_str()))
                {
                    self.error = Some("请选择 2–5 个可用的 Agent".into());
                    return;
                }
                if self.race.prompt.trim().is_empty() {
                    self.race_action(Prompt, cx);
                    return;
                }
                let root = project.root.clone();
                let parent = self.active().filter(|s| s.root == root).map(|s| s.id);
                let agents = self.race.selected.clone();
                self.race.pending = Some(Confirmation {
                    title: format!("并发启动 {} 个 Agent", agents.len()),
                    description: format!(
                        "从 {} 的 HEAD 创建独立工作树，执行已授权的项目配方，并向 {} 分别发送任务。原目录未提交的改动不会复制。",
                        root.display(),
                        agents
                            .iter()
                            .map(|a| preset(a).name)
                            .collect::<Vec<_>>()
                            .join("、")
                    ),
                    submit: "创建并发送",
                    request: Request::New {
                        root,
                        agents,
                        prompt: self.race.prompt.clone(),
                        profile: self.profile,
                        parent,
                    },
                });
            }
            Check => {
                let Some(b) = &self.race.board else { return };
                if b.checking {
                    return;
                }
                let cmd = self.race.check.trim().to_owned();
                if cmd.is_empty() {
                    self.race_action(Command, cx);
                    return;
                }
                self.race.pending = Some(Confirmation {
                    title: "在各选手工作树执行本地测试".into(),
                    description: format!(
                        "命令「{}」将在每个工作树中独立运行，可能执行项目代码或写入文件。只运行你信任的命令。",
                        cmd
                    ),
                    submit: "运行测试",
                    request: Request::Check(b.summary.id, cmd),
                });
            }
            Choose(key, method) => {
                let Some(b) = &self.race.board else { return };
                let Some(card) = b.cards.iter().find(|c| c.entry.id == key) else {
                    return;
                };
                let s = &b.summary;
                if s.winner.is_some() || b.checking {
                    return;
                }
                if !card.review.problem.is_empty() || card.review.files == 0 {
                    self.error = Some("请先刷新并核实变更".into());
                    return;
                }
                let action = match method {
                    Method::Merge => format!(
                        "把当前快照合入 {}，保留选手提交历史并创建合并提交。预览仅显示最终差异，请另外核对历史提交。",
                        s.branch
                    ),
                    Method::Squash => format!("把当前快照作为单个新提交写入 {}。", s.branch),
                    Method::Pr => {
                        let Some(repo) = &b.repo else {
                            self.error =
                                Some("请先配置单一的 GitHub origin 远端及已登录的 gh".into());
                            return;
                        };
                        format!(
                            "将快照作为单个提交推送到 github.com/{repo} 的 stars/race-{}-{}，向 {} 创建 PR。可见范围跟随目标仓库。",
                            s.id, card.entry.agent, s.branch
                        )
                    }
                };
                let status = match &card.score {
                    Some(score) if score.total == 0 && score.ok => "验证命令成功，未识别用例数。",
                    Some(score) if score.ok => "测试通过。",
                    Some(_) => "测试未通过。",
                    None => "当前版本未经测试。",
                };
                self.race.pending = Some(Confirmation {
                    title: format!(
                        "{} · 采纳 {} 的 {} 个变更文件",
                        method.name(),
                        preset(&card.entry.agent).name,
                        card.review.files
                    ),
                    description: format!(
                        "{status}{action} 包含选手尚未提交的工作区内容。采纳后将移除其他已停止且干净的工作树，保留所有分支。"
                    ),
                    submit: if method == Method::Pr {
                        "推送并创建 PR"
                    } else {
                        "确认采纳"
                    },
                    request: Request::Adopt(Approval {
                        race: s.id,
                        entry: key,
                        method,
                        revision: card.review.revision.clone(),
                        repo: b.repo.clone(),
                    }),
                });
            }
            Cleanup => {
                let Some(b) = &self.race.board else { return };
                self.race.pending=Some(Confirmation{
                    title:format!("清理 Race #{} 的工作树",b.summary.id),
                    description:"仅移除本次竞速中已停止且干净的未采纳工作树。保留所有分支、运行中的会话以及含未跟踪、忽略或未提交文件的目录。".into(),
                    submit:"确认清理",
                    request:Request::Clean(b.summary.id),
                });
            }
            Confirm => {
                if let Some(confirmation) = self.race.pending.take() {
                    self.race_send(confirmation.request);
                }
            }
            Session(id) => {
                self.deck = None;
                if self.sessions.iter().any(|s| s.id == id && s.pid.is_some()) {
                    self.activate(id);
                } else {
                    self.history(id);
                }
            }
            Folder(root) => {
                self.deck = None;
                self.send(Cmd::Inspect(root));
            }
        }
        cx.notify();
    }

    pub(super) fn race_view(&mut self, cx: &mut Cx) -> AnyElement {
        let r = &self.race;
        let mut strip = row()
            .id("race-history")
            .h(px(42.))
            .flex_shrink_0()
            .gap(px(5.))
            .px(px(16.))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                self.button("race-new", Act::Race(Action::Select(None)), cx)
                    .when(r.board.is_none(), |b| b.bg(rgb(0x39291c)))
                    .child(icon("plus", GOLD, 14.))
                    .child(label("新建竞速", GOLD, 12.)),
            );
        for s in &r.recent {
            let active = r.board.as_ref().is_some_and(|b| b.summary.id == s.id);
            strip = strip.child(
                self.button(
                    ("race", s.id as usize),
                    Act::Race(Action::Select(Some(s.id))),
                    cx,
                )
                .when(active, |d| d.bg(rgb(RAISED)))
                .child(mono(
                    format!("#{}", s.id),
                    if active { GOLD } else { SUB },
                    11.,
                ))
                .child(label(
                    cut(&name(&s.root), 22),
                    if active { MAIN } else { SUB },
                    12.,
                ))
                .when(s.winner.is_some(), |b| b.child(icon("check", GREEN, 12.))),
            );
        }
        let mut panel = col()
            .relative()
            .size_full()
            .min_h_0()
            .flex_1()
            .bg(rgb(CANVAS))
            .child(
                row()
                    .w_full()
                    .px(px(16.))
                    .h(px(50.))
                    .flex_shrink_0()
                    .gap(px(8.))
                    .bg(rgb(SIDE))
                    .child(self.glyph("back-race", "back", Act::Race(Action::Back), cx))
                    .child(icon("grid", GOLD, 16.))
                    .child(label("Race · 竞速", MAIN, 15.).font_weight(FontWeight::SEMIBOLD))
                    .child(grow())
                    .when(r.loading, |d| d.child(label("处理中…", BLUE, 12.)))
                    .child(
                        self.button("race-refresh", Act::Race(Action::Refresh), cx)
                            .child(icon("reload", SUB, 13.))
                            .child(label("刷新", SUB, 12.)),
                    ),
            )
            .child(strip);
        if let Some(text) = &r.notice {
            panel = panel.child(
                self.button("race-notice", Act::Race(Action::Dismiss), cx)
                    .bg(rgb(0x12252d))
                    .h_auto()
                    .py(px(7.))
                    .rounded_none()
                    .child(icon("info", BLUE, 14.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .text_color(rgb(MAIN))
                            .child(text.clone()),
                    )
                    .child(icon("x", SUB, 13.)),
            );
        }
        panel = panel.child(match &r.board {
            None => self.race_form(cx),
            Some(b) => self.race_board(b, cx),
        });
        if let Some(pending) = &r.pending {
            panel = panel.child(
                div()
                    .id("race-confirm")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .flex()
                    .justify_center()
                    .items_center()
                    .bg(rgba(0x04060cc0))
                    .child(
                        card_box()
                            .id("race-approve")
                            .w(px(480.))
                            .max_w(relative(0.94))
                            .max_h(relative(0.94))
                            .overflow_y_scroll()
                            .p(px(20.))
                            .gap(px(15.))
                            .border_color(rgb(0x785832))
                            .child(
                                row().gap(px(9.)).child(icon("shield", GOLD, 16.)).child(
                                    label(pending.title.clone(), MAIN, 15.)
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD),
                                ),
                            )
                            .child(
                                div()
                                    .text_color(rgb(SUB))
                                    .line_height(px(22.))
                                    .child(pending.description.clone()),
                            )
                            .child(
                                row()
                                    .justify_end()
                                    .gap(px(7.))
                                    .child(
                                        self.button("race-cancel", Act::Race(Action::Cancel), cx)
                                            .child(label("取消", SUB, 13.)),
                                    )
                                    .child(
                                        self.button("race-adopt", Act::Race(Action::Confirm), cx)
                                            .bg(rgb(0x463619))
                                            .child(
                                                label(pending.submit, GOLD, 13.)
                                                    .font_weight(FontWeight::SEMIBOLD),
                                            ),
                                    ),
                            ),
                    ),
            );
        }
        panel.into_any_element()
    }

    fn race_form(&self, cx: &Cx) -> AnyElement {
        let r = &self.race;
        let mut choices = row().flex_wrap().gap(px(8.)).w_full();
        for p in &PRESETS[..10] {
            let ready = self.available.contains(&p.id);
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
        let target = self
            .project
            .as_ref()
            .filter(|p| p.is_git)
            .map(|p| format!("{}   ·   {}", name(&p.root), p.branch))
            .unwrap_or_else(|| "打开 Git 仓库".ui_text().to_string());
        let body = card_box()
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
            .child(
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
                    ),
            )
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
            .child(choices)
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

    fn race_board(&self, b: &Board, cx: &Cx) -> AnyElement {
        let s = &b.summary;
        let verified = b
            .cards
            .iter()
            .filter_map(|c| c.score.as_ref())
            .collect::<Vec<_>>();
        let passed = verified.iter().filter(|r| r.ok).count();
        let mut lanes = row()
            .id("race-lanes")
            .items_start()
            .gap(px(10.))
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_x_scroll();
        for c in &b.cards {
            lanes = lanes.child(self.race_card(b, c, cx));
        }
        let mut body = col()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(14.))
            .gap(px(10.))
            .child(
                row()
                    .gap(px(8.))
                    .h(px(27.))
                    .flex_shrink_0()
                    .child(mono(format!("Race #{}", s.id), GOLD, 13.))
                    .child(label(name(&s.root), MAIN, 13.).truncate())
                    .child(icon("branch", MUTED, 13.))
                    .child(mono(s.branch.clone(), SUB, 12.).truncate())
                    .child(tag(cut(&s.base, 9)))
                    .child(grow())
                    .when(!s.outcome.is_empty(), |d| {
                        d.child(label(s.outcome.clone(), GREEN, 11.).truncate())
                    })
                    .child(
                        self.button("clean-race", Act::Race(Action::Cleanup), cx)
                            .child(label("清理工作树", SUB, 12.)),
                    ),
            )
            .child(
                row()
                    .gap(px(8.))
                    .h(px(32.))
                    .flex_shrink_0()
                    .child(
                        self.button("race-check-edit", Act::Race(Action::Command), cx)
                            .flex_1()
                            .min_w_0()
                            .flex_shrink()
                            .border_1()
                            .border_color(rgb(LINE))
                            .bg(rgb(CODE))
                            .child(icon("terminal", SUB, 14.))
                            .child(
                                mono(
                                    if self.race.check.is_empty() {
                                        "设置测试命令，例如 cargo test".ui_text().to_string()
                                    } else {
                                        self.race.check.clone()
                                    },
                                    if self.race.check.is_empty() {
                                        MUTED
                                    } else {
                                        MAIN
                                    },
                                    12.,
                                )
                                .truncate(),
                            ),
                    )
                    .child(
                        self.button("race-check", Act::Race(Action::Check), cx)
                            .bg(rgb(RAISED))
                            .child(icon("review", BLUE, 14.))
                            .child(label(
                                if b.checking {
                                    "测试中…"
                                } else {
                                    "并行测试"
                                },
                                BLUE,
                                12.,
                            )),
                    ),
            );
        body = body.child(lanes);
        body.child(
            row()
                .gap(px(6.))
                .flex_shrink_0()
                .when(!verified.is_empty(), |d| {
                    d.child(tag(format!("验证成功  {passed}/{}", verified.len())))
                })
                .child(icon("shield", MUTED, 12.))
                .child(
                    label(
                        "相对发起时 HEAD · 包含未提交与未跟踪文件 · 点击刷新获取最新差异",
                        MUTED,
                        11.,
                    )
                    .truncate(),
                ),
        )
        .into_any_element()
    }

    fn race_card(&self, b: &Board, c: &Card, cx: &Cx) -> Div {
        let e = &c.entry;
        let key = e.id as usize;
        let agent = preset(&e.agent);
        let selected = b.summary.winner == Some(e.id);
        let review = &c.review;
        let mut head = row()
            .gap(px(8.))
            .child(icon(agent.id, agent.color, 17.))
            .child(label(agent.name, MAIN, 14.).font_weight(FontWeight::SEMIBOLD))
            .child(grow())
            .when(selected, |d| {
                d.child(icon("check", GREEN, 14.))
                    .child(label("已采纳", GREEN, 12.))
            });
        if !e.removed {
            if let Some(id) = e
                .session
                .filter(|id| self.sessions.iter().any(|s| s.id == *id))
            {
                head = head.child(
                    self.button(("r-session", key), Act::Race(Action::Session(id)), cx)
                        .h(px(24.))
                        .px(px(6.))
                        .child(label(format!("#{id}"), BLUE, 11.))
                        .child(icon("open", BLUE, 12.)),
                );
            }
            if !e.path.as_os_str().is_empty() {
                head = head.child(
                    self.button(("r-wt", key), Act::Race(Action::Folder(e.path.clone())), cx)
                        .h(px(24.))
                        .px(px(5.))
                        .child(icon("folder", SUB, 14.)),
                );
            }
        }
        let mut stats = row()
            .gap(px(7.))
            .child(label(format!("{} 文件", review.files), SUB, 11.))
            .child(mono(format!("+{}", review.added), GREEN, 11.))
            .child(mono(format!("−{}", review.deleted), RED, 11.))
            .child(grow());
        if let Some(score) = &c.score {
            let stat = if score.total == 0 {
                if score.ok {
                    "命令成功".ui_text().to_string()
                } else {
                    "命令失败".ui_text().to_string()
                }
            } else {
                format!(
                    "{}/{} · {:.0}%",
                    score.passed,
                    score.total,
                    100. * score.passed as f64 / score.total as f64
                )
            };
            stats = stats.child(mono(stat, if score.ok { GREEN } else { RED }, 11.));
        } else {
            stats = stats.child(label(
                if b.checking {
                    "测试中…"
                } else {
                    "未测试"
                },
                MUTED,
                11.,
            ));
        }
        let top = col()
            .gap(px(7.))
            .p(px(12.))
            .flex_shrink_0()
            .child(head)
            .child(
                row()
                    .gap(px(6.))
                    .child(dot(if e.active { BLUE } else { MUTED }))
                    .child(label(e.state.clone(), SUB, 11.).truncate())
                    .child(grow())
                    .child(mono(e.branch.clone(), MUTED, 10.5).truncate()),
            )
            .child(stats)
            .when_some(c.score.as_ref(), |d, s| {
                d.when(!s.detail.is_empty(), |d| {
                    d.child(label(s.detail.clone(), if s.ok { SUB } else { RED }, 11.).truncate())
                })
            })
            .when(!review.problem.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(RED))
                        .child(cut(&review.problem, 110)),
                )
            });
        let mut code = col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(CODE))
            .border_y_1()
            .border_color(rgb(BORDER));
        if review.lines.is_empty() {
            code = code.items_center().justify_center().child(label(
                if e.removed {
                    "工作树已清理"
                } else if review.problem.is_empty() {
                    "暂无变更"
                } else {
                    "无法显示差异"
                },
                MUTED,
                12.,
            ));
        } else {
            let eid = e.id;
            code = code.child(
                uniform_list(
                    ("race-diff", key),
                    review.lines.len(),
                    cx.processor(move |w, range: std::ops::Range<usize>, _, _| {
                        let Some(card) = w
                            .race
                            .board
                            .as_ref()
                            .and_then(|b| b.cards.iter().find(|c| c.entry.id == eid))
                        else {
                            return vec![];
                        };
                        range
                            .filter_map(|i| card.review.lines.get(i))
                            .map(|text| {
                                let (bg, fg) = if text.starts_with("diff --git")
                                    || text.starts_with("index ")
                                    || text.starts_with("--- ")
                                    || text.starts_with("+++ ")
                                {
                                    (SURFACE, SUB)
                                } else if text.starts_with("@@") {
                                    (0x15253a, BLUE)
                                } else if text.starts_with('+') {
                                    (0x112724, 0x8bebc8)
                                } else if text.starts_with('-') {
                                    (0x2b1923, 0xff9c9c)
                                } else {
                                    (CODE, 0xc9d5e9)
                                };
                                row()
                                    .h(px(20.))
                                    .min_w_full()
                                    .px(px(10.))
                                    .bg(rgb(bg))
                                    .child(mono(text.clone(), fg, 12.).flex_shrink_0())
                            })
                            .collect()
                    }),
                )
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(review.widest)
                .size_full(),
            );
        }
        let mut bottom = row()
            .h(px(46.))
            .flex_shrink_0()
            .px(px(9.))
            .gap(px(5.))
            .justify_center();
        if b.summary.winner.is_none()
            && !e.removed
            && review.problem.is_empty()
            && review.files > 0
            && !b.checking
        {
            for mode in [Method::Merge, Method::Squash, Method::Pr] {
                bottom = bottom.child(
                    self.button(
                        (mode.name(), key),
                        Act::Race(Action::Choose(e.id, mode)),
                        cx,
                    )
                    .bg(rgb(if mode == Method::Merge {
                        0x44321d
                    } else {
                        RAISED
                    }))
                    .child(label(
                        mode.name(),
                        if mode == Method::Merge { GOLD } else { SUB },
                        12.,
                    )),
                );
            }
        } else {
            bottom = bottom.child(label(
                if selected {
                    "已采纳此方案"
                } else if b.summary.winner.is_some() {
                    "保留原始分支"
                } else if b.checking {
                    "等待测试完成"
                } else {
                    "刷新后可审阅并采纳"
                },
                MUTED,
                11.,
            ));
        }
        card_box()
            .min_w(px(320.))
            .h_full()
            .flex_1()
            .overflow_hidden()
            .border_color(rgb(if selected { 0x836031 } else { LINE }))
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .flex_shrink_0()
                    .bg(rgb(agent.color)),
            )
            .child(top)
            .child(code)
            .child(bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Board, Card, Event, Method, Request, Summary};
    use crate::{
        race::{Entry, Review, Score},
        ui::{
            Act, Cmd, Deck, Update,
            tests::{act, fixture},
        },
    };
    use gpui::{TestAppContext, px, size};

    fn comparison(revision: &str, checking: bool) -> Event {
        let summary = Summary {
            id: 12,
            base: "a".repeat(40),
            branch: "main".into(),
            root: "/test".into(),
            winner: None,
            outcome: String::new(),
        };
        let cards = ["codex", "claude", "gemini"]
            .iter()
            .enumerate()
            .map(|(i, &agent)| Card {
                entry: Entry {
                    id: i as i64 + 1,
                    agent: agent.into(),
                    path: format!("/test-wt-race-12-{agent}").into(),
                    branch: format!("wt/race-12-{agent}"),
                    session: Some(i as i64 + 7),
                    state: "已完成".into(),
                    active: i == 0,
                    removed: false,
                },
                review: Review {
                    revision: revision.into(),
                    files: 1,
                    added: 1,
                    deleted: 1,
                    widest: Some(2),
                    lines: vec![
                        "diff --git a/test b/test".into(),
                        "@@ -1 +1 @@".into(),
                        format!("+{agent} {}", "字段".repeat(120)),
                        "-base".into(),
                    ],
                    problem: if i == 2 {
                        "不能显示敏感文件".into()
                    } else {
                        String::new()
                    },
                },
                score: (i < 2).then(|| Score {
                    passed: 12 - i,
                    total: 12,
                    ok: i == 0,
                    detail: if i == 0 {
                        "命令成功".into()
                    } else {
                        "命令失败".into()
                    },
                }),
            })
            .collect();
        Event::Board(
            vec![summary.clone()],
            Some(Box::new(Board {
                summary,
                cards,
                checking,
                repo: Some("demo/stars".into()),
            })),
        )
    }

    #[gpui::test]
    fn launch_requires_confirmation_and_keeps_prompt(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        act(&view, cx, Act::Deck(Some(Deck::Race)));
        for agent in ["codex", "claude"] {
            act(&view, cx, Act::Race(Action::Toggle(agent.into())));
        }
        act(&view, cx, Act::Race(Action::Prompt));
        cx.simulate_input("修复边界情况");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("补充测试");
        cx.simulate_keystrokes("enter");
        act(&view, cx, Act::Race(Action::Create));
        act(&view, cx, Act::Race(Action::Cancel));
        assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(_))));
        act(&view, cx, Act::Race(Action::Create));
        act(&view, cx, Act::Race(Action::Confirm));
        act(&view, cx, Act::Race(Action::Confirm));
        let mut sent = rx.try_iter().filter_map(|cmd| match cmd {
            Cmd::Race(req) => Some(req),
            _ => None,
        });
        assert!(matches!(sent.next(), Some(Request::New {
            agents, prompt, parent: Some(7), root, ..
        }) if agents == ["codex","claude"] && prompt == "修复边界情况\n补充测试" && root.to_str() == Some("/test")));
        assert!(sent.next().is_none());
    }

    #[gpui::test]
    fn compare_and_approve_only_reviewed_revision(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        act(&view, cx, Act::Deck(Some(Deck::Race)));
        for (width, height) in [(1380., 850.), (760., 490.)] {
            cx.simulate_resize(size(px(width), px(height)));
            cx.update(|window, app| {
                view.update(app, |w, cx| {
                    w.update(Update::Race(comparison("original", false)), window, cx);
                })
            });
            cx.run_until_parked();
        }
        act(&view, cx, Act::Race(Action::Command));
        cx.simulate_input("cargo test");
        cx.simulate_keystrokes("enter");
        act(&view, cx, Act::Race(Action::Check));
        assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(_))));
        act(&view, cx, Act::Race(Action::Confirm));
        assert!(
            rx.try_iter()
                .any(|cmd| matches!(cmd, Cmd::Race(Request::Check(12, s)) if s == "cargo test"))
        );
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.update(Update::Race(comparison("original", true)), window, cx);
            })
        });
        act(&view, cx, Act::Race(Action::Choose(1, Method::Merge)));
        assert!(!view.read_with(cx, |w, _| w.race.pending.is_some()));
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.update(Update::Race(comparison("original", false)), window, cx);
            })
        });
        act(&view, cx, Act::Race(Action::Choose(3, Method::Merge)));
        assert!(!view.read_with(cx, |w, _| w.race.pending.is_some()));
        act(&view, cx, Act::Race(Action::Cleanup));
        act(&view, cx, Act::Race(Action::Cancel));
        act(&view, cx, Act::Race(Action::Choose(2, Method::Squash)));
        act(&view, cx, Act::Race(Action::Cancel));
        act(&view, cx, Act::Race(Action::Choose(1, Method::Pr)));
        assert!(view.read_with(cx, |w, _| {
            w.race
                .pending
                .as_ref()
                .unwrap()
                .description
                .contains("github.com/demo/stars")
        }));
        assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(_))));
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.update(Update::Race(comparison("newer", false)), window, cx);
            })
        });
        act(&view, cx, Act::Race(Action::Confirm));
        assert!(rx.try_iter().any(|cmd| matches!(cmd, Cmd::Race(Request::Adopt(a))
            if a.race == 12 && a.entry == 1 && a.method == Method::Pr && a.revision == "original" && a.repo.as_deref() == Some("demo/stars"))));
    }
}
