//! Project task board. The scheduler owns task state; selections and filters
//! only hold IDs and can never change an assignment without a confirmation.
use super::*;

const TABS: [&str; 7] = [
    "全部",
    "运行中",
    "排队中",
    "待处理",
    "已完成",
    "失败",
    "已取消",
];
const CHUNK: usize = 32;

#[derive(Default)]
pub(super) struct Filters {
    pub(super) tab: usize,
    pub(super) bot: Option<i64>,
    pub(super) source: Option<String>,
    pub(super) query: String,
    pub(super) selected: Option<i64>,
    pub(super) reveal: Option<i64>,
    pub(super) more: usize,
}

fn category(job: &Record) -> usize {
    match job.state.as_str() {
        "running" | "launching" => 1,
        "queued" | "blocked" => 2,
        "waiting" | "approval" | "unassigned" => 3,
        "done" => 4,
        "cancelled" => 6,
        _ => 5,
    }
}

impl Filters {
    pub(super) fn reset_view(&mut self) {
        self.selected = None;
        self.reveal = None;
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
                if let Some(root) = self.project_root() {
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

    fn task_filters(&self, cx: &Cx) -> Div {
        let f = &self.bots.board;
        let bot = f.bot.and_then(|id| self.bots.data.bot(id)).map_or_else(
            || "全部助手".ui_text().to_string(),
            |b| format!("@{}", b.name),
        );
        let source = f
            .source
            .as_deref()
            .map_or_else(|| "全部来源".ui_text().to_string(), jobs::source_label);
        let mut bar = row()
            .gap(px(7.))
            .flex_none()
            .flex_wrap()
            .px(px(deck::INSET))
            .pt(px(12.));
        for (key, kind, text) in [
            ("task-bot", Picker::TaskBot, bot),
            ("task-source", Picker::TaskSource, source),
        ] {
            bar = bar.child(
                self.dropdown_button(key, dropdown::Kind::Bot(kind), cx)
                    .debug_selector(move || key.to_string())
                    .max_w(relative(0.4))
                    .child(label(text, MAIN, Role::Body).min_w_0().truncate())
                    .child(icon("down", SUB, 13.)),
            );
        }
        bar.child(
            self.page_secondary("task-search", Act::Bots(Action::Search), cx)
                .max_w(relative(0.4))
                .child(icon("search", SUB, 15.))
                .child(
                    label(
                        if f.query.is_empty() {
                            "搜索任务".ui_text().to_string()
                        } else {
                            f.query.clone()
                        },
                        SUB,
                        Role::Body,
                    )
                    .min_w_0()
                    .truncate(),
                ),
        )
        .when(
            f.bot.is_some() || f.source.is_some() || !f.query.is_empty(),
            |d| {
                d.child(
                    self.nav_glyph(
                        "clear-task-filter",
                        "x",
                        Act::Bots(Action::ClearFilters),
                        cx,
                    )
                    .tooltip(layout::hint("清除筛选".ui_text(), None)),
                )
            },
        )
    }

    fn task_row(&self, job: &Record, selected: bool, cx: &Cx) -> Stateful<Div> {
        let id = job.id;
        let ink = tone(job);
        let headline = job.goal.lines().next().unwrap_or("");
        self.plain_button(
            ("task-job", id as usize),
            Act::Bots(Action::SelectTask(id)),
            cx,
        )
        .debug_selector(move || format!("task-job-{id}"))
        .flex_none()
        .w_full()
        .min_w_0()
        .h_auto()
        .py(px(12.))
        .px(px(14.))
        .border_1()
        .border_color(if selected {
            tint(NAV_ACCENT, 0.64)
        } else {
            rgb(BORDER).into()
        })
        .rounded(px(10.))
        .bg(if selected {
            tint(NAV_ACCENT, 0.08)
        } else {
            rgb(SURFACE).into()
        })
        .hover(|d| d.bg(rgb(RAISED)))
        .gap(px(10.))
        .child(dot(ink))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(label(cut(headline, 180), MAIN, Role::Emphasis).truncate())
                .child(
                    label(
                        format!(
                            "#{id}   {}  ·  {}  ·  {}",
                            jobs::assignee(job),
                            jobs::source_label(&job.source),
                            schedule::time(job.started)
                        ),
                        SUB,
                        Role::Caption,
                    )
                    .truncate(),
                ),
        )
        .child(pill(jobs::status(job), ink))
    }

    pub(in crate::ui) fn tasks_view(&self, width: f32, cx: &Cx) -> AnyElement {
        let Some(root) = self.project_root() else {
            return info("folder", "任务面板", "请先打开项目或工作树").into_any_element();
        };
        let f = &self.bots.board;
        let mut counts = [0usize; TABS.len()];
        let mut jobs = Vec::new();
        for job in self.bots.project_tasks(&root).filter(|j| f.matches(j)) {
            counts[0] += 1;
            counts[category(job)] += 1;
            if f.tab == 0 || f.tab == category(job) {
                jobs.push(job);
            }
        }
        if let Some(id) = f.reveal
            && let Some(i) = jobs.iter().position(|job| job.id == id)
        {
            jobs[..=i].rotate_right(1);
        }
        let mut tabs = deck::tabs("task-tabs", width);
        for (i, name) in TABS.iter().enumerate() {
            let selected = f.tab == i;
            tabs = tabs.child(
                self.page_tab(
                    ("task-filter", i),
                    Act::Bots(Action::TaskFilter(i)),
                    selected,
                    cx,
                )
                .debug_selector(move || format!("task-filter-{i}"))
                .child(deck::tab_label(
                    format!("{}  {}", name.ui_text(), counts[i]),
                    selected,
                )),
            );
        }
        let header = deck::header(
            "runs",
            "任务面板",
            "查看当前项目的任务、依赖关系和执行结果。",
        )
        .child(self.page_refresh("tasks-refresh", Act::Bots(Action::Refresh), cx))
        .child(
            self.bot_main("add-task", Action::NewTask(String::new()), "新建任务", cx)
                .debug_selector(|| "add-task".into())
                .child(icon("plus", CANVAS, 14.)),
        );
        let page = self
            .bot_notices(deck::page().child(header).child(tabs), cx)
            .child(self.task_filters(cx));
        let selected = f
            .selected
            .and_then(|id| jobs.iter().find(|j| j.id == id))
            .copied();
        let wide = px(width) > Role::Body.width_for(73) + px(315.);
        let mut list = deck::body("project-task-list").gap(px(8.));
        if jobs.is_empty() {
            list = list.child(info(
                "runs",
                "暂无任务",
                "新建任务，或请项目 Bot 拆分需求并分配给助手。",
            ));
        }
        for job in jobs.iter().take(CHUNK + f.more) {
            let picked = f.selected == Some(job.id);
            list = list.child(self.task_row(job, picked, cx));
            if picked && !wide {
                list = list.child(self.bot_job_card(job, cx));
            }
        }
        if jobs.len() > CHUNK + f.more {
            list = list.child(self.bot_btn(
                "more-tasks",
                Action::ShowMore,
                "显示更多",
                NAV_ACCENT,
                cx,
            ));
        }
        let mut body = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .child(scrollbars::page_viewport(list, cx));
        if wide && let Some(job) = selected {
            let detail = deck::body(("task-detail", job.id as usize))
                .pl(px(0.))
                .child(self.bot_job_card(job, cx));
            body = body.child(scrollbars::page_viewport(detail, cx));
        }
        self.bot_overlays(page.child(body), cx)
    }
}

impl State {
    fn project_tasks<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = &'a Record> {
        let coordinator = self.project_bot(root).map(|b| b.id);
        self.project_jobs(root)
            .filter(move |j| Some(j.bot) != coordinator)
    }
}
