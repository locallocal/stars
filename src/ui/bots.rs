//! Native bot deck. All filesystem access and calendar calculation lives in
//! the bot actor; the UI only holds the most recent snapshot and edit drafts.
use super::*;
use crate::bots::{Bot, Change, Data, Document, Event, Plan, Record, Request, schedule};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Team,
    Inbox,
    Crew,
    Schedule,
    History,
}
#[derive(Default)]
pub(super) struct State {
    data: Box<Data>,
    page: Page,
    adding: bool,
    members: HashSet<i64>,
    target: Option<i64>,
    rule: String,
    filter: String,
    pending: Option<Change>,
    notice: Option<(String, u32)>,
    unsaved: std::collections::HashMap<(i64, Document), String>,
    expanded: HashSet<i64>,
}
impl State {
    pub(super) fn jump_bots(&self) -> Vec<(String, Act)> {
        self.data
            .bots
            .iter()
            .map(|b| {
                (
                    format!("@{}  ·  {}  ·  {}", b.name, b.agent, name(&b.root)),
                    Act::Bots(if b.enabled {
                        Action::Run(b.id)
                    } else {
                        Action::Home
                    }),
                )
            })
            .collect()
    }
    pub(super) fn needs(&self) -> usize {
        self.data.jobs.iter().filter(|j| j.waiting()).count()
    }
    pub(super) fn count(&self) -> usize {
        self.data.bots.len()
    }
    fn target(&self) -> Option<&Bot> {
        self.target
            .and_then(|id| self.data.bot(id))
            .or_else(|| self.data.bots.first())
    }
    fn selected_rule(&self) -> &str {
        if self.rule.is_empty() {
            schedule::PRESETS[2].2
        } else {
            &self.rule
        }
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Home,
    Inbox,
    Crew,
    Schedule,
    History,
    Refresh,
    Dismiss,
    New,
    Choose(&'static str),
    Create(&'static str, PathBuf, i64),
    Run(i64),
    Read(i64, Document),
    Write(i64, Document, String),
    Member(i64),
    NewCrew,
    SendGroup(i64, String),
    Target(i64),
    Rule(String),
    Cron,
    Rrule,
    Filter,
    Goal(i64, String, String),
    Reply(i64),
    Apply(Change),
    Ask(Change),
    Confirm,
    Cancel,
    Copy(String),
    Expand(i64),
}

fn card() -> Div {
    col()
        .min_w_0()
        .flex_shrink_0()
        .p(px(15.))
        .gap(px(10.))
        .rounded(px(11.))
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(SURFACE))
}
fn title(s: impl Into<SharedString>) -> Div {
    label(s, MAIN, 14.)
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
}
fn text(s: impl Into<SharedString>, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(19.))
        .text_color(rgb(color))
        .child(s.ui_text())
}
fn pill(t: impl Into<SharedString>, ink: u32) -> Div {
    label(t, ink, 11.)
        .bg(rgb(CODE))
        .px(px(8.))
        .line_height(px(21.))
        .rounded(px(6.))
}
fn info(symbol: &'static str, heading: &str, hint: &str) -> Div {
    card()
        .items_center()
        .py(px(48.))
        .gap(px(9.))
        .child(icon(symbol, BLUE, 24.))
        .child(title(heading.to_owned()))
        .child(text(hint.to_owned(), MUTED))
}
fn line(s: &str, n: usize) -> String {
    cut(&s.replace(['\r', '\n'], " "), n)
}
fn tone(job: &Record) -> u32 {
    match job.state.as_str() {
        "approval" | "waiting" => GOLD,
        "done" => GREEN,
        "failed" => RED,
        "running" | "launching" => BLUE,
        _ => MUTED,
    }
}

impl Workspace {
    fn bot_submit(&mut self, c: Change) {
        self.bots.notice = None;
        self.send(Cmd::Bots(Request::Change(c)));
    }

    pub(super) fn bots_event(&mut self, e: Event, cx: &mut Cx) {
        match e {
            Event::Snapshot(data) => {
                self.bots.members.retain(|&id| data.bot(id).is_some());
                self.bots.data = data;
            }
            Event::Notice(msg) => {
                self.bots.notice = Some((msg, GREEN));
            }
            Event::Saved(id, doc, msg) => {
                self.bots.notice = Some((msg, GREEN));
                self.bots.unsaved.remove(&(id, doc));
            }
            Event::Error(msg) => self.bots.notice = Some((msg, RED)),
            Event::Document(id, doc, body) => {
                if self.deck == Some(Deck::Bots) && self.dialog.is_none() {
                    let bot = self
                        .bots
                        .data
                        .bot(id)
                        .map(|b| b.name.clone())
                        .unwrap_or_default();
                    self.field(
                        &format!("@{bot} · 编辑 {}", doc.name()),
                        &body,
                        Field::Bots(Action::Write(id, doc, body.clone())),
                    );
                }
            }
        }
        cx.notify();
    }

