//! One header per reply. Only build the execution timeline when disclosed.
use super::*;
use crate::{extensions::themes, session::Phase};

fn step_title(m: &Message) -> SharedString {
    match (m.role.as_str(), m.title.as_str()) {
        ("assistant", _) => "进度".ui_text(),
        ("approval", _) | (_, "审批记录") => "审批记录".ui_text(),
        ("tool", "" | "工具调用") => "工具调用".ui_text(),
        ("tool", "工具结果") => "工具结果".ui_text(),
        ("tool", "工具出错") => "工具出错".ui_text(),
        ("diff", "" | "Diff") => "变更".ui_text(),
        ("system", "" | "Hook" | "系统") => "事件".ui_text(),
        _ => cut(&m.title, 68).into(),
    }
}

fn step_icon(m: &Message) -> (&'static str, u32) {
    if m.failed {
        return ("info", RED);
    }
    match m.role.as_str() {
        "assistant" => ("chat", BLUE),
        "diff" => ("diff", GREEN),
        "tool" => ("terminal", GREEN),
        "approval" => ("shield", GOLD),
        _ if m.title == "审批记录" => ("shield", SUB),
        _ => ("activity", SUB),
    }
}

fn first_line(text: &str) -> String {
    cut(text.lines().next().unwrap_or_default(), 108)
}

fn tool_result(m: &Message) -> Option<(&str, &str)> {
    let (input, output) = m.text.split_at_checked(m.output_start?)?;
    let input = input.strip_suffix("\n\n")?;
    let output = if output.starts_with("Chunk ID: ") || output.starts_with("Exit code: ") {
        output
            .split_once("\nOutput:\n")
            .map_or(output, |(_, text)| text)
    } else {
        output
    };
    Some((input, output))
}

fn summary(m: &Message) -> Div {
    let (glyph, tint) = step_icon(m);
    let mut line = row().gap(px(9.)).min_w_0();
    if m.failed {
        return line
            .child(icon(glyph, RED, 16.))
            .child(label("执行失败", RED, Role::Emphasis))
            .child(label(step_title(m), SUB, Role::Hint).truncate().min_w_0());
    }
    // A command result is UI metadata, never invented assistant prose.
    // Only show short, single-line pairs here. Long output stays in the log.
    if m.role == "tool"
        && let Some((command, output)) = tool_result(m)
        && !command.is_empty()
        && !output.is_empty()
        && command.len() + output.len() <= 120
        && !command.contains('\n')
        && !output.contains('\n')
    {
        let success = output.eq_ignore_ascii_case("ok");
        let summary = tr!("{0} 返回 {1}", command, output);
        let emphasis = summary
            .rfind(output)
            .filter(|_| success)
            .map(|at| (at..at + output.len(), HighlightStyle::from(rgb(GREEN))));
        return line
            .child(icon(
                if success { "check-circle" } else { glyph },
                if success { GREEN } else { SUB },
                17.,
            ))
            .child(
                div()
                    .min_w_0()
                    .typography(Role::Heading)
                    .text_color(rgb(MAIN))
                    .child(StyledText::new(summary).with_highlights(emphasis)),
            );
    }
    line = line.child(icon(glyph, tint, 15.));
    if m.role == "diff" || m.title == "审批记录" {
        return line.child(
            label(step_title(m), MAIN, Role::Emphasis)
                .min_w_0()
                .truncate(),
        );
    }
    line.child(
        label(
            if m.text.is_empty() {
                step_title(m)
            } else {
                first_line(&m.text).into()
            },
            MAIN,
            if m.role == "tool" {
                Role::Code
            } else {
                Role::Body
            },
        )
        .min_w_0()
        .truncate(),
    )
}

impl Workspace {
    fn copy_record(&self, id: usize, cx: &Cx) -> Stateful<Div> {
        self.button(("copy-msg", id), Act::Chat(Action::CopyEntry(id)), cx)
            .debug_selector(move || format!("copy-msg-{id}"))
            .tooltip(layout::hint("复制消息".into(), None))
            .px(px(4.))
            .h(Role::Hint.line_height() + px(6.))
            .child(icon("copy", MUTED, 13.))
    }

