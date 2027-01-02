//! Native bot deck. The scheduler owns bot mutations. The UI keeps snapshots,
//! edit drafts and a background inventory for the selected assistant.
use super::*;
use crate::bots::{Bot, Change, Data, Document, Event, Plan, Record, Request, schedule};
use crate::extensions::themes::{self, NAV_ACCENT};
use deck::button_height;
pub(super) use editor::{Edit, Picker};
use templates::{TEMPLATES, Template};

mod automation;
mod board;
mod commands;
mod confirm;
mod crew;
mod editor;
mod jobs;
mod project;
mod team;
mod templates;
mod tools;

#[cfg(test)]
mod tests;

fn document_label(doc: Document) -> SharedString {
    match doc {
        Document::Soul => "角色设定",
        Document::Memory => "长期记忆",
    }
    .ui_text()
}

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
        "已解散群组，保留成员和执行记录",
        "已移除自动化",
        "助手已启用",
        "助手已暂停，已分配的任务继续运行",
        "已归档，保留角色与记忆文件和执行记录",
        "自动化已启用",
        "自动化已暂停",
        "离线期间已错过，不补发",
        "正在分配",
        "已保存助手配置",
        "已移至队首",
        "已取消任务",
    ];
    if let Some(key) = fixed.into_iter().find(|&key| key == text) {
        return key.ui_text().to_string();
    }
    if let Some(bot) = text.strip_prefix("已分配给 @") {
        return tr!("已分配给 @{0}", bot);
    }
    if let Some(id) = text.strip_prefix("待分配 · #") {
        return format!("{} · #{id}", "待分配".ui_text());
    }
    if let Some(id) = text.strip_prefix("已重新分配 · #") {
        return tr!("已重新分配 · #{0}", id);
    }
    if let Some(bot) = text.strip_prefix("已创建 @") {
        return tr!("已创建 @{0}", bot);
    }
    if let Some(name) = text.strip_prefix("已创建助手群组 · ") {
        return tr!("已创建助手群组 · {0}", name);
    }
    if let Some(doc) = text
        .strip_prefix("已更新 ")
        .and_then(|s| s.strip_suffix("，下次分配任务时生效"))
        .and_then(|name| {
            [Document::Soul, Document::Memory]
                .into_iter()
                .find(|doc| doc.name() == name)
        })
    {
        return tr!("已更新 {0}，下次分配任务时生效", document_label(doc));
    }
    if let Some(ids) = text.strip_prefix("已分配任务 ") {
        return tr!("已分配任务 {0}", ids);
    }
    if let Some(session) = text.strip_prefix("回复已提交至会话 #") {
        return tr!("回复已提交至会话 #{0}", session);
    }
    if let Some((id, title)) = text
        .strip_prefix("已启用自动化 #")
        .and_then(|s| s.split_once(" · "))
    {
        return tr!("已启用自动化 #{0} · {1}", id, schedule_title(title));
    }
    if let Some(reason) = text.strip_prefix("跳过 · ") {
        return tr!("跳过 · {0}", editor::message(reason));
    }
    if let Some(reason) = text.strip_prefix("规则已停用 · ") {
        return tr!("规则已停用 · {0}", editor::message(reason));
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
    board: board::Filters,
    queue: Option<i64>,
    project_scroll: ScrollHandle,
    current_thread: Cell<Option<i64>>,
    job_index: HashMap<PathBuf, Vec<usize>>,
    latest_jobs: HashMap<i64, usize>,
    pending_count: usize,

    assigned_root: Option<PathBuf>,
    executing: HashMap<i64, usize>,
    queued: HashMap<i64, usize>,
    counts: HashMap<PathBuf, usize>,
    page: Page,
    creator: editor::Creator,
    templates_open: bool,
    team_scroll: ScrollHandle,
    recent: Option<i64>,
    stopped: Option<String>,
    members: HashSet<i64>,
    target: Option<i64>,
    rule: String,
    filter: String,
    pending: Option<Change>,
    tools: Option<tools::Panel>,
    notice: Option<(String, u32)>,
    unsaved: std::collections::HashMap<(i64, Document), String>,
    expanded: HashSet<i64>,
    expanded_jobs: HashSet<i64>,
}

