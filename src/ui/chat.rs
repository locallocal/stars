use super::*;
use crate::telemetry::redact;

#[derive(Clone)]
pub(super) enum Action {
    Terminal,
    Chat,
    Toggle,
    Split,
    Focus(bool),
    Send,
    Attach,
    Insert(String),
    Pick(String),
    Copy(String),
    Expand(usize),
    Return,
    Interrupt,
    UseSelection,
    Latest,
    Restore,
}

#[derive(Default)]
pub(super) struct Editor {
    pub text: String,
    pub at: usize,
    pub all: bool,
}
impl Editor {
    pub fn insert(&mut self, value: &str) {
        if value.len() > 128 * 1024 {
            return;
        }
        if self.all {
            *self = Self::default();
        }
        let value: String = value
            .chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
            .map(|ch| if ch == '\t' { ' ' } else { ch })
            .collect();
        if self.text.len() + value.len() > 128 * 1024 {
            return;
        }
        self.text.insert_str(self.at, &value);
        self.at += value.len();
    }
    pub fn append(&mut self, value: &str) {
        if self.text.len() + value.len() + 1 > 128 * 1024 {
            return;
        }
        self.all = false;
        self.at = self.text.len();
        if !self.text.is_empty() {
            self.insert("\n")
        }
        self.insert(value);
    }
    pub fn mention(&self) -> Option<&str> {
        self.text[..self.at]
            .rsplit(char::is_whitespace)
            .next()?
            .strip_prefix('@')
    }
    pub fn edit(&mut self, key: &str, cmd: bool) -> bool {
        let prev = self.text[..self.at]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.at
            + self.text[self.at..]
                .chars()
                .next()
                .map_or(0, |c| c.len_utf8());
        match key {
            "a" if cmd => {
                self.all = true;
                return true;
            }
            "backspace" | "delete" if self.all => *self = Self::default(),
            "backspace" => {
                let left = if cmd { 0 } else { prev };
                self.text.replace_range(left..self.at, "");
                self.at = left;
            }
            "delete" => {
                self.text.replace_range(self.at..next, "");
            }
            "left" if cmd || self.all => self.at = 0,
            "right" if cmd || self.all => self.at = self.text.len(),
            "left" => self.at = prev,
            "right" => self.at = next,
            "home" => self.at = 0,
            "end" => self.at = self.text.len(),
            _ => return false,
        }
        self.all = false;
        true
    }
}

#[derive(Default)]
pub(super) struct Feed {
    pub editor: Editor,
    pub sending: bool,
    history: Vec<Message>,
    pending: Vec<Message>,
    events: Vec<Message>,
    pub symbols: Vec<String>,
    expanded: HashSet<usize>,
    scroll: ScrollHandle,
    pub input_scroll: ScrollHandle,
}
impl Feed {
    pub fn restart(&mut self) {
        let editor = std::mem::take(&mut self.editor);
        *self = Self {
            editor,
            ..Default::default()
        };
    }
    fn follow(&self) {
        if f32::from(self.scroll.max_offset().height + self.scroll.offset().y) < 64. {
            self.scroll.scroll_to_bottom();
        }
    }
    pub fn receive(&mut self, messages: Vec<Message>) {
        self.follow();
        let overlap = (0..=self.history.len().min(messages.len()))
            .rev()
            .find(|&size| self.history[self.history.len() - size..] == messages[..size])
            .unwrap_or(0);
        for m in messages.iter().skip(overlap).filter(|m| m.role == "user") {
            if let Some(index) = self
                .pending
                .iter()
                .position(|p| p.text.split_whitespace().eq(m.text.split_whitespace()))
            {
                self.pending.remove(index);
            }
        }
        self.history = messages;
    }
    pub fn add_prompt(&mut self, text: String) {
        self.pending.push(Message {
            role: "user".into(),
            text: redact(&text),
            ..Default::default()
        });
        if self.pending.len() > 48 {
            self.pending.remove(0);
        }
        self.scroll.scroll_to_bottom();
    }
    pub fn hook(&mut self, m: Message) {
        self.follow();
        if self.events.len() >= 40 {
            self.events.remove(0);
        }
        self.events.push(m);
    }
    pub(super) fn cards(&self) -> impl DoubleEndedIterator<Item = &Message> {
        self.history.iter().chain(&self.pending).chain(&self.events)
    }
}

