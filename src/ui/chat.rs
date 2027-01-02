mod body;
mod reply;
mod turns;
mod view;
use super::*;
use crate::redaction::redact;
use turns::{Entry, Turn};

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
    Details(usize, bool),
    CopyEntry(usize),
    CopyAnswer(usize),
    ToTask(usize),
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
    pub(super) viewport: Rc<single_line::Viewport>,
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
        self.viewport.reveal.set(true);
    }
    pub fn append(&mut self, value: &str) -> bool {
        if self.text.len() + value.len() + usize::from(!self.text.is_empty()) > 128 * 1024 {
            return false;
        }
        self.all = false;
        self.at = self.text.len();
        if !self.text.is_empty() {
            self.insert("\n")
        }
        self.insert(value);
        true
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
                self.all = !self.text.is_empty();
                self.viewport.reveal.set(true);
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
        self.viewport.reveal.set(true);
        true
    }
}

#[derive(Default)]
struct Expanded {
    scroll: UniformListScrollHandle,
    measured: Rc<Cell<Pixels>>,
    font_size: Cell<Pixels>,
}

#[derive(Default)]
pub(super) struct Feed {
    pub editor: Editor,
    pub sending: bool,
    entries: Vec<Entry>,
    turns: Vec<Turn>,
    next_id: usize,
    details: HashMap<usize, bool>,
    has_transcript: bool,
    terminal: std::cell::RefCell<Option<(std::sync::Weak<Frame>, SharedString)>>,
    pub(super) body: body::State,
    pub symbols: Vec<String>,
    expanded: HashMap<usize, Expanded>,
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
    // Terminal-only agents may redraw with every status tick. Copy the VT
    // grid once per new frame, without keeping a superseded grid alive.
    fn terminal_text(&self, frame: &Arc<Frame>) -> SharedString {
        let mut cached = self.terminal.borrow_mut();
        if let Some((source, text)) = &*cached
            && std::ptr::eq(source.as_ptr(), Arc::as_ptr(frame))
        {
            return text.clone();
        }
        let text = SharedString::from(frame.copy((0, 0), (frame.rows.len(), 1024)));
        *cached = Some((Arc::downgrade(frame), text.clone()));
        text
    }

    pub(super) fn clear_selection(&self) {
        self.body.clear_selection();
    }
    fn follow(&self) {
        if f32::from(self.scroll.max_offset().height + self.scroll.offset().y) < 64. {
            self.scroll.scroll_to_bottom();
        }
    }
}