impl State {
    pub(super) fn assistants(&self) -> impl Iterator<Item = &Bot> {
        self.data.bots.iter().filter(|b| !b.is_project())
    }

    pub(super) fn project_bot(&self, root: &Path) -> Option<&Bot> {
        self.data.project(root)
    }

    pub(super) fn queue_len(&self, id: i64) -> usize {
        self.queued.get(&id).copied().unwrap_or(0)
    }

    pub(super) fn busy(&self, id: i64) -> bool {
        self.executing.contains_key(&id)
    }

    pub(super) fn task_count(&self, root: &Path) -> usize {
        self.counts.get(root).copied().unwrap_or(0)
    }

    // Sidebar and cards share indices built once per scheduler snapshot.
    fn project_jobs<'a>(&'a self, root: &Path) -> impl Iterator<Item = &'a Record> {
        self.job_index
            .get(root)
            .into_iter()
            .flatten()
            .map(|&i| &self.data.jobs[i])
    }

    fn receive(&mut self, data: Box<Data>, workspace: &spaces::State) {
        self.job_index.clear();
        self.latest_jobs.clear();
        self.pending_count = 0;
        self.executing.clear();
        self.queued.clear();
        self.counts.clear();
        let project_bots: HashSet<_> = data
            .bots
            .iter()
            .filter(|b| b.is_project())
            .map(|b| b.id)
            .collect();
        for (index, j) in data.jobs.iter().enumerate() {
            let root = workspace.project_root(&j.root);
            self.job_index
                .entry(root.to_owned())
                .or_default()
                .push(index);
            self.latest_jobs.entry(j.bot).or_insert(index);
            if !j.active() {
                continue;
            }
            self.pending_count += usize::from(j.waiting());
            if !project_bots.contains(&j.bot) {
                *self.counts.entry(root.to_owned()).or_default() += 1;
            }
            if j.executing() {
                self.executing.insert(j.bot, index);
            } else if j.state == "queued" {
                *self.queued.entry(j.bot).or_default() += 1;
            }
        }

        self.expanded_jobs
            .retain(|id| data.jobs.iter().any(|j| j.id == *id));
        self.data = data;
    }

    pub(super) fn jump_bots(&self) -> Vec<(String, Act)> {
        self.assistants()
            .map(|b| {
                (
                    format!("@{}  ·  {}", b.name, b.agent),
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
        self.pending_count
    }

    pub(super) fn count(&self) -> usize {
        self.assistants().count()
    }

    fn active_job(&self, bot: i64) -> Option<&Record> {
        self.executing
            .get(&bot)
            .and_then(|i| self.data.jobs.get(*i))
    }

    fn target(&self) -> Option<&Bot> {
        self.target
            .and_then(|id| self.data.bot(id))
            .filter(|b| !b.is_project())
            .or_else(|| self.assistants().next())
    }

    fn selected_rule(&self) -> &str {
        if self.rule.is_empty() {
            self.target()
                .and_then(template_for)
                .map_or(schedule::PRESETS[2].2, |t| t.rule)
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
    Template(usize),
    ToggleTemplates,
    Edit(Edit),
    Create,
    Run(i64),
    Queue(i64),
    Configure(i64),
    Message(i64),
    NewTask(String),
    ImportIssue(String),
    Search,
    TaskFilter(usize),
    TaskBot(Option<i64>),
    TaskSource(Option<String>),
    ClearFilters,
    SelectRoot(PathBuf),
    ShowMore,
    SelectTask(i64),
    Tools(i64),
    ToolFolder(tools::Folder),
    AddTool,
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
    ExpandJob(i64),
}

fn card() -> Div {
    deck::card().flex_shrink_0()
}

fn title(s: impl UiText) -> Div {
    deck_title(s).min_w_0().whitespace_normal()
}

fn pill(t: impl Into<SharedString>, ink: u32) -> Div {
    label(t, ink, Role::Badge)
        .bg(tint(ink, 0.1))
        .flex_none()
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
        "approval" | "waiting" | "unassigned" | "blocked" => GOLD,
        "done" => GREEN,
        "failed" => RED,
        "running" | "launching" | "planning" => BLUE,
        "queued" => NAV_ACCENT,
        _ => MUTED,
    }
}

fn tint(ink: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(ink)).opacity(alpha)
}

fn template_for(bot: &Bot) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.handle == bot.template)
}

