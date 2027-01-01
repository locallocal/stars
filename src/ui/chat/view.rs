//! Message cards, prompt history and composer.
use super::*;

impl Workspace {
    pub(in crate::ui) fn prompts(&self, cx: &Cx) -> Div {
        let mut list = col()
            .id("prompts")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.))
            .gap(px(9.));
        let items: Vec<_> = self
            .feed()
            .into_iter()
            .flat_map(Feed::cards)
            .filter(|m| m.role == "user")
            .collect();
        if items.is_empty() {
            list = list.child(
                div()
                    .typography(Role::Hint)
                    .text_color(rgb(MUTED))
                    .child("暂无提示词。发送后可在这里复制或填回本次会话的指令。".ui_text()),
            );
        }
        for (i, m) in items.iter().enumerate().rev() {
            list = list.child(
                col()
                    .bg(rgb(CODE))
                    .flex_shrink_0()
                    .rounded(px(8.))
                    .p(px(10.))
                    .gap(px(5.))
                    .child(div().typography(Role::Body).child(cut(&m.text, 220)))
                    .child(
                        row()
                            .child(label(format!("#{}", i + 1), MUTED, Role::Key))
                            .child(grow())
                            .child(
                                self.button(
                                    ("refill", i),
                                    Act::Chat(Action::Insert(m.text.clone())),
                                    cx,
                                )
                                .child(label(
                                    "填回",
                                    GOLD,
                                    Role::Body,
                                )),
                            )
                            .child(
                                self.button(
                                    ("cp-prompt", i),
                                    Act::Chat(Action::Copy(m.text.clone())),
                                    cx,
                                )
                                .child(icon("copy", SUB, 13.)),
                            ),
                    ),
            );
        }
        col().flex_1().min_h_0().child(list)
    }
    fn bubble(&self, i: usize, m: &Message, agent: Preset, wide: bool, cx: &Cx) -> Div {
        let tool = matches!(m.role.as_str(), "diff" | "tool");
        let expanded = self.feed().and_then(|f| f.expanded.get(&i));
        let open = expanded.is_some();
        let fenced = m.text.contains("~~~") || m.text.contains("```");
        let excerpt = (!open && !tool).then(|| {
            let mut text = cut(&m.text, 1400);
            if fenced
                && let Some((end, _)) = text.match_indices('\n').nth(31)
                && end + 1 < text.len()
            {
                text.truncate(end);
                text.push('…');
            }
            text
        });
        let user = m.role == "user";
        let (name, tint) = match m.role.as_str() {
            "user" => ("你", GOLD),
            "assistant" => (agent.name, BLUE),
            "approval" => ("需要确认", GOLD),
            "tool" => ("工具", GREEN),
            "diff" => ("变更", GREEN),
            _ => ("事件", SUB),
        };
        let mut head = row()
            .gap(px(7.))
            .when(m.role == "assistant", |head| head.child(agent.icon(14.)))
            .child(label(name, tint, Role::Emphasis))
            .child(
                label(
                    cut(&m.title, if wide { 55 } else { 18 }),
                    SUB,
                    Role::Caption,
                )
                .min_w_0()
                .truncate(),
            )
            .child(grow());
        if let Some(ms) = m.elapsed_ms {
            head = head.child(label(format!("{ms} ms"), MUTED, Role::Number));
        }
        if open
            || tool
            || excerpt.as_ref().is_some_and(|s| *s != m.text)
            || (fenced
                && m.text
                    .lines()
                    .any(|line| scrollbars::display_width(line) > 80))
        {
            head = head.child(
                self.button(("expand-msg", i), Act::Chat(Action::Expand(i)), cx)
                    .debug_selector(move || format!("expand-msg-{i}"))
                    .h(Role::Hint.line_height() + px(8.))
                    .child(label(if open { "收起" } else { "展开" }, BLUE, Role::Hint)),
            );
        }
        head = head.child(
            self.button(("copy-msg", i), Act::Chat(Action::Copy(m.text.clone())), cx)
                .px(px(4.))
                .h(Role::Hint.line_height() + px(8.))
                .child(icon("copy", MUTED, 12.)),
        );
        let mut body = col()
            .flex_shrink_0()
            .min_w_0()
            .gap(px(6.))
            .px(px(13.))
            .py(px(10.))
            .rounded(px(10.))
            .when(user, |d| {
                d.ml(px(if wide { 65. } else { 14. })).bg(rgb(0x1b2336))
            })
            .when(!user, |d| {
                d.mr(px(if wide { 35. } else { 2. })).bg(if tool {
                    rgb(CODE).into()
                } else {
                    self.background_options().chat_surface()
                })
            })
            .border_1()
            .border_color(rgb(if m.role == "approval" {
                0x835e2e
            } else {
                BORDER
            }))
            .child(head);
        if tool && !open {
            return body.child(
                label(
                    cut(m.text.lines().next().unwrap_or(""), 100),
                    MUTED,
                    Role::Code,
                )
                .truncate(),
            );
        }
        if let Some(handle) = expanded
            && (fenced || m.role == "diff")
        {
            body = body.child(output(i, m, handle, cx));
        } else if fenced {
            // Keep short chat snippets in the surrounding paragraph flow.
            // Expand switches to the complete, virtualized view.
            let text = excerpt.as_deref().unwrap_or(&m.text);
            let mut code = false;
            for line in text.lines() {
                if fence(line) {
                    code = !code;
                    continue;
                }
                body = body.child(output_line(line, code));
            }
        } else {
            body = body.child(
                div()
                    .typography(if tool { Role::Code } else { Role::Body })
                    .text_color(rgb(MAIN))
                    .child(excerpt.unwrap_or_else(|| m.text.clone())),
            );
        }
        if m.role == "approval" && self.library.active().is_some_and(|s| s.pid.is_some()) {
            body = body.child(
                self.button(("approve", i), Act::Chat(Action::Terminal), cx)
                    .bg(rgb(RAISED))
                    .child(label("在原生终端核对并审批 →", GOLD, Role::Emphasis)),
            );
        }
        body
    }
    pub(in crate::ui) fn chat_panel(&self, w: f32, cx: &Cx) -> AnyElement {
        let Some(s) = self.library.active() else {
            return div().into_any_element();
        };
        let Some(f) = self.feed() else {
            return div().into_any_element();
        };
        let mut cards = col()
            .id(("feed", s.id as usize))
            .px(px(if w > 610. { 28. } else { 12. }))
            .py(px(15.))
            .gap(px(11.));
        let agent = preset(&s.agent);
        if f.cards().next().is_none() {
            cards = cards.child(
                col()
                    .gap(px(8.))
                    .py(px(8.))
                    .child(row().gap(px(9.)).child(agent.icon(18.)).child(label(
                        agent.name,
                        MAIN,
                        Role::Heading,
                    )))
                    .child(div().typography(Role::Hint).text_color(rgb(SUB)).child(
                        if s.pid.is_some() {
                            "等待原生日志。终端输出和提示会同步显示在下方。".ui_text()
                        } else {
                            "未找到可回看的对话，可重新启动进程。".ui_text()
                        },
                    )),
            );
        }
        for (i, m) in f.cards().enumerate() {
            cards = cards.child(self.bubble(i, m, agent, w >= 530., cx));
        }
        if s.pid.is_some()
            && (!f.history.iter().any(|m| m.role == "assistant") || s.metrics.status == "等待输入")
            && !self.split
        {
            let preview = self
                .library
                .frame()
                .copy((0, 0), (self.library.frame().rows.len(), 1024));
            let output = preview.trim();
            if !output.is_empty() {
                cards = cards.child(
                    col()
                        .bg(rgb(CODE))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .p(px(12.))
                        .rounded(px(9.))
                        .gap(px(6.))
                        .flex_shrink_0()
                        .child(label("终端 · 实时画面", MUTED, Role::Badge))
                        .child(
                            div()
                                .typography(Role::Code)
                                .text_color(rgb(SUB))
                                .child(output.to_owned()),
                        ),
                );
            }
        }
        let panel = col()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .child(scrollbars::tracked_page_viewport(cards, &f.scroll, cx));
        if s.pid.is_none() || s.agent == "shell" {
            let (title, a) = if s.agent == "shell" {
                ("在终端操作 Shell", Action::Terminal)
            } else {
                ("启动新的 CLI 进程", Action::Restore)
            };
            return panel
                .child(
                    self.button("chat-restore", Act::Chat(a), cx)
                        .m(px(12.))
                        .bg(rgb(RAISED))
                        .justify_center()
                        .child(label(title, GOLD, Role::Emphasis)),
                )
                .into_any_element();
        }
        let editor = &f.editor;
        let short = w < 445.;
        let mut editor_box = col()
            .id("composer")
            .flex_shrink_0()
            .mx(px(12.))
            .mb(px(12.))
            .p(px(9.))
            .gap(px(6.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(if self.chat_focus { 0x805d33 } else { LINE }))
            .bg(self.background_options().chat_surface())
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|ws, _, _, cx| {
                    ws.chat_focus = true;
                    cx.notify();
                }),
            )
            .on_drop(cx.listener(|ws, paths: &ExternalPaths, _, cx| {
                if let (Some(id), Some(root)) = (ws.library.current, ws.root()) {
                    ws.send(Cmd::Files(root, id, paths.paths().to_vec()));
                    cx.notify();
                }
            }));
        for (i, x) in self.suggestions().into_iter().enumerate() {
            editor_box = editor_box.child(
                self.button(("suggest", i), Act::Chat(Action::Pick(x.clone())), cx)
                    .h(Role::Code.line_height() + px(6.))
                    .child(label(x, SUB, Role::Code).min_w_0().truncate()),
            );
        }
        let focused = self.composing();
        let empty = editor.text.is_empty() && (!focused || self.marked.is_empty());
        let (text, index) = editor.multiline(
            focused.then_some(self.marked.as_str()),
            "输入消息，@ 文件，@# 符号…".ui_text(),
            &f.input_scroll,
        );
        editor_box = editor_box
            .child(
                div()
                    .id("compose-lines")
                    .debug_selector(|| "compose-lines".into())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                            w.focus.focus(win);
                            w.marked.clear();
                            w.chat_focus = true;
                            if let Some(id) = w.library.current {
                                w.library
                                    .feeds
                                    .entry(id)
                                    .or_default()
                                    .editor
                                    .click_at(index(e.position), e.click_count);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .min_h(px(44.))
                    .max_h(px(130.))
                    .overflow_y_scroll()
                    .track_scroll(&f.input_scroll)
                    .px(px(4.))
                    .py(px(4.))
                    .child(text),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap(px(3.))
                    .child(self.glyph("attach", "plus", Act::Chat(Action::Attach), cx))
                    .child(
                        self.button("mention", Act::Chat(Action::Insert("@".into())), cx)
                            .child(label("@", BLUE, Role::Body)),
                    )
                    .child(self.glyph("latest", "down", Act::Chat(Action::Latest), cx))
                    .child(grow())
                    .when(!short, |d| d.child(label("⇧↵ 换行", MUTED, Role::Key)))
                    .child(
                        self.button("stop-chat", Act::Chat(Action::Interrupt), cx)
                            .child(label("中断", SUB, Role::Body)),
                    )
                    .child(
                        self.button("send-chat", Act::Chat(Action::Send), cx)
                            .bg(rgb(if empty { RAISED } else { GOLD }))
                            .child(label(
                                if f.sending { "发送中" } else { "发送 ↵" },
                                if empty { MUTED } else { CODE },
                                Role::Emphasis,
                            )),
                    ),
            );
        panel.child(editor_box).into_any_element()
    }
}

