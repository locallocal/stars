//! A project's single conversation sits beneath its board. The collapsed
//! strip only resolves the last coordinator turn, never builds the history.
use super::*;

mod agent;
mod composer;
mod references;
#[cfg(test)]
mod tests;

pub(in crate::ui) use references::ProjectDraft;
use references::Reference;

const PAGE: usize = 20;

#[derive(Default)]
pub(super) struct Conversation {
    expanded: Option<i64>,
    show_chat: bool,
    terminal_id: Option<i64>,
    height: Option<f32>,
    older: usize,
}

#[derive(Clone)]
pub(in crate::ui) enum Chat {
    Toggle,
    Agent,
    Tab(bool),
    More,
    Send,
    PickFiles,
    Cite(i64),
    Mention(i64),
    Remove(usize),
}

fn action(command: Chat) -> Act {
    Act::Bots(Action::Chat(command))
}

// A percentage maximum alone lets flex layout shrink a CJK message to
// its padding. Give it a measured width before constraining it to the row.
#[derive(IntoElement)]
struct Question {
    id: usize,
    text: String,
    time: String,
}

impl RenderOnce for Question {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let width = self
            .text
            .lines()
            .map(|line| Role::Body.text_width(line, window))
            .fold(px(0.), Pixels::max);
        let padding = px(10.);
        row()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                deck_text(self.text, MAIN)
                    .debug_selector(move || format!("project-question-{id}"))
                    .w(width.ceil() + padding * 2. + px(1.))
                    .max_w(relative(0.85))
                    .min_w_0()
                    .whitespace_normal()
                    .p(padding)
                    .rounded(px(12.))
                    .bg(tint(NAV_ACCENT, 0.11)),
            )
            .child(
                label(self.time, MUTED, Role::Caption)
                    .debug_selector(move || format!("project-timestamp-{id}"))
                    .flex_none(),
            )
    }
}

struct Resize;

impl Render for Resize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().cursor(CursorStyle::ResizeUpDown)
    }
}

impl Workspace {
    pub(in crate::ui) fn collapse_project_chat(&mut self) -> bool {
        self.bots.conversation.expanded.take().is_some()
    }

    pub(in crate::ui) fn expand_project_chat(&mut self, bot_id: i64) {
        if self.home_coordinator().is_some_and(|b| b.id == bot_id) {
            let chat = &mut self.bots.conversation;
            if chat.expanded != Some(bot_id) {
                chat.older = 0;
                chat.expanded = Some(bot_id);
            }
            self.bots.project_scroll.scroll_to_bottom();
        }
    }

    pub(super) fn edit_project_chat(&mut self, command: Chat, cx: &mut Cx) {
        let Some(bot) = self.home_coordinator() else {
            return;
        };
        let id = bot.id;
        match command {
            Chat::Agent => self.open_project_agent(),
            Chat::Tab(chat) => self.set_project_agent_tab(chat),
            Chat::Toggle if self.bots.conversation.expanded == Some(id) => {
                self.collapse_project_chat();
            }
            Chat::Toggle => self.expand_project_chat(id),
            Chat::More => self.bots.conversation.older += PAGE,
            Chat::Send => {
                let value = self
                    .workspace
                    .project_drafts
                    .get_mut(&id)
                    .map(|draft| std::mem::take(&mut draft.text))
                    .unwrap_or_default();
                self.submit_project_message(id, value);
            }
            Chat::PickFiles if bot.host.is_none() => self.pick_project_files(id, cx),
            Chat::PickFiles => (),
            Chat::Cite(task) => self.add_project_reference(id, Reference::Task(task)),
            Chat::Mention(member) => self.add_project_reference(id, Reference::Assistant(member)),
            Chat::Remove(index) => {
                if let Some(draft) = self.workspace.project_drafts.get_mut(&id)
                    && index < draft.references.len()
                {
                    draft.references.remove(index);
                }
                self.begin_project_message(id);
            }
        }
    }

