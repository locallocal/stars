//! Native bot deck. All filesystem access and calendar calculation lives in
//! the bot actor; the UI only holds the most recent snapshot and edit drafts.
use super::*;
use crate::bots::{Bot, Change, Data, Document, Event, Plan, Record, Request, schedule};

mod automation;
mod commands;
mod confirm;
mod crew;
mod jobs;
mod team;

#[cfg(test)]
mod tests;

fn schedule_title(label: &str) -> String {
    schedule::PRESETS
        .into_iter()
        .map(|(_, title, _)| title)
        .chain(schedule::TRIGGERS.into_iter().map(|(_, title)| title))
        .find(|&title| label == title)
        .map_or_else(|| label.to_owned(), |title| title.ui_text().to_string())
}

// These messages come from the bot scheduler, never from an agent's reply.
// Keep unknown messages and all inserted names, prompts and diagnostics intact.
fn bot_notice(text: &str) -> String {
    let fixed = [
        "已解散 Crew，保留成员和执行记录",
        "已移除计划",
        "Bot 已启用",
        "Bot 已暂停，已派发任务继续运行",
        "已归档，保留认知文件与运行记录",
        "计划已启用",
        "计划已暂停",
        "离线期间已错过，不补发",
        "正在派发",
    ];
    if let Some(key) = fixed.into_iter().find(|&key| key == text) {
        return key.ui_text().to_string();
    }
    if let Some(bot) = text.strip_prefix("已创建 @") {
        return tr!("已创建 @{0}", bot);
    }
    if let Some(name) = text.strip_prefix("已创建 Crew · ") {
        return tr!("已创建 Crew · {0}", name);
    }
    if let Some(doc) = text
        .strip_prefix("已更新 ")
        .and_then(|s| s.strip_suffix("，下次派发时生效"))
    {
        return tr!("已更新 {0}，下次派发时生效", doc);
    }
    if let Some(ids) = text.strip_prefix("已派发任务 ") {
        return tr!("已派发任务 {0}", ids);
    }
    if let Some(session) = text.strip_prefix("回复已提交至会话 #") {
        return tr!("回复已提交至会话 #{0}", session);
    }
    if let Some((id, title)) = text
        .strip_prefix("已启用计划 #")
        .and_then(|s| s.split_once(" · "))
    {
        return tr!("已启用计划 #{0} · {1}", id, schedule_title(title));
    }
    if let Some(reason) = text.strip_prefix("跳过 · ") {
        return tr!("跳过 · {0}", reason);
    }
    if let Some(reason) = text.strip_prefix("规则已停用 · ") {
        return tr!("规则已停用 · {0}", reason);
    }
    text.to_owned()
}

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
    deck_card().flex_shrink_0().p(px(15.)).rounded(px(11.))
}

fn title(s: impl UiText) -> Div {
    deck_title(s).min_w_0().whitespace_normal()
}

fn pill(t: impl Into<SharedString>, ink: u32) -> Div {
    label(t, ink, Role::Badge)
        .bg(rgb(CODE))
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
}

fn info(symbol: &'static str, heading: &'static str, hint: &'static str) -> Div {
    card()
        .items_center()
        .py(px(48.))
        .gap(px(9.))
        .child(icon(symbol, BLUE, 24.))
        .child(title(heading))
        .child(label(hint, MUTED, Role::Hint).whitespace_normal())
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
            .child(label(title, ink, Role::Body))
    }

    fn bot_main(
        &self,
        id: impl Into<ElementId>,
        act: Action,
        title: impl Into<SharedString>,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.button(id, Act::Bots(act), cx)
            .h(px(28.))
            .bg(rgb(GOLD))
            .child(label(title, CODE, Role::Emphasis))
    }

    fn bots_nav(&self, needs: usize, cx: &Cx) -> Stateful<Div> {
        let state = &self.bots;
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
            (Page::Team, tr!("星使  {0}", state.count()), Action::Home),
            (Page::Inbox, tr!("待处理  {0}", needs), Action::Inbox),
            (
                Page::Crew,
                tr!("群组  {0}", state.data.crews.len()),
                Action::Crew,
            ),
            (
                Page::Schedule,
                tr!("自动化  {0}", state.data.plans.len()),
                Action::Schedule,
            ),
            (
                Page::History,
                "运行记录".ui_text().to_string(),
                Action::History,
            ),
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
                        Role::Body,
                    )),
            );
        }
        nav
    }

    fn bots_header(&self, cx: &Cx) -> Div {
        let state = &self.bots;
        let running = state.data.jobs.iter().filter(|j| j.active()).count();
        row()
            .px(px(20.))
            .h(px(56.))
            .gap(px(10.))
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .child(icon("bots", GOLD, 20.))
            .child(label("Star Bots", MAIN, Role::Page))
            .child(label("常驻星使", SUB, Role::Hint))
            .child(grow())
            .child(dot(if running > 0 { GREEN } else { MUTED }))
            .child(label(tr!("{0} 活跃", running), SUB, Role::Badge))
            .child(self.glyph("bots-refresh", "reload", Act::Bots(Action::Refresh), cx))
            .child(self.bot_main("bots-add", Action::New, "＋ 新建星使", cx))
    }

    pub(super) fn bots_view(&mut self, cx: &mut Cx) -> AnyElement {
        let state = &self.bots;
        let needs = state.needs();
        let mut root = col()
            .relative()
            .size_full()
            .min_h_0()
            .bg(rgb(CANVAS))
            .child(self.bots_header(cx))
            .child(self.bots_nav(needs, cx));
        if let Some((message, ink)) = &state.notice {
            root = root.child(
                row()
                    .flex_shrink_0()
                    .bg(rgb(0x152232))
                    .px(px(18.))
                    .py(px(6.))
                    .gap(px(8.))
                    .child(icon("info", *ink, 14.))
                    .child(deck_text(message.clone(), *ink).flex_1())
                    .child(self.glyph("bots-dismiss", "x", Act::Bots(Action::Dismiss), cx)),
            );
        }
        let body = col()
            .id(("bot-page", state.page as usize))
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .px(px(20.))
            .py(px(18.))
            .gap(px(12.));
        let body = match state.page {
            Page::Team => self.bots_team(body, needs, cx),
            Page::Crew => self.bots_crews(body, cx),
            Page::Schedule => self.bots_schedules(body, cx),
            Page::Inbox | Page::History => self.bots_jobs(body, needs, cx),
        };
        root = root.child(body);
        if let Some(change) = &state.pending {
            root = root.child(self.bot_confirm(change, cx));
        }
        root.into_any_element()
    }
}