fn fence(line: &str) -> bool {
    line.starts_with("```") || line.starts_with("~~~")
}

fn output_line(line: &str, code: bool) -> Div {
    let color = match (code, line.as_bytes().first()) {
        (true, Some(b'+')) => GREEN,
        (true, Some(b'-')) => RED,
        _ => MAIN,
    };
    div()
        .typography(if code { Role::Code } else { Role::Body })
        .when(code, |d| d.bg(rgb(CODE)))
        .text_color(rgb(color))
        .child(line.replace('\t', "    "))
}

// Keep expanded patches independent from the outer conversation's scroll.
// Store offsets into one message instead of allocating a string per row.
fn output(i: usize, m: &Message, expanded: &Expanded, cx: &Cx) -> Div {
    let handle = &expanded.scroll;
    let measured = expanded.measured.clone();
    if expanded.font_size.replace(Role::Code.size()) != Role::Code.size() {
        measured.set(px(0.));
    }
    let diff = m.role == "diff";
    let mut code = diff;
    let text = m.text.clone();
    let mut rows = Vec::new();
    let mut offset = 0;
    let mut widest = 0;
    let mut width = 0;
    for raw in text.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        let line = raw.trim_end_matches(['\n', '\r']);
        if !diff && fence(line) {
            code = !code;
            continue;
        }
        let cells = scrollbars::display_width(line);
        if cells > width {
            width = cells;
            widest = rows.len();
        }
        rows.push((start..start + line.len(), code));
    }
    if rows.is_empty() {
        return div();
    }
    let pitch = Role::Body.line_height().max(Role::Code.line_height()) + px(3.);
    let height = pitch * rows.len().min(16) + scrollbars::TRACK;
    let list = uniform_list(("chat-output", i), rows.len(), move |range, _, _| {
        range
            .map(|n| {
                let (bytes, code) = &rows[n];
                let measured = measured.clone();
                row().h(pitch).min_w_full().child(
                    output_line(&text[bytes.clone()], *code)
                        .debug_selector(move || format!("output-{i}-line-{n}"))
                        .whitespace_nowrap()
                        .flex_none()
                        .relative()
                        .pr(px(10.))
                        .when(n == widest, |line| line.min_w(measured.get()))
                        .when(n != widest, |line| {
                            // Mixed fonts may make a shorter line the widest one.
                            line.child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, _, win, cx| {
                                        let width = bounds.size.width.ceil();
                                        if width > measured.get()
                                            && width > win.content_mask().bounds.size.width
                                        {
                                            measured.set(width);
                                            let view = win.current_view();
                                            cx.defer(move |cx| cx.notify(view));
                                        }
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            )
                        }),
                )
            })
            .collect()
    })
    .track_scroll(handle.clone())
    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
    .with_width_from_item(Some(widest));
    let scroll = handle.0.borrow().base_handle.clone();
    div()
        .min_w_0()
        .w_full()
        .h(height)
        .flex_none()
        .child(scrollbars::inline_viewport(list, scroll, cx))
}