    pub(super) fn project_conversation(
        &self,
        bot: &Bot,
        page: deck::PageLayout,
        height: f32,
        cx: &Cx,
    ) -> Div {
        let chat = &self.bots.conversation;
        let expanded = chat.expanded == Some(bot.id);
        let mut panel = col()
            .debug_selector(|| "project-chat".into())
            .flex_none()
            .min_w_0()
            .overflow_hidden()
            .border_t_1()
            .border_color(rgb(BORDER));
        if expanded {
            let max = (height - 72.).max(200.);
            let min = (236. + f32::from(button_height())).min(max);
            let shown = chat.height.unwrap_or(height * 0.51).clamp(min, max);
            let handle = div()
                .id("resize-project-chat")
                .debug_selector(|| "resize-project-chat".into())
                .cursor(CursorStyle::ResizeUpDown)
                .flex_none()
                .w_full()
                .h(px(13.))
                .flex()
                .items_center()
                .justify_center()
                .group("project-divider")
                .child(
                    div()
                        .w(px(50.))
                        .h(px(5.))
                        .rounded_full()
                        .bg(tint(SUB, 0.22))
                        .group_hover("project-divider", |s| s.bg(rgb(NAV_ACCENT))),
                )
                .on_drag(Resize, |_, _, _, cx| cx.new(|_| Resize))
                .on_drag_move(cx.listener(move |w, e: &DragMoveEvent<Resize>, _, cx| {
                    let delta = f32::from(e.bounds.center().y - e.event.position.y);
                    let next = (shown + delta).clamp(min, max);
                    if (next - shown).abs() >= 1. {
                        w.bots.conversation.height = Some(next);
                        cx.notify();
                    }
                }));
            panel = panel
                .h(px(shown))
                .rounded_t(px(11.))
                .border_x_1()
                .bg(self.background_options().chat_surface())
                .child(handle);
        }
        let inset = page.inset - if expanded { 1. } else { 0. };
        panel = panel.child(
            self.conversation_header(bot, page.width, expanded, cx)
                .px(px(inset)),
        );
        if expanded {
            panel = panel.child(self.project_history(bot, inset, cx));
        }
        panel.child(
            self.project_composer(bot, page.width, height, cx)
                .mx(px(inset)),
        )
    }

    fn conversation_header(&self, bot: &Bot, width: f32, expanded: bool, cx: &Cx) -> Div {
        let active = self.bots.active_job(bot.id);
        let latest = self
            .bots
            .latest_jobs
            .get(&bot.id)
            .map(|&index| &self.bots.data.jobs[index]);
        let mut header = row()
            .flex_none()
            .gap(px(9.))
            .h(button_height() + px(if expanded { 7. } else { 15. }))
            .child(icon("logo", NAV_ACCENT, 18.))
            .child(
                label("项目管理 Bot", MAIN, Role::Emphasis)
                    .min_w_0()
                    .truncate(),
            );
        if expanded {
            header = header
                .border_b_1()
                .border_color(rgb(BORDER))
                .when(width > 470., |d| {
                    let (status, ink) = active.map_or_else(
                        || ("就绪".ui_text().to_string(), GREEN),
                        |job| (jobs::status(job), tone(job)),
                    );
                    d.child(dot(ink)).child(label(status, ink, Role::Caption))
                });
            if width > 630. {
                header = header
                    .child(div().w(px(1.)).h(px(16.)).bg(rgb(BORDER)))
                    .child(preset(&bot.agent).icon(15.))
                    .child(fitted_label(
                        format!(
                            "{} · {} · {}",
                            self.bot_agent_title(bot),
                            self.bot_host_name(bot.host),
                            self.bot_profile_name(bot)
                        ),
                        SUB,
                        Role::Caption,
                    ));
            } else {
                header = header.child(grow());
            }
        } else {
            let summary = active.filter(|job| job.waiting()).or(latest).map_or_else(
                || "提问、拆分任务或查看进度".ui_text().to_string(),
                |job| {
                    if job.detail.is_empty() || job.state == "planning" {
                        format!("{} · {}", jobs::status(job), line(&job.goal, 150))
                    } else {
                        line(&jobs::job_detail(job), 150)
                    }
                },
            );
            header = header
                .child(div().w(px(1.)).h(px(16.)).bg(rgb(BORDER)))
                .child(fitted_label(summary, SUB, Role::Body));
        }
        header.child(
            self.plain_button("toggle-project-chat", action(Chat::Toggle), cx)
                .debug_selector(|| "toggle-project-chat".into())
                .pr_0()
                .hover(|s| s.bg(tint(NAV_ACCENT, 0.08)))
                .child(label(
                    if expanded {
                        "收起对话"
                    } else {
                        "展开对话"
                    },
                    SUB,
                    Role::Hint,
                ))
                .child(icon(if expanded { "down" } else { "up" }, SUB, 15.)),
        )
    }