    pub(super) fn bots_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        self.dialog = None;
        match a {
            Action::Create(agent, root, profile) => {
                self.bots.adding = false;
                self.bot_submit(Change::Add {
                    name: value,
                    root,
                    agent: agent.into(),
                    profile,
                });
            }
            Action::Run(id) => self.bots.pending = Some(Change::Run(id, value)),
            Action::Write(bot, doc, original) => {
                self.bots.unsaved.insert((bot, doc), value.clone());
                self.bot_submit(Change::Save {
                    bot,
                    doc,
                    original,
                    text: value,
                });
            }
            Action::Reply(id) => self.bots.pending = Some(Change::Reply(id, value)),
            Action::NewCrew => {
                let ids = self.bots.members.iter().copied().collect();
                self.bot_submit(Change::Crew(value, ids));
                self.bots.members.clear();
            }
            Action::SendGroup(id, _) => {
                if let Some(crew) = self.bots.data.crews.iter().find(|c| c.id == id) {
                    match crew.targets(&self.bots.data.bots, &value) {
                        Ok(_) => self.bots.pending = Some(Change::Group(id, value)),
                        Err(e) => self.field(
                            &e.to_string(),
                            &value,
                            Field::Bots(Action::SendGroup(id, String::new())),
                        ),
                    }
                } else {
                    self.bots.notice = Some(("群组已解散，请刷新".into(), RED));
                }
            }
            Action::Cron => self.bots.rule = value.trim().to_owned(),
            Action::Rrule => {
                self.bots.rule = format!("RRULE:{}", value.trim().trim_start_matches("RRULE:"))
            }
            Action::Filter => self.bots.filter = value.trim().to_owned(),
            Action::Goal(bot, rule, filter) => {
                self.bots.pending = Some(Change::Schedule {
                    bot,
                    goal: value,
                    rule,
                    filter,
                })
            }
            _ => (),
        }
        cx.notify();
    }

    pub(super) fn bots_action(&mut self, a: Action, cx: &mut Cx) {
        use self::Action::*;
        if !matches!(a, Confirm) {
            self.bots.pending = None;
        }
        match a {
            Home | Inbox | Crew | Schedule | History => {
                self.deck = Some(Deck::Bots);
                self.obs.visible = false;
                self.bots.page = match a {
                    Inbox => Page::Inbox,
                    Crew => Page::Crew,
                    Schedule => Page::Schedule,
                    History => Page::History,
                    _ => Page::Team,
                };
            }
            Refresh => {
                self.send(Cmd::Bots(Request::Refresh));
                self.send(Cmd::Detect);
            }
            Dismiss => self.bots.notice = None,
            New => {
                self.bots.adding = self.bots.page != Page::Team || !self.bots.adding;
                self.bots.page = Page::Team;
            }
            Choose(agent) => {
                if let Some(root) = self.root() {
                    self.field(
                        &format!("新建 {} 星使 · 输入名称", preset(agent).name),
                        "",
                        Field::Bots(Create(agent, root, self.profile)),
                    );
                } else {
                    self.error = Some("请先打开项目或工作树".into());
                }
            }
            Run(id) => {
                if let Some(b) = self.bots.data.bot(id) {
                    self.field(
                        &format!("发送给 @{} · 填写任务", b.name),
                        "",
                        Field::Bots(Run(id)),
                    );
                }
            }
            Read(id, doc) => self.send(Cmd::Bots(Request::Read(id, doc))),
            Member(id) => {
                if !self.bots.members.remove(&id) {
                    self.bots.members.insert(id);
                }
            }
            NewCrew => {
                if self.bots.members.len() < 2 {
                    self.bots.notice = Some(("请先勾选至少两名成员".into(), GOLD));
                } else {
                    self.field("新建 Crew · 输入群组名称", "", Field::Bots(NewCrew));
                }
            }
            SendGroup(id, member) => {
                self.field(
                    "联合任务 · @everyone 或 @成员 开头",
                    &format!("@{member} "),
                    Field::Bots(SendGroup(id, member)),
                );
            }
            Target(id) => {
                self.bots.page = Page::Schedule;
                self.bots.target = Some(id);
            }
            Rule(value) => self.bots.rule = value,
            Cron => {
                let selected = self.bots.selected_rule();
                let start = if selected.split_whitespace().count() == 5 {
                    selected.to_owned()
                } else {
                    "0 9 * * 1-5".into()
                };
                self.field("Cron · 分 时 日 月 星期", &start, Field::Bots(Cron));
            }
            Rrule => {
                let selected = self
                    .bots
                    .selected_rule()
                    .strip_prefix("RRULE:")
                    .unwrap_or("FREQ=WEEKLY;BYDAY=MO,WE,FR;BYHOUR=9;BYMINUTE=0")
                    .to_owned();
                self.field("RRULE · 本地时间", &selected, Field::Bots(Rrule));
            }
            Filter => self.field(
                "事件筛选词 · 留空匹配全部",
                &self.bots.filter.clone(),
                Field::Bots(Filter),
            ),
            Goal(id, rule, filter) => self.field(
                "自动任务 · 触发后发送的提示词",
                "",
                Field::Bots(Goal(id, rule, filter)),
            ),
            Reply(id) => self.field("回答星使的问题", "", Field::Bots(Reply(id))),
            Apply(change) => self.bot_submit(change),
            Ask(change) => self.bots.pending = Some(change),
            Confirm => {
                if let Some(change) = self.bots.pending.take() {
                    self.bot_submit(change)
                }
            }
            Cancel => (),
            Copy(s) => {
                cx.write_to_clipboard(ClipboardItem::new_string(s));
                self.bots.notice = Some(("已复制到剪贴板".into(), GREEN));
            }
            Expand(id) => {
                if !self.bots.expanded.remove(&id) {
                    self.bots.expanded.insert(id);
                }
            }
            Create(..) | Write(..) => (),
        }
        cx.notify();
    }