impl Workspace {
    pub(super) fn is_chat(&self) -> bool {
        self.library.active().is_some_and(|s| s.link.chat)
    }
    pub(super) fn composing(&self) -> bool {
        self.dialog.active.is_none()
            && !self.obs.visible
            && self.deck.is_none()
            && self.inspector.preview.is_none()
            && self.is_chat()
            && (!self.split || self.chat_focus)
    }
    pub(super) fn feed(&self) -> Option<&Feed> {
        self.library.feeds.get(&self.library.current?)
    }
    pub(super) fn change_view(&mut self, chat: bool, split: bool) {
        self.inspector.park_preview();
        self.split = split;
        self.chat_focus = chat;
        self.terminal.selection = None;
        self.terminal.selected_text = None;
        self.marked.clear();
        let Some(id) = self.library.current else {
            return;
        };
        if let Some(s) = self.library.items.iter_mut().find(|s| s.id == id) {
            s.link.chat = chat;
            self.library.feeds.entry(id).or_default().clear_selection();
            self.send(Cmd::View(id, chat));
        }
    }
    pub(super) fn history(&mut self, id: i64) {
        self.dialog.active = None;
        let Some(s) = self.library.items.iter().find(|s| s.id == id) else {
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
    pub(super) fn stage_feedback(&mut self, text: &str) -> bool {
        let Some(id) = self
            .library
            .active()
            .filter(|s| s.agent != SHELL.id)
            .map(|s| s.id)
        else {
            self.error = Some("请先选择一个 Agent 会话".ui_text().to_string());
            return false;
        };
        let feed = self.library.feeds.entry(id).or_default();
        if !feed.editor.append(text) {
            self.error = Some("草稿已满，请缩短内容后重试".ui_text().to_string());
            return false;
        }
        feed.input_scroll.scroll_to_bottom();
        self.change_view(true, false);
        true
    }
    pub(super) fn can_insert_selection(&self) -> bool {
        if self.deck == Some(Deck::ProjectHome) {
            return self.home_coordinator().is_some();
        }
        self.library.active().is_some_and(|s| {
            s.agent != SHELL.id
                && s.pid.is_some()
                && self
                    .project
                    .as_ref()
                    .is_some_and(|project| project.root == s.root)
        })
    }
    pub(super) fn insert_browser_selection(&mut self) -> bool {
        if !self.can_insert_selection() {
            return false;
        }
        let Some(text) = self.inspector.picked.take() else {
            return false;
        };
        if self.stage_inspector_feedback(&text) {
            true
        } else {
            self.inspector.picked = Some(text);
            false
        }
    }
    pub(super) fn child_session(&mut self, kind: &str, agent: &str) {
        let (Some(s), Some(p)) = (self.library.active(), &self.project) else {
            return;
        };
        if p.root != s.root || agent == "shell" {
            self.error = Some("请先切换到来源项目".ui_text().to_string());
            return;
        }
        let mut records: Vec<_> = self
            .feed()
            .map(|f| f.cards().cloned().collect())
            .unwrap_or_default();
        if !records.iter().any(|m| m.role == "assistant")
            && let Some((a, b)) = self.terminal.selection
        {
            records.push(Message {
                role: "assistant".into(),
                text: self.library.frame().copy(a, b),
                ..Default::default()
            });
        }
        let prompt = crate::collaboration::package(s, p, &records, kind, &self.inspector.notes);
        let link = Link {
            profile: self.profile,
            parent: Some(s.id),
            kind: kind.into(),
            chat: true,
        };
        let root = p.root.clone();
        self.dialog.active = None;
        self.busy = true;
        self.send(Cmd::Branch(root, agent.to_owned(), link, prompt));
    }
    pub(super) fn chat_action(&mut self, a: Action, window: &mut Window, cx: &mut Cx) {
        use self::Action::*;
        self.dialog.active = None;
        let Some(id) = self.library.current else {
            self.inspector.park_preview();
            return;
        };
        match a {
            Chat => self.change_view(true, false),
            Terminal => self.change_view(false, false),
            Toggle => self.change_view(!self.is_chat(), false),
            Split => self.change_view(true, !self.split),
            Focus(chat) => self.chat_focus = chat,
            Restore => self.activate(id),

            Latest => self
                .library
                .feeds
                .entry(id)
                .or_default()
                .scroll
                .scroll_to_bottom(),
            Interrupt => self.input(Input::Key {
                name: "c".into(),
                ctrl: true,
                shift: false,
                alt: false,
            }),
            UseSelection => {
                if !self.can_insert_selection() {
                    self.error = Some(
                        "请先选择当前项目中运行的 Agent，选区将保留在浏览器中"
                            .ui_text()
                            .to_string(),
                    );
                } else {
                    self.insert_browser_selection();
                }
            }
            Copy(s) => cx.write_to_clipboard(ClipboardItem::new_string(s)),
            CopyEntry(key) => {
                if let Some(e) = self
                    .feed()
                    .and_then(|f| f.entries.iter().find(|e| e.id == key))
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(e.msg.text.clone()));
                }
            }
            CopyAnswer(key) | ToTask(key) => {
                if let Some(f) = self.feed()
                    && let Some(turn) = f.turns.iter().find(|t| t.id == key)
                {
                    let text = turn
                        .answer
                        .iter()
                        .map(|&i| f.entries[i].msg.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    if matches!(a, ToTask(_)) {
                        self.bots_action(bots::Action::NewTask(text), cx);
                    } else {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
            }
            Details(key, open) => {
                let f = self.library.feeds.entry(id).or_default();
                f.body.clear_selection();
                f.details.insert(key, open);
                if let Some(turn) = f.turns.iter().find(|t| t.id == key && t.standalone()) {
                    let entry = f.entries[turn.steps[0]].id;
                    if open {
                        f.expanded.entry(entry).or_default();
                    } else {
                        f.expanded.remove(&entry);
                    }
                }
            }
            Expand(i) => {
                let f = self.library.feeds.entry(id).or_default();
                f.body.clear_selection();
                if f.expanded.remove(&i).is_none() {
                    f.expanded.insert(i, Expanded::default());
                }
            }
            Pick(text) => {
                let f = self.library.feeds.entry(id).or_default();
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
            Insert(s) => {
                self.stage_feedback(&s);
            }
            Return => {
                let Some(parent) = self.library.active().and_then(|s| s.link.parent) else {
                    return;
                };
                let answer = self
                    .feed()
                    .and_then(|f| f.cards().rev().find(|m| m.role == "assistant"))
                    .map(|m| m.text.clone())
                    .or_else(|| {
                        self.terminal
                            .selection
                            .map(|(a, b)| self.library.frame().copy(a, b))
                    })
                    .unwrap_or_default();
                if answer.is_empty() {
                    self.error = Some(
                        "暂无可发回的回复。也可以在终端选中报告后发回。"
                            .ui_text()
                            .to_string(),
                    );
                    return;
                }
                let report = format!(
                    "【审查报告 · 会话 #{id}】\n{answer}\n请逐项核实，指出需要修复的内容和验证结果。"
                );
                self.history(parent);
                self.stage_feedback(&report);
            }
            Send => {
                if self.hosts.name(id).is_some() {
                    self.error = Some("请在目标终端核对当前连接并直接输入".ui_text().to_string());
                    cx.notify();
                    return;
                }
                if self
                    .library
                    .active()
                    .is_none_or(|s| s.pid.is_none() || s.agent == "shell")
                {
                    return;
                }
                let f = self.library.feeds.entry(id).or_default();
                if f.native_approval() {
                    self.error = Some("请在原生终端核对安全提示".ui_text().to_string());
                    return;
                }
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
                    prompt: Some("引用文件".ui_text()),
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

#[cfg(test)]
mod conversation_tests;