impl Workspace {
    pub(super) fn is_chat(&self) -> bool {
        self.active().is_some_and(|s| s.link.chat)
    }
    pub(super) fn composing(&self) -> bool {
        self.dialog.is_none()
            && !self.obs.visible
            && self.deck.is_none()
            && self.preview.is_none()
            && self.is_chat()
            && (!self.split || self.chat_focus)
    }
    pub(super) fn feed(&self) -> Option<&Feed> {
        self.feeds.get(&self.current?)
    }
    pub(super) fn change_view(&mut self, chat: bool, split: bool) {
        self.preview = None;
        self.pending = None;
        self.split = split;
        self.chat_focus = chat;
        self.select = None;
        self.marked.clear();
        let Some(id) = self.current else { return };
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            s.link.chat = chat;
            self.feeds.entry(id).or_default();
            self.send(Cmd::View(id, chat));
        }
    }
    pub(super) fn history(&mut self, id: i64) {
        self.dialog = None;
        let Some(s) = self.sessions.iter().find(|s| s.id == id) else {
            return;
        };
        let root = s.root.clone();
        let load = s.pid.is_none() && s.metrics.transcript.is_some();
        if self.root() != Some(root.clone()) {
            self.send(Cmd::Inspect(root));
        }
        self.switch(Some(id));
        self.change_view(true, false);
        if load {
            self.send(Cmd::History(id));
        }
    }
    pub(super) fn stage_feedback(&mut self, text: String) {
        let Some(id) = self.active().filter(|s| s.agent != "shell").map(|s| s.id) else {
            self.error = Some("请先选择一个 Agent 会话".into());
            return;
        };
        self.change_view(true, false);
        let feed = self.feeds.entry(id).or_default();
        if feed.editor.text.len() + text.len() + 1 > 128 * 1024 {
            self.error = Some("草稿已满，请缩短内容后重试".into());
            return;
        }
        feed.editor.append(&text);
        feed.input_scroll.scroll_to_bottom();
    }
    pub(super) fn child_session(&mut self, kind: &str, agent: &str) {
        let (Some(s), Some(p)) = (self.active(), &self.project) else {
            return;
        };
        if p.root != s.root || agent == "shell" {
            self.error = Some("请先切换到来源工作树".into());
            return;
        }
        let mut records: Vec<_> = self
            .feed()
            .map(|f| f.cards().cloned().collect())
            .unwrap_or_default();
        if !records.iter().any(|m| m.role == "assistant")
            && let Some((a, b)) = self.select
        {
            records.push(Message {
                role: "assistant".into(),
                text: self.frame.copy(a, b),
                ..Default::default()
            });
        }
        let prompt = crate::collaboration::package(s, p, &records, kind, &self.notes);
        let link = Link {
            profile: self.profile,
            parent: Some(s.id),
            kind: kind.into(),
            chat: true,
        };
        let root = p.root.clone();
        self.dialog = None;
        self.busy = true;
        self.send(Cmd::Branch(root, agent.to_owned(), link, prompt));
    }
    pub(super) fn chat_action(&mut self, a: Action, window: &mut Window, cx: &mut Cx) {
        use self::Action::*;
        self.dialog = None;
        let Some(id) = self.current else {
            self.preview = None;
            return;
        };
        match a {
            Chat => self.change_view(true, false),
            Terminal => self.change_view(false, false),
            Toggle => self.change_view(!self.is_chat(), false),
            Split => self.change_view(true, !self.split),
            Focus(chat) => self.chat_focus = chat,
            Restore => self.activate(id),

            Latest => self.feeds.entry(id).or_default().scroll.scroll_to_bottom(),
            Interrupt => self.input(Input::Key {
                name: "c".into(),
                ctrl: true,
                shift: false,
                alt: false,
            }),
            UseSelection => {
                if self
                    .active()
                    .is_none_or(|s| s.agent == "shell" || s.pid.is_none())
                {
                    self.error = Some("请先选择正在运行的 Agent，选区将保留在 Browser 中".into());
                    return;
                }
                if let Some(text) = self.picked.take() {
                    self.stage_feedback(text)
                }
            }
            Copy(s) => cx.write_to_clipboard(ClipboardItem::new_string(s)),
            Expand(i) => {
                let f = self.feeds.entry(id).or_default();
                if !f.expanded.remove(&i) {
                    f.expanded.insert(i);
                }
            }
            Pick(text) => {
                let f = self.feeds.entry(id).or_default();
                if let Some(q) = f.editor.mention() {
                    let start = f.editor.at - q.len() - 1;
                    f.editor.text.replace_range(start..f.editor.at, "");
                    f.editor.at = start;
                }
                let symbol = f.symbols.contains(&text);
                f.symbols.clear();
                self.chat_focus = true;
                if symbol {
                    f.editor.insert(&format!("{text} "));
                } else if let Some(root) = self.root() {
                    self.send(Cmd::Files(
                        root,
                        id,
                        vec![PathBuf::from(text.trim_start_matches('@'))],
                    ));
                }
            }
            Insert(s) => self.stage_feedback(s),
            Return => {
                let Some(parent) = self.active().and_then(|s| s.link.parent) else {
                    return;
                };
                let answer = self
                    .feed()
                    .and_then(|f| f.cards().rev().find(|m| m.role == "assistant"))
                    .map(|m| m.text.clone())
                    .or_else(|| self.select.map(|(a, b)| self.frame.copy(a, b)))
                    .unwrap_or_default();
                if answer.is_empty() {
                    self.error = Some("还没有可回传的回复。也可以在终端选中报告后回传。".into());
                    return;
                }
                let report = format!(
                    "【审查报告 · 会话 #{id}】\n{answer}\n请逐项核实，指出需要修复的内容和验证结果。"
                );
                self.history(parent);
                self.stage_feedback(report);
            }
            Send => {
                if self.hosts.name(id).is_some() {
                    self.error = Some("请在目标终端核对当前连接并直接输入".into());
                    cx.notify();
                    return;
                }
                if self
                    .active()
                    .is_none_or(|s| s.pid.is_none() || s.agent == "shell")
                {
                    return;
                }
                let f = self.feeds.entry(id).or_default();
                if f.sending || f.editor.text.trim().is_empty() {
                    return;
                }
                f.sending = true;
                let text = f.editor.text.clone();
                let notes = self.note_payload(id, &text);
                self.send(Cmd::Deliver(id, text, notes));
            }
            Attach => {
                let Some(root) = self.root() else { return };
                let request = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: Some("引用文件".into()),
                });
                cx.spawn(async move |weak, cx| {
                    if let Ok(Ok(Some(files))) = request.await {
                        let _ = weak.update(cx, |w, cx| {
                            w.send(Cmd::Files(root, id, files));
                            cx.notify();
                        });
                    }
                })
                .detach();
                self.focus.focus(window);
            }
        }
    }
    pub(super) fn suggestions(&self) -> Vec<String> {
        let Some(f) = self.feed() else { return vec![] };
        let Some(q) = f.editor.mention() else {
            return vec![];
        };
        if q.starts_with('#') {
            return f.symbols.iter().take(5).cloned().collect();
        }
        let Some(project) = &self.project else {
            return vec![];
        };
        let q = q.to_lowercase();
        project
            .files
            .iter()
            .filter(|p| p.to_lowercase().contains(&q))
            .take(5)
            .map(|s| format!("@{s}"))
            .collect()
    }
    pub(super) fn prompts(&self, cx: &Cx) -> Div {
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
                    .text_color(rgb(MUTED))
                    .child("暂无提示词。发送后可在这里复制或填回本次会话的指令。"),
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
                    .child(div().text_size(px(12.)).child(cut(&m.text, 220)))
                    .child(
                        row()
                            .child(mono(format!("#{}", i + 1), MUTED, 11.))
                            .child(grow())
                            .child(
                                self.button(
                                    ("refill", i),
                                    Act::Chat(Action::Insert(m.text.clone())),
                                    cx,
                                )
                                .child(label("填回", GOLD, 11.)),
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
    fn bubble(&self, i: usize, m: &Message, wide: bool, cx: &Cx) -> Div {
        let tool = matches!(m.role.as_str(), "diff" | "tool");
        let open = self.feed().is_some_and(|f| f.expanded.contains(&i));
        let user = m.role == "user";
        let (name, tint) = match m.role.as_str() {
            "user" => ("你", GOLD),
            "assistant" => (
                self.active().map_or("Agent", |s| preset(&s.agent).name),
                BLUE,
            ),
            "approval" => ("需要确认", GOLD),
            "tool" => ("Tool", GREEN),
            "diff" => ("Diff", GREEN),
            _ => ("事件", SUB),
        };
        let mut head = row()
            .gap(px(7.))
            .child(label(name, tint, 11.).font_weight(FontWeight::SEMIBOLD))
            .child(label(cut(&m.title, if wide { 55 } else { 18 }), SUB, 11.).truncate())
            .child(grow());
        if let Some(ms) = m.elapsed_ms {
            head = head.child(mono(format!("{ms} ms"), MUTED, 10.));
        }
        if tool || m.text.chars().count() > 1400 {
            head = head.child(
                self.button(("expand-msg", i), Act::Chat(Action::Expand(i)), cx)
                    .h(px(20.))
                    .child(label(if open { "收起" } else { "展开" }, BLUE, 11.)),
            );
        }
        head = head.child(
            self.button(("copy-msg", i), Act::Chat(Action::Copy(m.text.clone())), cx)
                .px(px(4.))
                .h(px(20.))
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
                d.mr(px(if wide { 35. } else { 2. }))
                    .bg(rgb(if tool { CODE } else { SURFACE }))
            })
            .border_1()
            .border_color(rgb(if m.role == "approval" {
                0x835e2e
            } else {
                BORDER
            }))
            .child(head);
        if tool && !open {
            return body
                .child(mono(cut(m.text.lines().next().unwrap_or(""), 100), MUTED, 11.).truncate());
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
                        .text_size(px(12.))
                        .when(code, |d| d.bg(rgb(CODE)).font_family(MONO))
                        .text_color(rgb(c))
                        .child(line.to_owned()),
                );
            }
        } else {
            body = body.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .text_color(rgb(MAIN))
                    .when(tool, |d| d.font_family(MONO))
                    .child(text),
            );
        }
        if m.role == "approval" && self.active().is_some_and(|s| s.pid.is_some()) {
            body = body.child(
                self.button(("approve", i), Act::Chat(Action::Terminal), cx)
                    .bg(rgb(RAISED))
                    .child(label("在原生终端核对并审批 →", GOLD, 12.)),
            );
        }
        body
    }
    pub(super) fn chat_panel(&self, w: f32, cx: &Cx) -> AnyElement {
        let Some(s) = self.active() else {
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
        if f.cards().next().is_none() {
            cards = cards.child(
                col()
                    .gap(px(8.))
                    .py(px(8.))
                    .child(
                        row()
                            .gap(px(9.))
                            .child(icon(preset(&s.agent).id, preset(&s.agent).color, 18.))
                            .child(label(preset(&s.agent).name, MAIN, 15.)),
                    )
                    .child(div().text_color(rgb(SUB)).child(if s.pid.is_some() {
                        "等待原生日志。终端输出和提示会同步显示在下方。".ui_text()
                    } else {
                        "未找到可回看的对话，可重新启动进程。".ui_text()
                    })),
            );
        }
        for (i, m) in f.cards().enumerate() {
            cards = cards.child(self.bubble(i, m, w >= 530., cx));
        }
        if s.pid.is_some()
            && (!f.history.iter().any(|m| m.role == "assistant") || s.metrics.status == "等待输入")
            && !self.split
        {
            let preview = self.frame.copy((0, 0), (self.frame.rows.len(), 1024));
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
                        .child(label("Terminal · 实时画面", MUTED, 11.))
                        .child(
                            div()
                                .font_family(MONO)
                                .text_size(px(12.))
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
                        .child(label(title, GOLD, 12.)),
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
            .bg(rgb(SURFACE))
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|ws, _, _, cx| {
                    ws.chat_focus = true;
                    cx.notify();
                }),
            )
            .on_drop(cx.listener(|ws, paths: &ExternalPaths, _, cx| {
                if let (Some(id), Some(root)) = (ws.current, ws.root()) {
                    ws.send(Cmd::Files(root, id, paths.paths().to_vec()));
                    cx.notify();
                }
            }));
        for (i, x) in self.suggestions().into_iter().enumerate() {
            editor_box = editor_box.child(
                self.button(("suggest", i), Act::Chat(Action::Pick(x.clone())), cx)
                    .h(px(24.))
                    .child(label(x, SUB, 12.).truncate()),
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
                    .line_height(px(20.))
                    .when(editor.all, |d| d.bg(rgb(0x29496a)))
                    .child(text),
            )
            .child(
                row()
                    .gap(px(3.))
                    .child(self.glyph("attach", "plus", Act::Chat(Action::Attach), cx))
                    .child(
                        self.button("mention", Act::Chat(Action::Insert("@".into())), cx)
                            .child(label("@", BLUE, 13.)),
                    )
                    .child(self.glyph("latest", "down", Act::Chat(Action::Latest), cx))
                    .child(grow())
                    .when(!short, |d| d.child(label("⇧↵ 换行", MUTED, 11.)))
                    .child(
                        self.button("stop-chat", Act::Chat(Action::Interrupt), cx)
                            .child(label("中断", SUB, 12.)),
                    )
                    .child(
                        self.button("send-chat", Act::Chat(Action::Send), cx)
                            .bg(rgb(if empty { RAISED } else { GOLD }))
                            .child(label(
                                if f.sending { "发送中" } else { "发送 ↵" },
                                if empty { MUTED } else { CODE },
                                12.,
                            )),
                    ),
            );
        panel.child(editor_box).into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::Editor;
    #[test]
    fn unicode_editing_and_selection_keep_boundaries() {
        let mut e = Editor::default();
        e.insert("改动🌟");
        e.edit("left", false);
        e.edit("backspace", false);
        e.insert("写");
        assert_eq!(e.text, "改写🌟");
        e.edit("a", true);
        e.insert("@#main");
        assert_eq!(e.mention(), Some("#main"));
    }
}