    fn project_history(&self, bot: &Bot, inset: f32, cx: &Cx) -> Div {
        let mut body = col()
            .id(("project-thread", bot.id as usize))
            .debug_selector(|| "project-thread".into())
            .px(px(inset))
            .py(px(12.))
            .gap(px(16.));
        let mut children: HashMap<i64, Vec<&Record>> = HashMap::new();
        let mut turns = Vec::new();
        let shown = PAGE + self.bots.conversation.older;
        for job in self.bots.project_jobs(&bot.root) {
            if job.bot == bot.id {
                turns.push(job);
                if turns.len() > shown {
                    break;
                }
            } else if let Some(parent) = job.parent {
                children.entry(parent).or_default().push(job);
            }
        }
        if turns.is_empty() {
            body = body.child(deck_text("提问、拆分任务或查看进度", SUB));
        }
        if turns.len() > shown {
            turns.pop();
            body = body.child(
                self.page_secondary("project-history", action(Chat::More), cx)
                    .child(label("显示更多", SUB, Role::Hint)),
            );
        }
        for job in turns.into_iter().rev() {
            body = body.child(self.project_turn(
                job,
                children.get(&job.id).map_or(&[], Vec::as_slice),
                cx,
            ));
        }
        scrollbars::tracked_page_viewport(body, &self.bots.project_scroll, cx)
    }

    fn project_turn(&self, job: &Record, children: &[&Record], cx: &Cx) -> Div {
        let id = job.id as usize;
        let mut turn = col()
            .flex_none()
            .gap(px(8.))
            .debug_selector(move || format!("project-turn-{id}"))
            .child(Question {
                id,
                text: job.goal.clone(),
                time: schedule::time(job.started),
            })
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("logo", NAV_ACCENT, 17.))
                    .child(label("项目管理 Bot", MAIN, Role::Emphasis))
                    .when(job.state != "done", |d| {
                        d.child(pill(jobs::status(job), tone(job)))
                    }),
            );
        if !job.detail.is_empty() && job.state != "planning" {
            turn = turn.child(deck_text(jobs::job_detail(job), MAIN));
        }
        for child in children.iter().rev() {
            let key = child.id;
            turn = turn.child(
                self.page_secondary(
                    ("project-step", key as usize),
                    Act::Bots(Action::SelectTask(key)),
                    cx,
                )
                .debug_selector(move || format!("project-step-{key}"))
                .w_full()
                .max_w(px(700.))
                .gap(px(8.))
                .h(button_height() + px(10.))
                .child(dot(tone(child)))
                .child(label(format!("#{key}"), SUB, Role::Caption))
                .child(fitted_label(line(&child.goal, 140), MAIN, Role::Body))
                .child(pill(jobs::status(child), tone(child)))
                .child(
                    label(jobs::assignee(child), SUB, Role::Hint)
                        .max_w(relative(0.22))
                        .truncate(),
                )
                .child(icon("open", NAV_ACCENT, 14.))
                .tooltip(layout::hint("查看详情".ui_text(), None)),
            );
        }
        let mut actions = row().flex_wrap().gap(px(6.));
        if job.state == "approval"
            && self
                .project_live_session()
                .is_some_and(|s| Some(s.id) == job.session)
        {
            actions = actions.child(
                self.page_primary(("project-approval", id), action(Chat::Agent), cx)
                    .child(icon("shield", CANVAS, 15.))
                    .child(label("在原生会话确认", CANVAS, Role::Emphasis)),
            );
        }
        if job.state == "waiting" {
            actions = actions.child(self.bot_main(
                ("project-reply", id),
                Action::Message(job.bot),
                "回复",
                cx,
            ));
        }
        if job.active() {
            actions = actions.child(self.bot_btn(
                ("project-cancel", id),
                Action::Ask(Change::Cancel(job.id)),
                "取消任务",
                RED,
                cx,
            ));
        } else if job.state != "done" && children.is_empty() {
            actions = actions.child(self.bot_btn(
                ("project-retry", id),
                Action::Ask(Change::Retry(job.id)),
                "重试",
                NAV_ACCENT,
                cx,
            ));
        }
        if !job.detail.is_empty() && job.state != "planning" {
            actions = actions.child(self.bot_btn(
                ("project-copy", id),
                Action::Copy(job.detail.clone()),
                "复制执行结果",
                SUB,
                cx,
            ));
        }
        turn.child(actions)
    }
}