    fn bot_btn(
        &self,
        id: impl Into<ElementId>,
        act: Action,
        title: impl Into<SharedString>,
        ink: u32,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.button(id, Act::Bots(act), cx)
            .px(px(9.))
            .h(px(28.))
            .bg(rgb(RAISED))
            .child(label(title, ink, 12.))
    }
    fn bot_main(
        &self,
        id: impl Into<ElementId>,
        act: Action,
        title: impl Into<SharedString>,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.bot_btn(id, act, title, CODE, cx).bg(rgb(GOLD))
    }

    pub(super) fn bots_view(&mut self, cx: &mut Cx) -> AnyElement {
        let state = &self.bots;
        let needs = state.needs();
        let running = state.data.jobs.iter().filter(|j| j.active()).count();
        let mut nav = row()
            .id("bots-nav")
            .overflow_x_scroll()
            .h(px(47.))
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .px(px(15.))
            .gap(px(5.))
            .border_b_1()
            .border_color(rgb(BORDER));
        for (i, (key, text, action)) in [
            (Page::Team, format!("星使  {}", state.count()), Action::Home),
            (Page::Inbox, format!("Needs You  {needs}"), Action::Inbox),
            (
                Page::Crew,
                format!("Crew  {}", state.data.crews.len()),
                Action::Crew,
            ),
            (
                Page::Schedule,
                format!("自动化  {}", state.data.plans.len()),
                Action::Schedule,
            ),
            (Page::History, "运行记录".into(), Action::History),
        ]
        .into_iter()
        .enumerate()
        {
            let active = key == state.page;
            let attention = key == Page::Inbox && needs > 0;
            nav = nav.child(
                self.button(("bots-tab", i), Act::Bots(action), cx)
                    .when(active, |b| b.bg(rgb(RAISED)))
                    .when(attention, |b| b.child(dot(GOLD)))
                    .child(label(
                        text,
                        if attention {
                            GOLD
                        } else if active {
                            MAIN
                        } else {
                            SUB
                        },
                        12.,
                    )),
            );
        }
        let mut root = col()
            .relative()
            .size_full()
            .min_h_0()
            .bg(rgb(CANVAS))
            .child(
                row()
                    .px(px(20.))
                    .h(px(56.))
                    .gap(px(10.))
                    .flex_shrink_0()
                    .bg(rgb(SIDE))
                    .child(icon("bots", GOLD, 20.))
                    .child(title("Star Bots"))
                    .child(label("常驻星使", SUB, 13.))
                    .child(grow())
                    .child(dot(if running > 0 { GREEN } else { MUTED }))
                    .child(mono(format!("{running} 活跃"), SUB, 11.))
                    .child(self.glyph("bots-refresh", "reload", Act::Bots(Action::Refresh), cx))
                    .child(self.bot_main("bots-add", Action::New, "＋ 新建星使", cx)),
            )
            .child(nav);
        if let Some((message, ink)) = &state.notice {
            root = root.child(
                row()
                    .flex_shrink_0()
                    .bg(rgb(0x152232))
                    .px(px(18.))
                    .py(px(6.))
                    .gap(px(8.))
                    .child(icon("info", *ink, 14.))
                    .child(text(message.clone(), *ink).flex_1())
                    .child(self.glyph("bots-dismiss", "x", Act::Bots(Action::Dismiss), cx)),
            );
        }
        let mut body = col()
            .id(("bot-page", state.page as usize))
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .px(px(20.))
            .py(px(18.))
            .gap(px(12.));
        match state.page {
            Page::Team => {
                if state.adding || state.count() == 0 {
                    body = body.child(self.bot_create(cx));
                }
                if needs > 0 {
                    body = body.child(
                        self.button("bot-unresolved", Act::Bots(Action::Inbox), cx)
                            .bg(rgb(0x30251b))
                            .h(px(40.))
                            .child(dot(GOLD))
                            .child(label(format!("{needs} 条请求等待处理"), GOLD, 13.))
                            .child(grow())
                            .child(label("查看收件箱", GOLD, 12.))
                            .child(icon("right", GOLD, 15.)),
                    );
                }
                for bot in &state.data.bots {
                    body = body.child(self.bot_card(bot, cx));
                }
            }
            Page::Crew => {
                if state.count() < 2 {
                    body = body.child(info(
                        "profile",
                        "组建协作群组",
                        "添加至少两位星使后，可用 @everyone 下发联合目标。",
                    ));
                } else {
                    body = body.child(self.bot_create_crew(cx));
                    for crew in &state.data.crews {
                        body = body.child(self.bot_crew_card(crew, cx));
                    }
                }
            }
            Page::Schedule => {
                if state.count() == 0 {
                    body = body.child(info(
                        "clock",
                        "还没有自动任务",
                        "先新建一位星使，再选择定时或事件触发。",
                    ));
                } else {
                    body = body.child(self.bot_create_schedule(cx));
                    for plan in &state.data.plans {
                        body = body.child(self.bot_schedule_card(plan, cx));
                    }
                }
            }
            Page::Inbox | Page::History => {
                let inbox = state.page == Page::Inbox;
                if (inbox && needs == 0) || state.data.jobs.is_empty() {
                    body = body.child(if inbox {
                        info(
                            "check",
                            "没有待处理请求",
                            "星使发来的问题和授权请求会在此集中显示。",
                        )
                    } else {
                        info(
                            "activity",
                            "尚无运行记录",
                            "派发任务后，可在这里查看执行状态和回报。",
                        )
                    });
                }
                for job in state.data.jobs.iter().filter(|j| !inbox || j.waiting()) {
                    body = body.child(self.bot_job_card(job, cx));
                }
            }
        }
        root = root.child(body);
        if let Some(change) = &state.pending {
            root = root.child(self.bot_confirm(change, cx));
        }
        root.into_any_element()
    }