    fn expand_record(&self, id: usize, open: bool, cx: &Cx) -> Stateful<Div> {
        let title = if open { "收起" } else { "展开" };
        self.button(("expand-msg", id), Act::Chat(Action::Expand(id)), cx)
            .debug_selector(move || format!("expand-msg-{id}"))
            .tooltip(layout::hint(title.into(), None))
            .px(px(5.))
            .h(Role::Hint.line_height() + px(6.))
            .child(label(title, BLUE, Role::Hint))
    }

    fn prose(&self, f: &Feed, entry: &Entry, cx: &Cx) -> Div {
        let open = f.expanded.get(&entry.id);
        let mut block = body::render(entry.id, &entry.msg, open, &f.body, cx);
        if open.is_some() || body::needs_expand(&entry.msg) {
            block = col()
                .min_w_0()
                .gap(px(3.))
                .child(block)
                .child(row().child(self.expand_record(entry.id, open.is_some(), cx)));
        }
        block
    }

    pub(super) fn prompt_card(&self, f: &Feed, entry: &Entry, w: f32, cx: &Cx) -> Div {
        let id = entry.id;
        col()
            .debug_selector(move || format!("prompt-{id}"))
            .flex_shrink_0()
            .min_w_0()
            .gap(px(5.))
            .ml(px(if w >= 530. { 54. } else { 12. }))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(10.))
            .bg(gpui::rgb(themes::mix(
                themes::color(RAISED),
                themes::color(BLUE),
                5,
            )))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                row()
                    .child(label("你", GOLD, Role::Emphasis))
                    .child(grow())
                    .child(self.copy_record(id, cx)),
            )
            .child(self.prose(f, entry, cx))
    }

    pub(super) fn reply_card(
        &self,
        f: &Feed,
        t: &Turn,
        session: &Session,
        terminal: Option<Div>,
        w: f32,
        cx: &Cx,
    ) -> Div {
        let id = t.id;
        let agent = preset(&session.agent);
        let wide = w >= 530.;
        let waiting = session.pid.is_some() && !t.approvals.is_empty();
        let failed = t.answer.is_empty() && t.result.is_some_and(|i| f.entries[i].msg.failed);
        let final_text = t
            .answer
            .last()
            .is_some_and(|&i| f.entries[i].msg.phase == Some(Phase::Final));
        let activity = f
            .turns
            .last()
            .filter(|last| last.id == id && !waiting && !final_text && !failed)
            .and_then(|_| self.chat_activity(session));
        let running = activity.is_some();
        let mut head = row()
            .min_w_0()
            .gap(px(7.))
            .child(agent.icon(16.))
            .child(label(agent.name, BLUE, Role::Emphasis).min_w_0().truncate())
            .child(grow())
            .children(activity);
        if !t.answer.is_empty() {
            head = head
                .child(
                    self.button(("task-answer", id), Act::Chat(Action::ToTask(id)), cx)
                        .debug_selector(move || format!("task-answer-{id}"))
                        .tooltip(layout::hint("添加到任务看板".ui_text(), None))
                        .px(px(4.))
                        .h(Role::Hint.line_height() + px(6.))
                        .child(icon("grid", MUTED, 13.)),
                )
                .child(
                    self.button(("copy-answer", id), Act::Chat(Action::CopyAnswer(id)), cx)
                        .debug_selector(move || format!("copy-answer-{id}"))
                        .tooltip(layout::hint("复制回复".into(), None))
                        .px(px(4.))
                        .h(Role::Hint.line_height() + px(6.))
                        .child(icon("copy", MUTED, 13.)),
                );
        } else if let Some(i) = t.preview() {
            head = head.child(
                self.button(
                    ("copy-result", id),
                    Act::Chat(Action::CopyEntry(f.entries[i].id)),
                    cx,
                )
                .tooltip(layout::hint("复制执行结果".into(), None))
                .px(px(4.))
                .h(Role::Hint.line_height() + px(6.))
                .child(icon("copy", MUTED, 13.)),
            );
        }

        let mut card = col()
            .debug_selector(move || format!("reply-{id}"))
            .flex_shrink_0()
            .min_w_0()
            .gap(px(9.))
            .mr(px(if wide { 30. } else { 2. }))
            .px(px(if wide { 16. } else { 10. }))
            .py(px(11.))
            .rounded(px(11.))
            .bg(self.background_options().chat_surface())
            .border_1()
            .border_color(rgb(if waiting {
                GOLD
            } else if failed {
                RED
            } else {
                BORDER
            }))
            .child(head);
        for &i in &t.answer {
            card = card.child(self.prose(f, &f.entries[i], cx));
        }
        let fallback = t.result.filter(|_| t.answer.is_empty() && !waiting);
        if let Some(i) = fallback {
            card = card.child(summary(&f.entries[i].msg));
        } else if t.preview().is_none() && terminal.is_none() {
            card = card.child(label("等待回复", SUB, Role::Body));
        }
        for &i in &t.approvals {
            let entry = &f.entries[i];
            let key = entry.id;
            let mut request = col()
                .gap(px(5.))
                .min_w_0()
                .debug_selector(move || format!("confirmation-{key}"))
                .child(
                    row()
                        .gap(px(6.))
                        .child(icon("shield", if waiting { GOLD } else { SUB }, 14.))
                        .child(label(
                            if waiting {
                                "需要确认"
                            } else {
                                "审批记录"
                            },
                            if waiting { GOLD } else { SUB },
                            Role::Emphasis,
                        )),
                )
                .child(self.prose(f, entry, cx));
            if waiting {
                request = request.child(
                    row().child(
                        self.button(("approve", key), Act::Chat(Action::Terminal), cx)
                            .debug_selector(move || format!("approve-{key}"))
                            .tooltip(layout::hint("在原生终端核对并审批 →".into(), None))
                            .min_w_0()
                            .max_w_full()
                            .bg(rgb(RAISED))
                            .child(
                                label("在原生终端核对并审批 →", GOLD, Role::Emphasis)
                                    .min_w_0()
                                    .truncate(),
                            ),
                    ),
                );
            }
            card = card.child(request);
        }
        if !t.steps.is_empty() {
            card = card.child(self.execution(f, t, running, wide, cx));
        }
        card.children(terminal)
    }

    fn execution(&self, f: &Feed, t: &Turn, running: bool, wide: bool, cx: &Cx) -> Div {
        let id = t.id;
        let n = t.steps.len();
        let count: SharedString = if n == 1 {
            "1 项".ui_text()
        } else {
            tr!("{0} 项", n).into()
        };
        let last = &f.entries[t.steps[n - 1]];
        // A standalone result has only one disclosure control, including in
        // transcripts that start mid-turn because the older log was trimmed.
        let single = t.standalone();
        let open = f.details.get(&id).copied().unwrap_or(t.error.is_some());
        let action = Action::Details(id, !open);
        let key = last.id;
        let mut toggle = self
            .button(("process", id), Act::Chat(action), cx)
            .tooltip(layout::hint(
                if open {
                    "收起执行过程"
                } else {
                    "展开执行过程"
                }
                .into(),
                None,
            ))
            .debug_selector(move || {
                if single {
                    format!("expand-msg-{key}")
                } else {
                    format!("process-{id}")
                }
            })
            .w_full()
            .min_w_0()
            .px(px(3.))
            .h(Role::Body.line_height() + px(9.))
            .child(icon(if open { "down" } else { "right" }, SUB, 13.))
            .child(label("执行过程", SUB, Role::Emphasis).min_w_0().truncate())
            .child(label(count, MUTED, Role::Caption).flex_none());
        if t.error.is_some() {
            toggle = toggle.child(icon("info", RED, 13.));
        }
        if !open && wide && !t.answer.is_empty() {
            let current = &f.entries[if running {
                t.steps[n - 1]
            } else {
                t.result.unwrap_or(t.steps[n - 1])
            }]
            .msg;
            let (glyph, color) = step_icon(current);
            toggle = toggle
                .child(div().w(px(4.)))
                .child(icon(glyph, color, 13.))
                .child(
                    label(
                        if current.role == "diff" || current.text.is_empty() {
                            step_title(current)
                        } else {
                            first_line(&current.text).into()
                        },
                        SUB,
                        Role::Code,
                    )
                    .min_w_0()
                    .truncate(),
                );
        }
        let mut details = col()
            .min_w_0()
            .gap(px(4.))
            .border_t_1()
            .border_color(rgb(LINE))
            .pt(px(5.))
            .mt(px(2.))
            .child(toggle);
        if open {
            for (index, &i) in t.steps.iter().enumerate() {
                details = details.child(self.step(f, &f.entries[i], index + 1 < n, single, cx));
            }
        }
        details
    }

    fn step(&self, f: &Feed, e: &Entry, connect: bool, single: bool, cx: &Cx) -> Div {
        let key = e.id;
        let m = &e.msg;
        let (glyph, tint) = step_icon(m);
        let open = f.expanded.get(&key);
        let archived = m.title == "审批记录" || turns::needs_confirmation(m);
        let mut head = row().gap(px(7.)).min_w_0().child(
            label(step_title(m), if m.failed { RED } else { SUB }, Role::Hint)
                .min_w_0()
                .truncate(),
        );
        if archived {
            head = head.child(label("已归档", MUTED, Role::Caption));
        }
        if open.is_none() && !archived && !single {
            head = head.child(
                label(
                    first_line(&m.text),
                    MAIN,
                    if m.role == "tool" || m.role == "diff" {
                        Role::Code
                    } else {
                        Role::Body
                    },
                )
                .flex_1()
                .min_w_0()
                .truncate(),
            );
        } else {
            head = head.child(grow());
        }
        if let Some(ms) = m
            .elapsed_ms
            .filter(|_| matches!(m.role.as_str(), "tool" | "diff"))
        {
            head = head.child(label(format!("{ms} ms"), MUTED, Role::Number).flex_none());
        }
        if !single {
            head = head
                .child(self.expand_record(key, open.is_some(), cx))
                .child(self.copy_record(key, cx));
        }
        let mut content = col().flex_1().min_w_0().gap(px(4.)).pb(px(7.)).child(head);
        if let Some(expanded) = open {
            content = content.child(body::render(key, m, Some(expanded), &f.body, cx));
        } else if single {
            content = content.child(self.prose(f, e, cx));
        } else if m.role == "tool"
            && let Some((_, output)) = tool_result(m)
            && !output.is_empty()
        {
            content = content.child(
                row()
                    .min_w_0()
                    .gap(px(7.))
                    .pl(px(12.))
                    .child(label("└", MUTED, Role::Key))
                    .child(
                        label(
                            first_line(output),
                            if output.eq_ignore_ascii_case("ok") {
                                GREEN
                            } else {
                                SUB
                            },
                            Role::Code,
                        )
                        .min_w_0()
                        .truncate(),
                    ),
            );
        }
        div()
            .flex()
            .flex_row()
            .debug_selector(move || format!("step-{key}"))
            .min_w_0()
            .pl(px(5.))
            .gap(px(9.))
            .child(
                col()
                    .items_center()
                    .flex_none()
                    .gap(px(4.))
                    .pt(px(4.))
                    .child(icon(glyph, tint, 15.))
                    .when(connect, |rail| {
                        rail.child(div().w(px(1.)).flex_1().bg(rgb(LINE)))
                    }),
            )
            .child(content)
    }
}