#[cfg(test)]
mod tests {
    use super::{Act, Action, Message};
    use crate::ui::tests::{act, fixture};
    use gpui::{Modifiers, TestAppContext, point, px, size};

    #[gpui::test]
    fn conversation_scrollbar_keeps_the_composer_fixed(cx: &mut TestAppContext) {
        let (view, cx, _) = fixture(cx);
        cx.simulate_resize(size(px(1200.), px(620.)));
        view.update(cx, |w, _| {
            let feed = w.library.feeds.entry(7).or_default();
            feed.receive(
                (0..30)
                    .map(|i| Message {
                        role: "assistant".into(),
                        text: format!("Message {i}"),
                        ..Default::default()
                    })
                    .collect(),
            );
        });
        act(&view, cx, Act::Chat(Action::Chat));
        let editor = cx.debug_bounds("compose-lines").unwrap();
        let track = cx.debug_bounds("page-scrollbar").unwrap();
        let handle = view.read_with(cx, |w, _| w.feed().unwrap().scroll.clone());
        assert_eq!(track.right(), handle.bounds().right());
        assert!(track.bottom() <= editor.top());
        assert!(handle.max_offset().height > px(0.));
        for (y, offset) in [
            (track.top() + px(1.), px(0.)),
            (track.bottom() - px(1.), -handle.max_offset().height),
        ] {
            cx.simulate_click(point(track.center().x, y), Modifiers::none());
            assert_eq!(handle.offset().y, offset);
            assert_eq!(cx.debug_bounds("compose-lines").unwrap(), editor);
        }
    }