    fn bot_create(&self, cx: &Cx) -> Div {
        let mut view = card()
            .gap(px(14.))
            .child(title("选择星使使用的 Agent"))
            .child(text(
                "每位星使拥有独立的角色和长期记忆。派发时在绑定项目中启动原生 CLI。",
                SUB,
            ));
        let Some(root) = self.root() else {
            return view.child(
                self.button("bot-open", Act::Open, cx)
                    .child(icon("folder", GOLD, 16.))
                    .child(label("打开本地项目", GOLD, 13.)),
            );
        };
        view = view.child(
            row()
                .gap(px(7.))
                .child(icon("folder", BLUE, 15.))
                .child(mono(root.display().to_string(), SUB, 11.).truncate())
                .child(grow())
                .child(icon("profile", SUB, 14.))
                .child(label(self.profile_label(self.profile), SUB, 12.)),
        );
        let mut choices = row().gap(px(7.)).flex_wrap();
        for p in PRESETS.iter().filter(|p| p.id != "shell") {
            let ready = self.available.contains(&p.id);
            let action = if ready {
                Act::Bots(Action::Choose(p.id))
            } else {
                Act::Modal(Dialog::Programs)
            };
            choices = choices.child(
                self.button(p.id, action, cx)
                    .h(px(35.))
                    .rounded(px(7.))
                    .bg(rgb(RAISED))
                    .child(icon(p.id, p.color, 16.))
                    .child(label(p.name, if ready { MAIN } else { MUTED }, 12.))
                    .child(if ready { dot(GREEN) } else { dot(LINE) }),
            );
        }
        view.child(choices)
            .child(label("灰色表示未检测到程序，点击可配置路径。", MUTED, 11.))
    }

