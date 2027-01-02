//! Project task board. The scheduler owns task state; selections and filters
//! only hold IDs and can never change an assignment without a confirmation.
use super::*;

mod drag;

const LANES: [(&str, u32); 4] = [
    ("待分配", MUTED),
    ("排队中", GOLD),
    ("运行中", BLUE),
    ("已完成", GREEN),
];
const CHUNK: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ui) enum View {
    #[default]
    Board,
    Attention,
    Failed,
    Cancelled,
}

#[derive(Default)]
pub(super) struct Filters {
    pub(super) tab: View,
    pub(super) bot: Option<i64>,
    pub(super) source: Option<String>,
    pub(super) query: String,
    pub(super) selected: Option<i64>,
    pub(super) extended: bool,
    pub(super) more: usize,
}

fn lane_index(job: &Record) -> Option<usize> {
    match job.state.as_str() {
        "unassigned" => Some(0),
        "queued" | "blocked" => Some(1),
        "running" | "launching" | "waiting" | "approval" | "planning" => Some(2),
        "done" => Some(3),
        _ => None,
    }
}

fn failed(job: &Record) -> bool {
    matches!(job.state.as_str(), "failed" | "interrupted" | "closed")
}

impl View {
    fn includes(self, job: &Record) -> bool {
        match self {
            Self::Attention => job.waiting() || failed(job),
            Self::Failed => failed(job),
            Self::Cancelled => job.state == "cancelled",
            Self::Board => lane_index(job).is_some(),
        }
    }
}

impl Filters {
    pub(super) fn reset_view(&mut self) {
        self.selected = None;
        self.more = 0;
    }

    fn matches(&self, j: &Record) -> bool {
        self.bot.is_none_or(|id| j.bot == id)
            && self.source.as_ref().is_none_or(|s| j.source == *s)
            && (self.query.is_empty()
                || j.goal.contains(&self.query)
                || j.detail.contains(&self.query)
                || j.name.contains(&self.query)
                || j.id.to_string() == self.query.trim_start_matches('#'))
    }
}

impl Workspace {
    pub(super) fn task_choices(&self, kind: Picker) -> Vec<dropdown::Choice> {
        let mut choices = Vec::new();
        let mut add = |text, active, action| {
            choices.push(dropdown::Choice::new(text, active, Act::Bots(action)))
        };
        let filter = &self.bots.board;
        match kind {
            Picker::TaskBot => {
                add(
                    "全部助手".ui_text().to_string(),
                    filter.bot.is_none(),
                    Action::TaskBot(None),
                );
                for bot in self.bots.assistants() {
                    add(
                        format!("@{}", bot.name),
                        filter.bot == Some(bot.id),
                        Action::TaskBot(Some(bot.id)),
                    );
                }
            }
            Picker::TaskSource => {
                add(
                    "全部来源".ui_text().to_string(),
                    filter.source.is_none(),
                    Action::TaskSource(None),
                );
                if let Some(root) = self.root() {
                    let mut seen = HashSet::new();
                    for j in self.bots.project_tasks(&root) {
                        if seen.insert(&j.source) {
                            add(
                                jobs::source_label(&j.source),
                                filter.source.as_ref() == Some(&j.source),
                                Action::TaskSource(Some(j.source.clone())),
                            );
                        }
                    }
                }
            }
            Picker::TaskActions(id) => {
                let Some(job) = self.bots.data.jobs.iter().find(|j| j.id == id) else {
                    return choices;
                };
                add(
                    "查看详情".ui_text().to_string(),
                    false,
                    Action::SelectTask(id),
                );
                add(
                    "引用任务".ui_text().to_string(),
                    false,
                    Action::CiteTask(id),
                );
                if job.state == "queued" && job.position > 1 {
                    add(
                        "移至队首".ui_text().to_string(),
                        false,
                        Action::Apply(Change::Prioritize(id)),
                    );
                }
                if job.active() {
                    add(
                        "取消任务".ui_text().to_string(),
                        false,
                        Action::Ask(Change::Cancel(id)),
                    );
                }
            }
            Picker::Assign(id) => {
                let Some(job) = self.bots.data.jobs.iter().find(|j| j.id == id) else {
                    return choices;
                };
                for bot in self
                    .bots
                    .assistants()
                    .filter(|b| b.enabled && b.id != job.bot)
                {
                    let action = Action::Ask(Change::Assign(id, bot.id));
                    let label = format!("@{}  ·  {}", bot.name, self.bot_host_name(bot.host));
                    let mut choice = dropdown::Choice::new(label, false, Act::Bots(action));
                    choice.status = Some(if self.bots.busy(bot.id) {
                        ("运行中", BLUE, format!("+{}", self.bots.queue_len(bot.id)))
                    } else {
                        ("就绪", GREEN, String::new())
                    });
                    choices.push(choice);
                }
                choices.push(dropdown::Choice::new(
                    "新建助手".ui_text().to_string(),
                    false,
                    Act::Bots(Action::New),
                ));
            }
            _ => (),
        }
        choices
    }

