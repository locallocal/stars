//! Native bot deck. The scheduler owns bot mutations. The UI keeps snapshots,
//! edit drafts and a background inventory for the selected assistant.
use super::*;
use crate::bots::{Avatar, Bot, Change, Data, Document, Event, Record, Request, schedule};
use crate::extensions::themes::{self, NAV_ACCENT};
use deck::button_height;
pub(super) use editor::{Edit, Picker};
pub(super) use project::ProjectDraft;
use templates::TEMPLATES;

mod avatar;
mod board;
mod commands;
mod confirm;
mod editor;
mod home;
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
        "已调整队列顺序",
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

#[derive(Default)]
struct BotQueue {
    // Indices into Data::jobs, in display order. Running or waiting work comes first.
    active: Vec<usize>,
    queued: usize,
}

#[derive(Default)]
pub(super) struct State {
    data: Box<Data>,
    board: board::Filters,
    detail: Option<i64>,
    avatars: avatar::State,
    queues: HashMap<i64, BotQueue>,
    queue_more: usize,
    project_scroll: ScrollHandle,
    conversation: project::Conversation,
    job_index: HashMap<PathBuf, Vec<usize>>,
    latest_jobs: HashMap<i64, usize>,
    creator: editor::Creator,
    team_scroll: ScrollHandle,
    recent: Option<i64>,
    stopped: Option<String>,
    pending: Option<Change>,
    tools: Option<tools::Panel>,
    notice: Option<(String, u32)>,
    unsaved: std::collections::HashMap<(i64, Document), String>,
    expanded_jobs: HashSet<i64>,
}

impl State {
    pub(super) fn assistants(&self) -> impl Iterator<Item = &Bot> {
        self.data.bots.iter().filter(|b| !b.is_project())
    }

    // The sidebar previews the same order as the full list, including a new assistant.
    pub(super) fn listed_assistants(&self) -> impl Iterator<Item = &Bot> {
        let recent = self
            .recent
            .and_then(|id| self.data.bot(id))
            .filter(|b| !b.is_project());
        recent
            .into_iter()
            .chain(self.assistants().filter(|b| Some(b.id) != self.recent))
    }

    pub(super) fn project_bot(&self, root: &Path) -> Option<&Bot> {
        self.data.project(root)
    }

    pub(super) fn queue_len(&self, id: i64) -> usize {
        self.queues.get(&id).map_or(0, |q| q.queued)
    }

    pub(super) fn busy(&self, id: i64) -> bool {
        self.active_job(id).is_some()
    }

    // Sidebar and cards share indices built once per scheduler snapshot.
    pub(super) fn project_jobs<'a>(&'a self, root: &Path) -> impl Iterator<Item = &'a Record> {
        self.job_index
            .get(root)
            .into_iter()
            .flatten()
            .map(|&i| &self.data.jobs[i])
    }

    fn receive(&mut self, data: Box<Data>) {
        self.job_index.clear();
        self.latest_jobs.clear();
        self.queues.clear();
        for (index, j) in data.jobs.iter().enumerate() {
            self.job_index
                .entry(j.root.clone())
                .or_default()
                .push(index);
            self.latest_jobs.entry(j.bot).or_insert(index);
            if j.bot != 0 && j.active() {
                let queue = self.queues.entry(j.bot).or_default();
                queue.active.push(index);
                queue.queued += usize::from(j.state == "queued");
            }
        }

        for queue in self.queues.values_mut() {
            queue.active.sort_by_key(|&index| {
                let j = &data.jobs[index];
                (!j.executing(), j.state != "queued", j.position)
            });
        }
        if self
            .detail
            .is_some_and(|id| data.bot(id).is_none_or(Bot::is_project))
        {
            self.close_detail();
        }
        self.avatars.sync(&data.bots);
        self.expanded_jobs
            .retain(|id| data.jobs.iter().any(|j| j.id == *id));
        self.data = data;
    }

    pub(super) fn jump_bots(&self) -> Vec<(String, Act)> {
        self.assistants()
            .map(|b| {
                (
                    format!("@{}  ·  {}", b.name, b.agent),
                    Act::Bots(Action::Detail(b.id)),
                )
            })
            .collect()
    }

    pub(super) fn detail_id(&self) -> Option<i64> {
        self.detail
    }

    pub(super) fn close_detail(&mut self) {
        self.detail = None;
        self.queue_more = 0;
        self.avatars.dismiss();
        self.tools = None;
        self.pending = None;
    }

    pub(super) fn count(&self) -> usize {
        self.assistants().count()
    }

    fn first_job(&self, bot: i64) -> Option<&Record> {
        let index = *self.queues.get(&bot)?.active.first()?;
        self.data.jobs.get(index)
    }

    fn active_job(&self, bot: i64) -> Option<&Record> {
        self.first_job(bot).filter(|j| j.executing())
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Home,
    Detail(i64),
    Avatar(avatar::Action),
    Refresh,
    Dismiss,
    New,
    Edit(Edit),
    Create,
    Run(i64),
    Configure(i64),
    Message(i64),
    Chat(project::Chat),
    CiteTask(i64),
    NewTask(String),
    Search,
    TaskFilter(board::View),
    ToggleTaskFilters,
    TaskBot(Option<i64>),
    TaskSource(Option<String>),
    ClearFilters,
    ShowMore,
    SelectTask(i64),
    CloseTask,
    Tools(i64),
    ToolFolder(tools::Folder),
    AddTool,
    Read(i64, Document),
    Write(i64, Document, String),
    Reply(i64),
    Apply(Change),
    Ask(Change),
    Confirm,
    Cancel,
    Copy(String),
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

    pub(super) fn bots_view(&self, layout: deck::PageLayout, cx: &Cx) -> AnyElement {
        let state = &self.bots;
        let (header, content) = if let Some(bot) = state.detail.and_then(|id| state.data.bot(id)) {
            let header = deck::header(
                layout,
                "bots",
                "助手详情",
                "管理助手的运行配置、角色和任务。",
            )
            .when(bot.enabled, |d| {
                d.child(
                    self.bot_main("bot-run", Action::Run(bot.id), "分配任务", cx)
                        .debug_selector(|| "bot-run".into()),
                )
            });
            let body = self.assistant_detail(bot, layout, cx);
            (header, scrollbars::page_viewport(body, cx))
        } else {
            let header = deck::header(
                layout,
                "bots",
                "助手",
                "工作区内的项目可共享助手。每位助手逐一执行任务。",
            )
            .child(
                self.page_primary("bots-add", Act::Bots(Action::New), cx)
                    .debug_selector(|| "bots-add".into())
                    .h(button_height() + px(4.))
                    .child(icon("plus", CANVAS, 16.))
                    .child(label("新建助手", CANVAS, Role::Emphasis)),
            );
            let body = self.assistant_list(layout, cx);
            (
                header,
                scrollbars::tracked_page_viewport(body, &state.team_scroll, cx),
            )
        };
        let page = deck::page().child(header.border_color(rgb(BORDER)));
        self.bot_overlays(self.bot_notices(page, layout, cx).child(content), cx)
    }

    pub(super) fn bot_profile_name(&self, bot: &Bot) -> String {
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

    fn bot_notices(&self, mut root: Div, layout: deck::PageLayout, cx: &Cx) -> Div {
        if let Some((message, ink)) = &self.bots.notice {
            root = root.child(
                row()
                    .flex_none()
                    .bg(tint(*ink, 0.08))
                    .px(px(layout.inset))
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
        } else if let Some(panel) = self.avatar_picker(cx) {
            root = root.child(panel);
        }
        root.into_any_element()
    }
}
