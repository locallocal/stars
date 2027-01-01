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
        let open = self.feed().is_some_and(|f| f.expanded.contains(&i));
        let user = m.role == "user";
        let (name, tint) = match m.role.as_str() {
            "user" => ("你", GOLD),
            "assistant" => (agent.name, BLUE),
            "approval" => ("需要确认", GOLD),
            "tool" => ("工具", GREEN),
            "diff" => ("Diff", GREEN),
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
        if tool || m.text.chars().count() > 1400 {
            head = head.child(
                self.button(("expand-msg", i), Act::Chat(Action::Expand(i)), cx)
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
        let text = if open {
            m.text.clone()
        } else {
            cut(&m.text, 1400)
        };
        if m.role == "diff" || text.contains("~~~") || text.contains("```") {
            let mut code = m.role == "diff";
            for line in text.lines().take(500) {
                if line.starts_with("```") || line.starts_with("~~~") {
                    code = !code;
                    continue;
                }
                let c = if code && line.starts_with('+') {
                    GREEN
                } else if code && line.starts_with('-') {
                    RED
                } else {
                    MAIN
                };
                body = body.child(
                    div()
                        .typography(if code { Role::Code } else { Role::Body })
                        .when(code, |d| d.bg(rgb(CODE)))
                        .text_color(rgb(c))
                        .child(line.to_owned()),
                );
            }
        } else {
            body = body.child(
                div()
                    .typography(if tool { Role::Code } else { Role::Body })
                    .text_color(rgb(MAIN))
                    .child(text),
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
            .track_scroll(&f.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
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
                        .child(label("Terminal · 实时画面", MUTED, Role::Badge))
                        .child(
                            div()
                                .typography(Role::Code)
                                .text_color(rgb(SUB))
                                .child(output.to_owned()),
                        ),
                );
            }
        }
        let panel = col().size_full().min_w_0().overflow_hidden().child(cards);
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
        let empty = editor.text.is_empty() && self.marked.is_empty();
        let text = if empty {
            "输入消息，@ 文件，@# 符号…".ui_text().to_string()
        } else {
            let (l, r) = editor.text.split_at(editor.at);
            format!(
                "{l}{}{r}",
                if self.chat_focus {
                    format!("{}▏", self.marked)
                } else {
                    String::new()
                }
            )
        };
        editor_box = editor_box
            .child(
                div()
                    .id("compose-lines")
                    .min_h(px(44.))
                    .max_h(px(130.))
                    .overflow_y_scroll()
                    .track_scroll(&f.input_scroll)
                    .px(px(4.))
                    .py(px(4.))
                    .text_color(rgb(if empty { MUTED } else { MAIN }))
                    .typography(Role::Body)
                    .when(editor.all, |d| d.bg(rgb(0x29496a)))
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