impl Workspace {
    fn bot_btn(
        &self,
        id: impl Into<ElementId>,
        act: Action,
        text: impl Into<SharedString>,
        ink: u32,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.page_secondary(id, Act::Bots(act), cx)
            .child(label(text, ink, Role::Body))
    }

    fn bot_main(
        &self,
        id: impl Into<ElementId>,
        act: Action,
        text: impl Into<SharedString>,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.page_primary(id, Act::Bots(act), cx)
            .child(label(text, CANVAS, Role::Emphasis))
    }

    fn bots_nav(&self, needs: usize, width: f32, cx: &Cx) -> Stateful<Div> {
        let state = &self.bots;
        let compact = deck::compact_tabs(width);
        let mut nav = deck::tabs("bots-nav", width);
        for (i, (page, glyph, text, count, action)) in [
            (
                Page::Team,
                "bots",
                "我的助手",
                Some(state.count()),
                Action::Home,
            ),
            (Page::Inbox, "bell", "待办请求", Some(needs), Action::Inbox),
            (
                Page::Crew,
                "grid",
                "助手群组",
                Some(state.data.crews.len()),
                Action::Crew,
            ),
            (
                Page::Schedule,
                "clock",
                "自动化",
                Some(state.data.plans.len()),
                Action::Schedule,
            ),
            (Page::History, "activity", "执行记录", None, Action::History),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = page == state.page;
            let ink = if selected { NAV_ACCENT } else { SUB };
            let attention = page == Page::Inbox && needs > 0;
            let button = self
                .page_tab(("bots-tab", i), Act::Bots(action), selected, cx)
                .debug_selector(move || format!("bots-tab-{i}"))
                .when(!compact, |d| d.child(icon(glyph, ink, 15.)))
                .child(deck::tab_label(text, selected))
                .when_some(
                    count.filter(|&n| n > 0 && (!compact || attention)),
                    |d, n| {
                        let color = if attention { GOLD } else { ink };
                        d.child(
                            label(n.to_string(), color, Role::Badge)
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(5.))
                                .bg(tint(color, 0.12)),
                        )
                    },
                );
            nav = nav.child(button);
        }
        nav
    }

    fn bots_header(&self, width: f32, cx: &Cx) -> Div {
        let running = self
            .bots
            .assistants()
            .filter(|b| self.bots.busy(b.id))
            .count();
        deck::header(
            "bots",
            "助手",
            "工作区内的项目可共享助手。每位助手逐一执行任务。",
        )
        .when(
            running > 0 && px(width) > Role::Body.width_for(72) + px(100.),
            |d| {
                d.child(row().gap(px(6.)).child(dot(GREEN)).child(label(
                    tr!("{0} 活跃", running),
                    SUB,
                    Role::Hint,
                )))
            },
        )
        .child(self.page_refresh("bots-refresh", Act::Bots(Action::Refresh), cx))
        .child(
            self.page_primary("bots-add", Act::Bots(Action::New), cx)
                .debug_selector(|| "bots-add".into())
                .h(button_height() + px(4.))
                .child(icon("plus", CANVAS, 16.))
                .child(label("新建助手", CANVAS, Role::Emphasis)),
        )
    }

    pub(super) fn bots_view(&self, width: f32, cx: &Cx) -> AnyElement {
        let state = &self.bots;
        let needs = state.needs();
        let mut root = deck::page()
            .child(self.bots_header(width, cx))
            .child(self.bots_nav(needs, width, cx));
        let mut body = deck::body(("bot-page", state.page as usize));
        if matches!(state.page, Page::Team | Page::Crew | Page::Schedule)
            && self.bots.data.bots.iter().any(Bot::is_project)
        {
            let assigned = self.assignment_root();
            let value = assigned.as_deref().map_or_else(
                || "选择项目".ui_text().to_string(),
                |root| self.workspace.project_name(root),
            );
            body = body.child(
                row()
                    .flex_none()
                    .gap(px(8.))
                    .child(label("任务所属项目", SUB, Role::Hint))
                    .child(
                        self.dropdown_button(
                            "bot-target-project",
                            dropdown::Kind::Bot(Picker::Project),
                            cx,
                        )
                        .max_w(relative(0.7))
                        .child(icon("folder", MUTED, 15.))
                        .child(label(value, MAIN, Role::Body).min_w_0().truncate())
                        .child(icon("down", SUB, 14.)),
                    ),
            );
        }
        root = self.bot_notices(root, cx);
        let body = match state.page {
            Page::Team => self.bots_team(body, needs, width - 2. * deck::INSET, cx),
            Page::Crew => self.bots_crews(body, cx),
            Page::Schedule => self.bots_schedules(body, cx),
            Page::Inbox | Page::History => self.bots_jobs(body, needs, cx),
        };
        root = root.child(if state.page == Page::Team {
            scrollbars::tracked_page_viewport(body, &state.team_scroll, cx)
        } else {
            scrollbars::page_viewport(body, cx)
        });
        self.bot_overlays(root, cx)
    }

    fn assignment_root(&self) -> Option<PathBuf> {
        if self.deck == Some(Deck::Bots)
            && let Some(root) = &self.bots.assigned_root
            && self.bots.project_bot(root).is_some()
        {
            return Some(root.clone());
        }
        self.project_root()
    }

    fn bot_profile_name(&self, bot: &Bot) -> String {
        if bot.host.is_some() {
            "环境默认账号".ui_text().to_string()
        } else {
            self.profile_label(bot.profile)
        }
    }

    fn bot_host_name(&self, host: Option<i64>) -> String {
        let Some(id) = host else {
            return "本机".ui_text().to_string();
        };
        self.hosts
            .configs()
            .iter()
            .find(|c| c.id == id)
            .map_or_else(|| "已移除环境".ui_text().to_string(), |c| c.name.clone())
    }

    fn bot_notices(&self, mut root: Div, cx: &Cx) -> Div {
        if let Some((message, ink)) = &self.bots.notice {
            root = root.child(
                row()
                    .flex_none()
                    .bg(tint(*ink, 0.08))
                    .px(px(24.))
                    .py(px(6.))
                    .gap(px(8.))
                    .child(icon(
                        if *ink == GREEN { "check" } else { "info" },
                        *ink,
                        15.,
                    ))
                    .child(deck_text(message.clone(), *ink).min_w_0().flex_1())
                    .child(self.nav_glyph("bots-dismiss", "x", Act::Bots(Action::Dismiss), cx)),
            );
        }
        root
    }

    fn bot_overlays(&self, mut root: Div, cx: &Cx) -> AnyElement {
        let state = &self.bots;
        if let Some(change) = &state.pending {
            root = root.child(self.bot_confirm(change, cx));
        } else if let Some(panel) = &state.tools
            && let Some(bot) = state.data.bot(panel.id)
        {
            root = root.child(self.bot_tools(bot, panel, cx));
        }
        root.into_any_element()
    }
}