    #[gpui::test]
    fn expanded_chat_diff_scrolls_to_the_full_width_of_its_last_line(cx: &mut TestAppContext) {
        let (view, cx, _commands) = fixture(cx);
        cx.simulate_resize(size(px(1360.), px(860.)));
        view.update(cx, |w, _| {
            w.library.feeds.entry(7).or_default().receive(vec![Message {
                role: "diff".into(),
                text: format!("{}+{}end", "-a\n".repeat(1_000), "x\t世界".repeat(600)),
                ..Default::default()
            }]);
        });
        act(&view, cx, Act::Chat(Action::Chat));
        let expand = cx.debug_bounds("expand-msg-0").unwrap().center();
        cx.simulate_click(expand, Modifiers::none());
        let scroll = view.read_with(cx, |w, _| {
            w.feed().unwrap().expanded[&0]
                .scroll
                .0
                .borrow()
                .base_handle
                .clone()
        });
        let bounds = scroll.bounds();
        let max = scroll.max_offset();
        assert!(
            max.width > px(10_000.) && max.height > px(10_000.),
            "{max:?}"
        );
        assert!(cx.debug_bounds("output-0-line-1000").is_none());
        cx.simulate_click(
            point(bounds.right() + px(5.), bounds.bottom() - px(1.)),
            Modifiers::none(),
        );
        cx.simulate_click(
            point(bounds.right() - px(1.), bounds.bottom() + px(5.)),
            Modifiers::none(),
        );
        assert_eq!(scroll.offset(), point(-max.width, -max.height));
        let tail = cx.debug_bounds("output-0-line-1000").unwrap();
        assert!(bounds.contains(&point(tail.right() - px(10.), tail.center().y)));
    }
}