    fn bot_card(&self, b: &Bot, cx: &Cx) -> Div {
        let id = b.id as usize;
        let agent = preset(&b.agent);
        let latest = self.bots.data.jobs.iter().find(|j| j.bot == b.id);
        let active = latest.filter(|j| j.active());
        let (status, ink) = if let Some(j) = active {
            (j.label(), tone(j))
        } else if !b.enabled {
            ("已暂停", MUTED)
        } else {
            ("就绪", GREEN)
        };
        let mut actions = row().flex_wrap().gap(px(6.));
        if b.enabled && active.is_none() {
            actions =
                actions.child(self.bot_main(("bot-run", id), Action::Run(b.id), "派发任务", cx));
        } else if let Some(j) = active {
            if j.waiting() {
                actions =
                    actions.child(self.bot_main(("bot-answer", id), Action::Inbox, "处理请求", cx));
            }
            if let Some(session) = j.session {
                actions = actions.child(
                    self.button(("bot-live", id), Act::Session(session), cx)
                        .child(icon("terminal", BLUE, 14.))
                        .child(label("打开会话", BLUE, 12.)),
                );
            }
        }
        for (key, doc) in [
            ("bot-soul", Document::Soul),
            ("bot-memory", Document::Memory),
        ] {
            actions = actions.child(self.bot_btn(
                (key, id),
                Action::Read(b.id, doc),
                doc.name(),
                MAIN,
                cx,
            ));
            if let Some(text) = self.bots.unsaved.get(&(b.id, doc)) {
                actions = actions.child(self.bot_btn(
                    SharedString::from(format!("bot-draft-{id}-{key}")),
                    Action::Copy(text.clone()),
                    format!("复制 {} 未保存草稿", doc.name()),
                    GOLD,
                    cx,
                ));
            }
        }
        actions = actions
            .child(self.bot_btn(
                ("bot-plans", id),
                Action::Target(b.id),
                "添加计划",
                BLUE,
                cx,
            ))
            .child(self.bot_btn(
                ("bot-home", id),
                Action::Copy(b.home.display().to_string()),
                "复制目录",
                SUB,
                cx,
            ))
            .child(self.bot_btn(
                ("bot-toggle", id),
                Action::Apply(Change::Toggle(b.id, !b.enabled)),
                if b.enabled { "暂停" } else { "恢复" },
                SUB,
                cx,
            ));
        if !b.enabled && active.is_none() {
            actions = actions.child(self.bot_btn(
                ("bot-archive", id),
                Action::Ask(Change::Archive(b.id)),
                "归档",
                RED,
                cx,
            ));
        }
        let mut card = card()
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        row()
                            .size(px(36.))
                            .justify_center()
                            .bg(rgb(CODE))
                            .rounded(px(9.))
                            .child(icon(agent.id, agent.color, 20.)),
                    )
                    .child(
                        col()
                            .min_w_0()
                            .gap(px(2.))
                            .child(title(format!("@{}", b.name)))
                            .child(
                                label(
                                    format!("{}  ·  {}", agent.name, self.profile_label(b.profile)),
                                    SUB,
                                    11.,
                                )
                                .truncate(),
                            ),
                    )
                    .child(grow())
                    .child(mono(format!("#{id}"), MUTED, 11.))
                    .child(pill(status, ink)),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(icon("folder", MUTED, 14.))
                    .child(mono(b.root.display().to_string(), SUB, 11.).truncate()),
            );
        if let Some(job) = latest {
            card = card.child(
                row().gap(px(7.)).child(dot(tone(job))).child(
                    label(
                        format!(
                            "{}  ·  {}",
                            schedule::time(job.started),
                            line(&job.goal, 90)
                        ),
                        SUB,
                        12.,
                    )
                    .truncate(),
                ),
            );
        }
        card.child(actions)
    }

    fn bot_create_crew(&self, cx: &Cx) -> Div {
        let mut members = row().flex_wrap().gap(px(7.));
        for b in &self.bots.data.bots {
            let selected = self.bots.members.contains(&b.id);
            members = members.child(
                self.bot_btn(
                    ("crew-member", b.id as usize),
                    Action::Member(b.id),
                    format!("@{}", b.name),
                    if selected { BLUE } else { SUB },
                    cx,
                )
                .when(selected, |d| {
                    d.bg(rgb(0x123043)).child(icon("check", BLUE, 13.))
                }),
            );
        }
        card()
            .child(
                row()
                    .child(title("组建 Crew"))
                    .child(grow())
                    .child(self.bot_main(
                        "crew-new",
                        Action::NewCrew,
                        format!("创建群组  ·  {}", self.bots.members.len()),
                        cx,
                    )),
            )
            .child(text(
                "选择成员后输入群组名。每位成员在自己的项目与账号中执行任务。",
                SUB,
            ))
            .child(members)
    }

    fn bot_crew_card(&self, crew: &crate::bots::Crew, cx: &Cx) -> Div {
        let key = crew.id as usize;
        let mut mentions = row().flex_wrap().gap(px(7.)).child(self.bot_main(
            ("crew-all", key),
            Action::SendGroup(crew.id, "everyone".into()),
            "@everyone",
            cx,
        ));
        for b in crew.members.iter().filter_map(|&id| self.bots.data.bot(id)) {
            let p = preset(&b.agent);
            mentions = mentions.child(self.bot_btn(
                SharedString::from(format!("crew-{key}-{}", b.id)),
                Action::SendGroup(crew.id, b.name.clone()),
                format!("@{}", b.name),
                p.color,
                cx,
            ));
        }
        let mut panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("chat", BLUE, 17.))
                    .child(title(crew.name.clone()))
                    .child(tag(format!("{} 人", crew.members.len())))
                    .child(grow())
                    .child(self.bot_btn(
                        ("crew-dismiss", key),
                        Action::Ask(Change::Disband(crew.id)),
                        "解散",
                        MUTED,
                        cx,
                    )),
            )
            .child(text(
                "点击 @成员 下发联合目标，多个成员名之间用空格分隔。",
                SUB,
            ))
            .child(mentions);
        for batch in self
            .bots
            .data
            .batches
            .iter()
            .filter(|item| item.crew == crew.id)
            .take(5)
        {
            let id = batch.id as usize;
            let expanded = self.bots.expanded.contains(&batch.id);
            let summary = if expanded {
                batch.summary.clone()
            } else {
                cut(&batch.summary, 250)
            };
            panel = panel.child(
                col()
                    .gap(px(7.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(rgb(CODE))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(pill(
                                if batch.pending {
                                    "协作中"
                                } else {
                                    "联合回报"
                                },
                                if batch.pending { BLUE } else { MAIN },
                            ))
                            .child(mono(schedule::time(batch.started), MUTED, 11.))
                            .child(grow())
                            .child(self.bot_btn(
                                ("crew-copy", id),
                                Action::Copy(batch.summary.clone()),
                                "复制汇总",
                                SUB,
                                cx,
                            ))
                            .when(summary.len() != batch.summary.len() || expanded, |d| {
                                d.child(self.bot_btn(
                                    ("crew-expand", id),
                                    Action::Expand(batch.id),
                                    if expanded { "收起" } else { "展开" },
                                    BLUE,
                                    cx,
                                ))
                            }),
                    )
                    .child(text(batch.goal.clone(), MAIN))
                    .child(text(summary, SUB)),
            );
        }
        panel
    }

    fn bot_create_schedule(&self, cx: &Cx) -> Div {
        let Some(target) = self.bots.target() else {
            return card();
        };
        let mut bots = row().flex_wrap().gap(px(5.));
        for b in &self.bots.data.bots {
            bots = bots.child(
                self.bot_btn(
                    ("schedule-bot", b.id as usize),
                    Action::Target(b.id),
                    format!("@{}", b.name),
                    if b.id == target.id { GOLD } else { SUB },
                    cx,
                )
                .when(b.id == target.id, |d| d.bg(rgb(0x36291e))),
            );
        }
        let current = self.bots.selected_rule();
        let mut rules = row().flex_wrap().gap(px(5.));
        for (key, title, rule) in schedule::PRESETS {
            rules = rules.child(
                self.bot_btn(
                    key,
                    Action::Rule(rule.into()),
                    title,
                    if current == rule { BLUE } else { SUB },
                    cx,
                )
                .when(current == rule, |d| d.bg(rgb(0x123043))),
            );
        }
        rules = rules
            .child(self.bot_btn("schedule-cron", Action::Cron, "自定义 Cron", MAIN, cx))
            .child(self.bot_btn("schedule-rrule", Action::Rrule, "RRULE", MAIN, cx));
        let mut events = row().flex_wrap().gap(px(5.));
        for (kind, title) in schedule::TRIGGERS {
            let rule = format!("event:{kind}");
            let active = current == rule;
            events = events.child(
                self.bot_btn(
                    kind,
                    Action::Rule(rule),
                    title,
                    if active { BLUE } else { SUB },
                    cx,
                )
                .when(active, |d| d.bg(rgb(0x123043))),
            );
        }
        let event = current.starts_with("event:");
        let filter = if event {
            self.bots.filter.clone()
        } else {
            String::new()
        };
        let mut panel = card()
            .child(title("新建自动化"))
            .child(bots)
            .child(
                mono(
                    format!(
                        "{}  ·  {}",
                        preset(&target.agent).name,
                        target.root.display()
                    ),
                    SUB,
                    11.,
                )
                .truncate(),
            )
            .child(label("按时间  ·  系统时区", SUB, 12.))
            .child(rules)
            .child(label("按事件  ·  由本地入口触发", SUB, 12.))
            .child(events);
        if event {
            panel = panel.child(
                row()
                    .gap(px(8.))
                    .child(self.bot_btn("schedule-match", Action::Filter, "事件筛选词", BLUE, cx))
                    .child(
                        label(
                            if filter.is_empty() {
                                "匹配此类型的所有事件"
                            } else {
                                filter.as_str()
                            }
                            .to_owned(),
                            SUB,
                            12.,
                        )
                        .truncate(),
                    ),
            );
        }
        panel
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("clock", BLUE, 15.))
                    .child(mono(current.to_owned(), MAIN, 12.).truncate())
                    .child(grow())
                    .child(self.bot_main(
                        "schedule-goal",
                        Action::Goal(target.id, current.into(), filter),
                        "填写指令",
                        cx,
                    )),
            )
            .child(text(
                "仅在 Stars 打开且星使启用时触发。离线期间错过的任务不会补发。",
                MUTED,
            ))
    }

    fn bot_schedule_card(&self, p: &Plan, cx: &Cx) -> Div {
        let id = p.id as usize;
        let Some(bot) = self.bots.data.bot(p.bot) else {
            return card();
        };
        let enabled = p.enabled && bot.enabled;
        let status = if !p.enabled {
            "已停用".into()
        } else if !bot.enabled {
            "星使已暂停".into()
        } else {
            p.next.map_or_else(
                || "等待事件".into(),
                |t| format!("下次 {}", schedule::time(t)),
            )
        };
        let mut panel = card()
            .child(
                row()
                    .gap(px(9.))
                    .child(icon("clock", if enabled { GREEN } else { MUTED }, 16.))
                    .child(title(format!(
                        "@{}  ·  {}",
                        bot.name,
                        schedule::label(&p.rule)
                    )))
                    .child(grow())
                    .child(mono(format!("#{id}"), MUTED, 11.))
                    .child(pill(status, if enabled { GREEN } else { MUTED })),
            )
            .child(text(cut(&p.goal, 250), MAIN));
        if !p.filter.is_empty() {
            panel = panel.child(text(format!("事件包含「{}」", p.filter), BLUE));
        }
        if !p.note.is_empty() {
            let time = p.last.map(schedule::time).unwrap_or_default();
            panel = panel.child(text(format!("{time}  {}", p.note), SUB));
        }
        panel.child(
            row()
                .flex_wrap()
                .gap(px(6.))
                .child(self.bot_btn(
                    ("plan-now", id),
                    Action::Ask(Change::Fire(p.id)),
                    "运行一次",
                    BLUE,
                    cx,
                ))
                .child(self.bot_btn(
                    ("plan-toggle", id),
                    Action::Apply(Change::Enable(p.id, !p.enabled)),
                    if p.enabled { "暂停" } else { "启用" },
                    SUB,
                    cx,
                ))
                .child(self.bot_btn(
                    ("plan-copy", id),
                    Action::Copy(p.goal.clone()),
                    "复制指令",
                    SUB,
                    cx,
                ))
                .child(self.bot_btn(
                    ("plan-remove", id),
                    Action::Ask(Change::Remove(p.id)),
                    "移除",
                    RED,
                    cx,
                )),
        )
    }

    fn bot_job_card(&self, j: &Record, cx: &Cx) -> Div {
        let id = j.id as usize;
        let mut panel = card()
            .when(j.waiting(), |d| d.border_color(rgb(0x644824)))
            .child(
                row()
                    .gap(px(8.))
                    .child(dot(tone(j)))
                    .child(title(format!("@{}", j.name)))
                    .child(label(j.source.clone(), SUB, 12.).truncate())
                    .child(grow())
                    .child(mono(
                        format!("#{id}   {}", schedule::time(j.started)),
                        MUTED,
                        11.,
                    ))
                    .child(pill(j.label(), tone(j))),
            )
            .child(text(j.goal.clone(), SUB));
        if !j.detail.is_empty() {
            panel = panel.child(
                text(j.detail.clone(), MAIN)
                    .bg(rgb(CODE))
                    .p(px(11.))
                    .rounded(px(7.)),
            );
        }
        let mut actions = row().flex_wrap().gap(px(6.));
        if j.state == "waiting" {
            actions =
                actions.child(self.bot_main(("bot-reply", id), Action::Reply(j.id), "回复", cx));
        }
        if let Some(session) = j.session
            && let Some(s) = self.sessions.iter().find(|s| s.id == session)
        {
            if s.pid.is_some() {
                actions = actions.child(
                    self.button(("job-session", id), Act::Session(session), cx)
                        .child(icon("terminal", BLUE, 14.))
                        .child(label(
                            if j.state == "approval" {
                                "在原生会话确认"
                            } else {
                                "打开会话"
                            },
                            BLUE,
                            12.,
                        )),
                );
            } else if s.metrics.transcript.is_some() {
                actions = actions.child(
                    self.button(("job-history", id), Act::History(session), cx)
                        .child(label("历史对话", BLUE, 12.)),
                );
            }
        }
        if !j.detail.is_empty() {
            actions = actions.child(self.bot_btn(
                ("job-copy", id),
                Action::Copy(j.detail.clone()),
                "复制回报",
                SUB,
                cx,
            ));
        }
        panel.child(actions)
    }

    fn bot_confirm(&self, change: &Change, cx: &Cx) -> Stateful<Div> {
        let lookup = |id: &i64| {
            self.bots.data.bot(*id).map_or_else(
                || format!("#{id}"),
                |b| {
                    format!(
                        "@{} · {} · {}\n{}",
                        b.name,
                        preset(&b.agent).name,
                        self.profile_label(b.profile),
                        b.root.display()
                    )
                },
            )
        };
        let (heading, body, accept) = match change {
            Change::Run(id, goal) => (
                "派发任务",
                format!("{}\n\n{}", lookup(id), goal),
                "启动并发送",
            ),
            Change::Group(id, goal) => {
                let members = self
                    .bots
                    .data
                    .crews
                    .iter()
                    .find(|c| c.id == *id)
                    .and_then(|c| c.targets(&self.bots.data.bots, goal).ok())
                    .map(|(bots, _)| {
                        bots.iter()
                            .map(|b| lookup(&b.id))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                (
                    "派发联合任务",
                    format!("各成员将使用绑定的项目与账号独立运行。\n{members}\n\n{goal}"),
                    "派发",
                )
            }
            Change::Reply(id, reply) => {
                let question = self
                    .bots
                    .data
                    .jobs
                    .iter()
                    .find(|j| j.id == *id)
                    .map(|j| format!("@{} · {}", j.name, j.detail))
                    .unwrap_or_default();
                (
                    "回复星使",
                    format!("任务 #{id}  {question}\n\n{reply}"),
                    "发送回复",
                )
            }
            Change::Schedule {
                bot,
                goal,
                rule,
                filter,
            } => (
                "启用自动化",
                format!(
                    "{}\n{}  {}\n\n{}\n\n触发后将自动启动 Agent 并发送指令。",
                    lookup(bot),
                    rule,
                    filter,
                    goal
                ),
                "启用计划",
            ),
            Change::Archive(id) => (
                "归档星使",
                format!(
                    "{}\n将移除该星使的计划，保留认知文件和执行记录。",
                    lookup(id)
                ),
                "归档",
            ),
            Change::Disband(id) => (
                "解散 Crew",
                format!("群组 #{id} 将解散，成员和执行记录保留。"),
                "解散",
            ),
            Change::Fire(id) => {
                let details = self
                    .bots
                    .data
                    .plans
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| format!("{}\n\n{}", lookup(&p.bot), p.goal))
                    .unwrap_or_default();
                (
                    "立即运行一次",
                    format!("独立执行计划 #{id}，不会改变原定触发时间。\n{details}"),
                    "立即派发",
                )
            }
            Change::Remove(id) => (
                "移除计划",
                format!("将停止并移除计划 #{id}，不影响已派发任务。"),
                "移除",
            ),
            _ => ("确认操作", String::new(), "确认"),
        };
        div()
            .id("bot-confirmation")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x030509bf))
            .child(
                card()
                    .w(px(470.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.9))
                    .gap(px(16.))
                    .child(title(heading))
                    .child(
                        div()
                            .id("bot-confirm-body")
                            .overflow_y_scroll()
                            .max_h(px(280.))
                            .child(text(body, SUB)),
                    )
                    .child(
                        row()
                            .gap(px(8.))
                            .child(grow())
                            .child(self.bot_btn("bot-cancel", Action::Cancel, "取消", SUB, cx))
                            .child(self.bot_main("bot-confirm", Action::Confirm, accept, cx)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Act, Action, Bot, Change, Cmd, Data, Document, Event, Page, Plan, Record, Request,
    };
    use crate::{
        bots::{Batch, Crew},
        ui::tests::{act, fixture},
    };
    use gpui::{TestAppContext, px, size};

    fn demo() -> Event {
        let bots = ["Scout", "Atlas"]
            .iter()
            .enumerate()
            .map(|(i, &name)| Bot {
                id: i as i64 + 1,
                name: name.into(),
                root: "/test".into(),
                agent: if i == 0 { "codex" } else { "claude" }.into(),
                profile: 0,
                enabled: true,
                home: format!("/test/bot-{i}").into(),
            })
            .collect();
        Event::Snapshot(Box::new(Data {
            bots,
            jobs: vec![Record {
                id: 8,
                bot: 1,
                name: "Scout".into(),
                session: Some(7),
                state: "waiting".into(),
                source: "手动".into(),
                goal: "验证版本".into(),
                detail: "需要哪个版本？".into(),
                started: 100,
                batch: None,
            }],
            crews: vec![Crew {
                id: 2,
                name: "Ship".into(),
                members: vec![1, 2],
            }],
            plans: vec![Plan {
                id: 3,
                bot: 2,
                rule: "event:github.ci".into(),
                goal: "分析异常".into(),
                enabled: true,
                next: None,
                last: Some(99),
                note: "已派发".into(),
                filter: "stars".into(),
                anchor: 0,
            }],
            batches: vec![Batch {
                id: 4,
                crew: 2,
                goal: "准备发布".into(),
                started: 100,
                summary: "已完成".into(),
                pending: false,
            }],
        }))
    }
    #[gpui::test]
    fn cards_and_replies_stay_bound_to_the_job(cx: &mut TestAppContext) {
        let (view, cx, recv) = fixture(cx);
        cx.update(|_, app| view.update(app, |w, cx| w.bots_event(demo(), cx)));
        assert_eq!(
            view.read_with(cx, |w, _| (w.bots.needs(), w.bots.count())),
            (1, 2)
        );
        for (width, height) in [(1440., 900.), (800., 600.)] {
            cx.simulate_resize(size(px(width), px(height)));
            for tab in [
                Action::Home,
                Action::Schedule,
                Action::Crew,
                Action::History,
                Action::Inbox,
            ] {
                act(&view, cx, Act::Bots(tab));
            }
        }
        assert_eq!(view.read_with(cx, |w, _| w.bots.page), Page::Inbox);
        act(&view, cx, Act::Bots(Action::Reply(8)));
        cx.simulate_input("v0.6");
        cx.simulate_keystrokes("enter");
        assert!(
            !recv
                .try_iter()
                .any(|cmd| matches!(cmd, Cmd::Bots(Request::Change(_))))
        );
        act(&view, cx, Act::Bots(Action::Confirm));
        assert!(
            recv.try_iter().any(
                |cmd| matches!(cmd,Cmd::Bots(Request::Change(Change::Reply(8,v))) if v=="v0.6")
            )
        );
    }
    #[gpui::test]
    fn cancellation_and_invalid_mentions_never_dispatch(cx: &mut TestAppContext) {
        let (view, cx, recv) = fixture(cx);
        cx.update(|_, app| view.update(app, |w, cx| w.bots_event(demo(), cx)));
        act(&view, cx, Act::Bots(Action::Schedule));
        act(&view, cx, Act::Bots(Action::Ask(Change::Fire(3))));
        act(&view, cx, Act::Bots(Action::Cancel));
        act(&view, cx, Act::Bots(Action::Crew));
        act(&view, cx, Act::Bots(Action::SendGroup(2, "Ghost".into())));
        cx.simulate_input("验证版本");
        cx.simulate_keystrokes("enter");
        assert!(view.read_with(cx, |w, _| w.dialog.is_some()
            && w.form.text == "@Ghost 验证版本"
            && w.bots.pending.is_none()));
        cx.simulate_keystrokes("escape");
        assert!(
            !recv
                .try_iter()
                .any(|c| matches!(c, Cmd::Bots(Request::Change(_))))
        );
    }
    #[gpui::test]
    fn edit_original_schedule_and_crew_selection_use_real_fields(cx: &mut TestAppContext) {
        let (view, cx, recv) = fixture(cx);
        cx.update(|_, app| view.update(app, |w, cx| w.bots_event(demo(), cx)));
        act(&view, cx, Act::Bots(Action::Home));
        cx.update(|_, app| {
            view.update(app, |w, cx| {
                w.bots_event(Event::Document(2, Document::Memory, "初稿".into()), cx)
            })
        });
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("补充测试");
        cx.simulate_keystrokes("enter");
        assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Bots(Request::Change(Change::Save{bot:2,original,text,..})) if original=="初稿" && text=="初稿\n补充测试")));
        act(&view, cx, Act::Bots(Action::Target(2)));
        act(
            &view,
            cx,
            Act::Bots(Action::Goal(2, "event:github.ci".into(), "stars".into())),
        );
        cx.simulate_input("检查失败项");
        cx.simulate_keystrokes("enter");
        act(&view, cx, Act::Bots(Action::Confirm));
        assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Bots(Request::Change(Change::Schedule{bot:2,filter,goal,..})) if filter=="stars" && goal=="检查失败项")));
        act(&view, cx, Act::Bots(Action::Crew));
        act(
            &view,
            cx,
            Act::Bots(Action::SendGroup(2, "everyone".into())),
        );
        cx.simulate_input("准备发布");
        cx.simulate_keystrokes("enter");
        act(&view, cx, Act::Bots(Action::Confirm));
        assert!(recv.try_iter().any(|cmd|matches!(cmd,Cmd::Bots(Request::Change(Change::Group(2,goal))) if goal=="@everyone 准备发布")));
    }
}
