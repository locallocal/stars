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
        let items: Vec<&str> = if self.deck == Some(Deck::ProjectHome) {
            let mut turns: Vec<_> = self
                .home_coordinator()
                .into_iter()
                .flat_map(|bot| {
                    self.bots
                        .project_jobs(&bot.root)
                        .filter(move |job| job.bot == bot.id)
                        .map(|job| job.goal.as_str())
                })
                .collect();
            turns.reverse();
            turns
        } else {
            self.feed()
                .into_iter()
                .flat_map(Feed::cards)
                .filter(|m| m.role == "user")
                .map(|m| m.text.as_str())
                .collect()
        };
        if items.is_empty() {
            list = list.child(
                div()
                    .typography(Role::Hint)
                    .text_color(rgb(MUTED))
                    .child("暂无提示词。发送后可在这里复制或填回本次会话的指令。".ui_text()),
            );
        }
        for (i, text) in items.into_iter().enumerate().rev() {
            list = list.child(
                col()
                    .bg(rgb(CODE))
                    .flex_shrink_0()
                    .rounded(px(8.))
                    .p(px(10.))
                    .gap(px(5.))
                    .child(div().typography(Role::Body).child(cut(text, 220)))
                    .child(
                        row()
                            .child(label(format!("#{}", i + 1), MUTED, Role::Key))
                            .child(grow())
                            .child(
                                self.button(
                                    ("refill", i),
                                    Act::Chat(Action::Insert(text.to_owned())),
                                    cx,
                                )
                                .debug_selector(move || format!("inspector-refill-{i}"))
                                .tooltip(layout::hint("填回输入框".into(), None))
                                .child(label(
                                    "填回",
                                    GOLD,
                                    Role::Body,
                                )),
                            )
                            .child(
                                self.button(
                                    ("cp-prompt", i),
                                    Act::Chat(Action::Copy(text.to_owned())),
                                    cx,
                                )
                                .tooltip(layout::hint("复制提示词".into(), None))
                                .child(icon("copy", SUB, 13.)),
                            ),
                    ),
            );
        }
        col().flex_1().min_h_0().child(list)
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
        let terminal = if s.pid.is_some()
            && !self.split
            && !f.has_transcript
            && let Some(frame) = self.library.frames.get(&s.id)
        {
            let output = f.terminal_text(frame);
            (!output.trim().is_empty()).then(|| {
                col()
                    .min_w_0()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(7.))
                    .bg(rgb(CODE))
                    .child(label("终端 · 实时画面", MUTED, Role::Badge))
                    .child(
                        div()
                            .typography(Role::Code)
                            .text_color(rgb(SUB))
                            .child(output),
                    )
            })
        } else {
            None
        };
        if f.turns.is_empty() {
            cards = cards.child(
                col()
                    .gap(px(8.))
                    .py(px(8.))
                    .child(row().gap(px(9.)).child(agent.icon(16.)).child(label(
                        agent.name,
                        MAIN,
                        Role::Heading,
                    )))
                    .child(terminal.unwrap_or_else(|| {
                        div().typography(Role::Hint).text_color(rgb(SUB)).child(
                            if s.pid.is_some() {
                                "等待原生日志。终端输出和提示会同步显示在下方。".ui_text()
                            } else {
                                "未找到可回看的对话，可重新启动进程。".ui_text()
                            },
                        )
                    })),
            );
        } else {
            let mut terminal = terminal;
            for t in &f.turns {
                if let Some(prompt) = t.prompt {
                    cards = cards.child(self.prompt_card(f, &f.entries[prompt], w, cx));
                }
                let latest = f.turns.last().is_some_and(|last| last.id == t.id);
                if t.preview().is_some() || latest && s.pid.is_some() {
                    let preview = if latest { terminal.take() } else { None };
                    cards = cards.child(self.reply_card(f, t, s, preview, w, cx));
                }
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
                        .tooltip(layout::hint(title.into(), None))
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
            .border_color(rgb(if self.chat_focus { GOLD } else { LINE }))
            .bg(self.background_options().chat_surface())
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|ws, _, _, cx| {
                    if let Some(feed) = ws.feed() {
                        feed.clear_selection();
                    }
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
            let suggestion = SharedString::from(x.clone());
            editor_box = editor_box.child(
                self.button(("suggest", i), Act::Chat(Action::Pick(x)), cx)
                    .tooltip(layout::hint(suggestion.clone(), None))
                    .h(Role::Code.line_height() + px(6.))
                    .child(label(suggestion, SUB, Role::Code).min_w_0().truncate()),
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
                                let f = w.library.feeds.entry(id).or_default();
                                f.clear_selection();
                                f.editor.click_at(index(e.position), e.click_count);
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
                    .child(
                        self.glyph("attach", "plus", Act::Chat(Action::Attach), cx)
                            .debug_selector(|| "chat-attach".into())
                            .tooltip(layout::hint("引用本机文件".into(), None)),
                    )
                    .child(
                        self.button("mention", Act::Chat(Action::Insert("@".into())), cx)
                            .debug_selector(|| "chat-mention".into())
                            .tooltip(layout::hint("引用文件或符号".into(), None))
                            .child(label("@", BLUE, Role::Body)),
                    )
                    .child(
                        self.glyph("latest", "down", Act::Chat(Action::Latest), cx)
                            .debug_selector(|| "chat-latest".into())
                            .tooltip(layout::hint("回到底部".into(), None)),
                    )
                    .child(grow())
                    .when(!short, |d| d.child(label("⇧↵ 换行", MUTED, Role::Key)))
                    .child(
                        self.button("stop-chat", Act::Chat(Action::Interrupt), cx)
                            .debug_selector(|| "stop-chat".into())
                            .tooltip(layout::hint("中断当前操作".into(), None))
                            .child(label("中断", SUB, Role::Body)),
                    )
                    .child(
                        self.button("send-chat", Act::Chat(Action::Send), cx)
                            .debug_selector(|| "send-chat".into())
                            .tooltip(layout::hint("发送消息".into(), focused.then(|| "↵".into())))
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