    fn board_toolbar(&self, width: f32, count: usize, pending: usize, cx: &Cx) -> Div {
        let f = &self.bots.board;
        let compact = px(width) < Role::Body.width_for(72) + px(120.);
        let bot = f.bot.and_then(|id| self.bots.data.bot(id)).map_or_else(
            || "全部助手".ui_text().to_string(),
            |b| format!("@{}", b.name),
        );
        let attention = f.tab == View::Attention;
        let urgency = if pending > 0 || attention { GOLD } else { SUB };
        let searching = !f.query.is_empty();
        let search_hint = if searching {
            format!("{} · {}", "搜索任务".ui_text(), cut(&f.query, 30)).into()
        } else {
            "搜索任务".ui_text()
        };
        let selected =
            f.extended || f.source.is_some() || matches!(f.tab, View::Failed | View::Cancelled);
        row()
            .flex_none()
            .gap(px(8.))
            .flex_wrap()
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("grid", MAIN, 18.))
                    .child(label("任务看板", MAIN, Role::Heading))
                    .child(tag(count.to_string())),
            )
            .child(grow())
            .child(
                self.page_secondary(
                    "needs-attention",
                    Act::Bots(Action::TaskFilter(if attention {
                        View::Board
                    } else {
                        View::Attention
                    })),
                    cx,
                )
                .debug_selector(|| "task-filter-3".into())
                .border_color(tint(urgency, if attention { 0.9 } else { 0.35 }))
                .when(attention, |d| d.bg(tint(urgency, 0.11)))
                .child(dot(urgency))
                .when(!compact, |b| {
                    b.child(label("待处理", urgency, Role::Emphasis))
                })
                .child(label(pending.to_string(), urgency, Role::Number))
                .tooltip(layout::hint("待处理".ui_text(), None)),
            )
            .child(
                self.dropdown_button("task-bot", dropdown::Kind::Bot(Picker::TaskBot), cx)
                    .debug_selector(|| "task-bot".into())
                    .max_w(px(if compact { 118. } else { 210. }))
                    .when(compact && f.bot.is_none(), |b| {
                        b.child(icon("bots", SUB, 15.))
                    })
                    .when(!compact || f.bot.is_some(), |b| {
                        b.child(label(bot.clone(), MAIN, Role::Body).min_w_0().truncate())
                    })
                    .child(icon("down", SUB, 13.))
                    .tooltip(layout::hint(bot.into(), None)),
            )
            .child(
                self.page_secondary("task-filters", Act::Bots(Action::ToggleTaskFilters), cx)
                    .debug_selector(|| "task-filters".into())
                    .child(icon(
                        "settings",
                        if selected { NAV_ACCENT } else { SUB },
                        16.,
                    ))
                    .when(selected, |d| d.border_color(tint(NAV_ACCENT, 0.65)))
                    .tooltip(layout::hint("筛选任务".ui_text(), None)),
            )
            .child(
                self.page_secondary("task-search", Act::Bots(Action::Search), cx)
                    .debug_selector(|| "task-search".into())
                    .max_w(px(165.))
                    .child(icon(
                        "search",
                        if searching { NAV_ACCENT } else { SUB },
                        16.,
                    ))
                    .when(searching, |d| {
                        d.border_color(tint(NAV_ACCENT, 0.65)).when(!compact, |d| {
                            d.child(
                                label(cut(&f.query, 24), MAIN, Role::Body)
                                    .min_w_0()
                                    .truncate(),
                            )
                        })
                    })
                    .tooltip(layout::hint(search_hint, None)),
            )
            .when(searching, |bar| {
                bar.child(
                    self.nav_glyph("clear-task-search", "x", Act::Bots(Action::ClearSearch), cx)
                        .debug_selector(|| "clear-task-search".into())
                        .tooltip(layout::hint("清除".ui_text(), None)),
                )
            })
            .child(
                self.page_secondary("add-task", Act::Bots(Action::NewTask(String::new())), cx)
                    .debug_selector(|| "add-task".into())
                    .child(icon("plus", MAIN, 15.))
                    .when(!compact, |d| {
                        d.child(label("新建任务", MAIN, Role::Emphasis))
                    })
                    .tooltip(layout::hint("新建任务".ui_text(), None)),
            )
    }

    fn board_filters(&self, failures: usize, cancelled: usize, cx: &Cx) -> Div {
        let f = &self.bots.board;
        let source = f
            .source
            .as_deref()
            .map_or_else(|| "全部来源".ui_text().to_string(), jobs::source_label);
        let mut bar = row().gap(px(7.)).flex_none().flex_wrap().child(
            self.dropdown_button("task-source", dropdown::Kind::Bot(Picker::TaskSource), cx)
                .debug_selector(|| "task-source".into())
                .max_w(relative(0.4))
                .child(label(source, MAIN, Role::Body).min_w_0().truncate())
                .child(icon("down", SUB, 13.)),
        );
        for (tab, key, name, count) in [
            (View::Failed, "task-filter-5", "失败", failures),
            (View::Cancelled, "task-filter-6", "已取消", cancelled),
        ] {
            let on = f.tab == tab;
            bar = bar.child(
                self.page_secondary(
                    key,
                    Act::Bots(Action::TaskFilter(if on { View::Board } else { tab })),
                    cx,
                )
                .debug_selector(move || key.into())
                .child(label(
                    format!("{}  {count}", name.ui_text()),
                    if on { NAV_ACCENT } else { SUB },
                    Role::Body,
                ))
                .when(on, |d| d.border_color(tint(NAV_ACCENT, 0.65))),
            );
        }
        bar.child(
            self.nav_glyph(
                "clear-task-filter",
                "x",
                Act::Bots(Action::ClearFilters),
                cx,
            )
            .tooltip(layout::hint("清除筛选".ui_text(), None)),
        )
    }

    fn task_tile(&self, job: &Record, horizontal: bool, cx: &Cx) -> Stateful<Div> {
        let id = job.id;
        let key = id as usize;
        let headline = cut(job.goal.lines().next().unwrap_or(""), 128);
        let mut meta = row()
            .gap(px(6.))
            .min_w_0()
            .w_full()
            .h(Role::Hint.line_height() + px(7.));
        let bot = self.bots.data.bot(job.bot);
        if let Some(bot) = bot {
            meta = meta.child(self.bot_avatar(bot, 18.));
        } else {
            meta = meta.child(icon("profile", MUTED, 15.));
        }
        meta = meta.child(fitted_label(jobs::assignee(job), SUB, Role::Hint));
        meta = match job.state.as_str() {
            "unassigned" => meta.child(
                label(jobs::source_label(&job.source), NAV_ACCENT, Role::Badge)
                    .max_w(relative(0.48))
                    .truncate(),
            ),
            "queued" => meta.child(label(format!("#{}", job.position), SUB, Role::Number)),
            "done" => meta.child(icon("check-circle", GREEN, 17.)),
            "running" => {
                let elapsed = chrono::Utc::now()
                    .timestamp()
                    .saturating_sub(job.started)
                    .max(0);
                let time = if elapsed < 3600 {
                    format!("{:02}:{:02}", elapsed / 60, elapsed % 60)
                } else {
                    format!(
                        "{}:{:02}:{:02}",
                        elapsed / 3600,
                        elapsed / 60 % 60,
                        elapsed % 60
                    )
                };
                meta.child(self.task_activity(job.id, bot.map_or("", |b| b.agent.as_str())))
                    .child(label(time, BLUE, Role::Number))
            }
            _ => meta.child(
                pill(jobs::status(job), tone(job))
                    .max_w(relative(0.54))
                    .truncate(),
            ),
        };
        let tile = col()
            .id(("task-job", key))
            .debug_selector(move || format!("task-job-{id}"))
            .relative()
            .min_w_0()
            .w_full()
            .flex_none()
            .py(px(10.))
            .px(px(12.))
            .gap(px(8.))
            .rounded(px(10.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(BORDER))
            .hover(|d| d.border_color(tint(NAV_ACCENT, 0.58)).bg(rgb(RAISED)))
            .cursor_pointer()
            .on_click(cx.listener(move |w, _, window, cx| {
                cx.stop_propagation();
                w.apply(Act::Bots(Action::SelectTask(id)), window, cx);
            }))
            .child(
                row()
                    .justify_between()
                    .child(label(format!("#{id}"), SUB, Role::Number))
                    .child(
                        self.dropdown_button(
                            ("task-options", key),
                            dropdown::Kind::Bot(Picker::TaskActions(id)),
                            cx,
                        )
                        .debug_selector(move || format!("task-options-{id}"))
                        .size(px(20.))
                        .px_0()
                        .justify_center()
                        .border_0()
                        .bg(transparent_black())
                        .child(icon("ellipsis", SUB, 16.)),
                    ),
            )
            .child(
                row().w_full().child(
                    fitted_label(headline.clone(), MAIN, Role::Emphasis)
                        .debug_selector(move || format!("task-title-{id}")),
                ),
            )
            .child(meta);
        self.draggable_tile(tile, job, headline, horizontal, cx)
    }

    fn kanban_rows(&self, width: f32, groups: &[Vec<&Record>; 4], cx: &Cx) -> Div {
        let f = &self.bots.board;
        let heading = Role::Body.width_for(11) + px(42.);
        let gap = px(12.);
        let min_card = Role::Body.width_for(18) + px(33.);
        let columns = ((px(width) - heading) / (min_card + gap)).floor().max(1.) as u16;
        let mut board = col().flex_none().min_w_0().gap(px(14.));
        for (index, (name, color)) in LANES.iter().enumerate() {
            let jobs = &groups[index];
            let mut lane = div()
                .flex()
                .flex_row()
                .items_start()
                .id(("lane", index))
                .debug_selector(move || format!("task-row-{index}"))
                .flex_none()
                .min_w_0()
                .gap(gap)
                .child(
                    row()
                        .w(heading)
                        .flex_none()
                        .gap(px(8.))
                        .px(px(6.))
                        .py(px(10.))
                        .child(dot(*color).size(px(10.)))
                        .child(
                            label(*name, MAIN, Role::Emphasis)
                                .min_w_0()
                                .whitespace_normal(),
                        )
                        .child(tag(jobs.len().to_string())),
                );
            if !jobs.is_empty() {
                let cards = div()
                    .grid()
                    .grid_cols(columns)
                    .gap(gap)
                    .min_w_0()
                    .flex_1()
                    .children(
                        jobs.iter()
                            .take(CHUNK + f.more)
                            .map(|job| self.task_tile(job, columns > 1, cx)),
                    )
                    .when(jobs.len() > CHUNK + f.more, |grid| {
                        grid.child(self.bot_btn(
                            ("more-tasks", index),
                            Action::ShowMore,
                            "显示更多",
                            NAV_ACCENT,
                            cx,
                        ))
                    });
                lane = lane.child(cards);
            }
            if index == 1 {
                lane = self.queue_target(lane, jobs.is_empty(), cx);
            } else if jobs.is_empty() {
                lane = lane.child(empty_lane("暂无任务").flex_1());
            }
            board = board.child(lane);
        }
        board
    }

    pub(super) fn project_kanban(&self, width: f32, cx: &Cx) -> Div {
        let Some(project) = self.project.as_ref() else {
            return col();
        };
        let f = &self.bots.board;
        let mut body = col()
            .debug_selector(|| "task-board".into())
            .min_w_0()
            .flex_none()
            .gap(px(14.));
        if let Some(id) = f.selected
            && let Some(job) = self.bots.project_tasks(&project.root).find(|j| j.id == id)
        {
            return body
                .child(
                    row()
                        .gap(px(10.))
                        .flex_wrap()
                        .child(
                            self.page_secondary(
                                "task-detail-back",
                                Act::Bots(Action::CloseTask),
                                cx,
                            )
                            .debug_selector(|| "task-detail-back".into())
                            .child(icon("back", SUB, 15.))
                            .child(label("返回看板", MAIN, Role::Body)),
                        )
                        .child(grow())
                        .child(self.bot_btn(
                            "cite-detail",
                            Action::CiteTask(id),
                            "引用任务",
                            NAV_ACCENT,
                            cx,
                        )),
                )
                .child(self.bot_job_card(job, cx));
        }
        let mut groups: [Vec<&Record>; 4] = Default::default();
        let mut filtered = Vec::new();
        let mut pending = 0;
        let mut failures = 0;
        let mut cancelled = 0;
        for job in self
            .bots
            .project_tasks(&project.root)
            .filter(|j| f.matches(j))
        {
            pending += usize::from(View::Attention.includes(job));
            failures += usize::from(failed(job));
            cancelled += usize::from(job.state == "cancelled");
            if let Some(index) = lane_index(job) {
                groups[index].push(job);
            }
            if f.tab != View::Board && f.tab.includes(job) {
                filtered.push(job);
            }
        }
        let count = if f.tab == View::Board {
            groups.iter().map(Vec::len).sum()
        } else {
            filtered.len()
        };
        body = body.child(self.board_toolbar(width, count, pending, cx));
        if f.extended {
            body = body.child(self.board_filters(failures, cancelled, cx));
        }
        if f.tab != View::Board {
            if filtered.is_empty() {
                return body.child(empty_lane("暂无任务"));
            }
            for job in filtered.iter().take(CHUNK + f.more) {
                body = body.child(self.task_tile(job, false, cx));
            }
            return body.when(filtered.len() > CHUNK + f.more, |d| {
                d.child(self.bot_btn(
                    "more-filtered-tasks",
                    Action::ShowMore,
                    "显示更多",
                    NAV_ACCENT,
                    cx,
                ))
            });
        }
        groups[1].sort_by_key(|job| (job.state == "blocked", job.bot, job.position));
        body.child(self.kanban_rows(width, &groups, cx))
    }
}

fn empty_lane(text: &'static str) -> Div {
    row()
        .justify_center()
        .min_h(px(92.))
        .border_1()
        .border_dashed()
        .border_color(rgb(LINE))
        .rounded(px(10.))
        .px(px(12.))
        .child(
            label(text, MUTED, Role::Hint)
                .whitespace_normal()
                .text_center(),
        )
}

impl State {
    pub(super) fn project_tasks<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = &'a Record> {
        let coordinator = self.project_bot(root).map(|b| b.id);
        self.project_jobs(root)
            .filter(move |j| Some(j.bot) != coordinator)
    }

    pub(in crate::ui) fn reset_board(&mut self) {
        self.board = Default::default();
    }

    pub(super) fn selected_task(&self) -> Option<i64> {
        self.board.selected
    }

    pub(in crate::ui) fn close_task(&mut self) {
        self.board.selected = None;
    }

    pub(super) fn select_task(&mut self, id: i64) {
        if let Some(job) = self.data.jobs.iter().find(|j| j.id == id)
            && (!self.board.matches(job) || !self.board.tab.includes(job))
        {
            self.reset_board();
        }
        self.board.selected = Some(id);
    }
}

#[cfg(test)]
mod tests;
