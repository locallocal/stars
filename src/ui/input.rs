//! Keyboard routing and IME composition for the focused workspace.
mod fields;
mod terminal;
use super::chat::Action as Chat;
use super::settings::shortcuts::Binding;
use super::*;
use std::ops::Range;
#[derive(Default)]
pub(super) struct State {
    pub(super) font: SharedString,
    cell: crate::terminal_settings::CellSize,
    pub(super) bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(super) last_size: Rc<Cell<(u16, u16)>>,
    pub(super) selection: Option<(Position, Position)>,
    // A live terminal can repaint between mouse-up and the context click.
    pub(super) selected_text: Option<String>,
    pub(super) selecting: bool,
    pub(super) wheel: f32,
}

impl Workspace {
    // Entering a project terminal changes the input target without changing
    // the selected ordinary session. Discard coordinates from the previous PTY.
    pub(super) fn reset_terminal_input(&mut self) {
        self.terminal.last_size.set((0, 0));
        self.terminal.selection = None;
        self.terminal.selected_text = None;
        self.terminal.selecting = false;
        self.terminal.wheel = 0.;
        self.marked.clear();
    }

    pub(super) fn input(&mut self, event: Input) {
        if let Some(session) = self.terminal_session().filter(|s| s.pid.is_some()) {
            let id = session.id;
            self.terminal.selection = None;
            self.terminal.selected_text = None;
            self.send(Cmd::Input(id, event));
        }
    }
    fn typed(&mut self, text: &str) {
        if self.bot_editor_open() {
            self.edit_bot_name(text);
        } else if matches!(self.dialog.active, Some(Dialog::Field(..))) {
            self.dialog.form.insert(text);
        } else if matches!(self.dialog.active, Some(Dialog::Note)) {
            self.inspector
                .note_ui
                .draft
                .insert_limited(text, 2000, true);
        } else if matches!(self.dialog.active, Some(Dialog::Quick)) {
            self.quick_text(text);
        } else if matches!(self.dialog.active, Some(Dialog::Budget(_))) {
            self.dialog.budget.insert(text);
        } else if self
            .dialog
            .active
            .as_ref()
            .is_some_and(Dialog::single_field)
        {
            self.dialog.form.insert_limited(text, 4096, false);
            self.dialog.index = 0;
        } else if self.dialog.active.is_some() {
            // An overlay must not edit a search field in the underlying page.
        } else if self.deck == Some(Deck::Settings) {
            self.settings_text(text);
        } else if self.host_editor_active() {
            self.host_text(text);
        } else if !self.on_workspace() && !self.project_terminal_visible() {
            // The IME may commit after navigation. Never type into a parked PTY.
        } else if self.composing() {
            if let Some(id) = self.library.current {
                let f = self.library.feeds.entry(id).or_default();
                f.clear_selection();
                if !f.editor.all && f.editor.text.len() + text.len() > 131072 || text.len() > 131072
                {
                    self.error = Some("输入内容超过 128 KiB".ui_text().to_string());
                    return;
                }
                f.editor.insert(text);
                f.symbols.clear();
                if let Some(q) = f
                    .editor
                    .mention()
                    .filter(|v| v.starts_with('#'))
                    .map(str::to_owned)
                    && let Some(p) = self.project.clone()
                {
                    self.send(Cmd::Symbols(p, q, id));
                }
            }
        } else if self.dialog.active.is_none()
            && self.inspector.preview.is_none()
            && !text.is_empty()
        {
            self.input(Input::Text(text.into()));
        }
    }
    pub(super) fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Cx) {
        if self.caret.restart() {
            cx.notify();
        }
        let k = &event.keystroke;
        let key = k.key.as_str();
        if key == "escape" && self.layout.peek.is_open() {
            self.layout.peek.close();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let m = k.modifiers;
        let cmd = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        if !self.marked.is_empty() && !cmd {
            return;
        }
        if self.dropdown.is_some() {
            self.dropdown_key(key, window, cx);
            cx.stop_propagation();
            return;
        }
        if self.bot_editor_locked() {
            cx.stop_propagation();
            return;
        }
        // The project composer uses the same input state as a modal.
        // Let navigation preserve the draft before opening the launcher.
        let project_agent = self.deck == Some(Deck::ProjectAgent);
        if self.project_composing() && self.marked.is_empty() {
            let action = match self.settings.prefs.shortcuts.resolve(k) {
                Some(Binding::New | Binding::Quick) => Some(Act::New),
                Some(Binding::Drawer) => Some(Act::ToggleDrawer),
                Some(Binding::Chat) if project_agent => Some(Act::Chat(Chat::Toggle)),
                Some(Binding::Close) if project_agent => Some(Act::Deck(Some(Deck::ProjectHome))),
                None if project_agent && key == "escape" => Some(Act::Deck(None)),
                _ => None,
            };
            if let Some(action) = action {
                self.apply(action, window, cx);
                cx.stop_propagation();
                return;
            }
        }
        if self.dialog.active.is_some() {
            let handled = match self.dialog.active {
                Some(Dialog::Field(..)) => self.dialog.form.edit(key, cmd),
                Some(Dialog::Budget(_)) => self.dialog.budget.edit_key(key, cmd, m.control, cx),
                Some(Dialog::Space(ref form)) if form.project() && key == "tab" => {
                    self.toggle_project_field();
                    true
                }
                Some(Dialog::Note) => self.inspector.note_ui.draft.edit_key(key, cmd, cx),
                Some(ref d) if d.single_field() => {
                    let handled = self.dialog.form.edit_key(key, cmd, cx);
                    if handled && matches!(key, "backspace" | "delete" | "x") {
                        self.dialog.index = 0;
                    }
                    handled
                }
                // Windows can report printable AltGr input as Ctrl+Alt.
                Some(Dialog::Quick) if m.control && m.alt && k.key_char.is_some() => return,
                Some(Dialog::Quick) => self.quick_key(k, window, cx),
                _ => false,
            };
            if handled {
                if self.bot_editor_open() {
                    self.reveal_bot_name();
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            match key {
                "escape" => self.apply(Act::Dismiss, window, cx),
                "enter"
                    if m.shift
                        && matches!(self.dialog.active, Some(Dialog::Note | Dialog::Field(..))) =>
                {
                    self.typed("\n")
                }
                "enter" => self.apply(Act::Submit, window, cx),
                "c" | "x" if cmd && matches!(self.dialog.active, Some(Dialog::Field(..))) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.dialog.form.text.clone()));
                    if key == "x" && self.dialog.form.all {
                        self.dialog.form = Default::default();
                    }
                }
                "tab" if matches!(self.dialog.active, Some(Dialog::Jump)) => {
                    self.apply(Act::JumpFilter, window, cx)
                }
                "down" | "up" if matches!(self.dialog.active, Some(Dialog::Jump)) => {
                    let n = self.results().len().max(1);
                    self.dialog.index =
                        (self.dialog.index + if key == "up" { n - 1 } else { 1 }) % n;
                }
                "v" if cmd => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        self.typed(&t);
                    }
                }
                "u" if m.control
                    && self
                        .dialog
                        .active
                        .as_ref()
                        .is_some_and(Dialog::single_field) =>
                {
                    self.dialog.form = Default::default();
                    self.dialog.index = 0;
                }
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.bot_confirming() {
            if key == "escape" {
                self.apply(Act::Bots(bots::Action::Cancel), window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.deck == Some(Deck::Settings) {
            self.settings_key(k, cmd, window, cx);
            return;
        }
        let binding = self.settings.prefs.shortcuts.resolve(k);
        if self.panes.parent.is_some() {
            if binding == Some(Binding::Close) {
                self.pane_action(panes::Action::Dock, window, cx);
                cx.stop_propagation();
                return;
            }
            if binding.is_some() || (cmd && !matches!(key, "v" | "c")) {
                return;
            }
        }
        if key == "," && m == Modifiers::secondary_key() {
            cx.stop_propagation();
            self.apply(settings::open(), window, cx);
            return;
        }
        // Allow workspace navigation and quick launch from tool pages.
        let sidebar_shortcut = matches!(
            binding,
            Some(
                Binding::Side
                    | Binding::New
                    | Binding::Quick
                    | Binding::Dashboard
                    | Binding::Jump
                    | Binding::Cycle
                    | Binding::Open
            )
        );
        let project_preview = self.on_project() && self.inspector.preview.is_some();
        let inspector_shortcut = self.on_project()
            && matches!(
                binding,
                Some(Binding::Drawer | Binding::Refresh | Binding::Shell)
            )
            || project_preview && matches!(binding, None | Some(Binding::Close));
        // Project terminals accept PTY input, but never ordinary session
        // shortcuts such as handoff, review, splitting or detaching a pane.
        let agent_input = project_agent
            && match binding {
                Some(Binding::Chat | Binding::Close) => true,
                None => self.terminal_session().is_some(),
                _ => false,
            };
        if !self.on_workspace() && !sidebar_shortcut && !inspector_shortcut && !agent_input {
            if self.host_editor_active() {
                if self.host_input_key(k, cx) {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                // Printable keys must reach the platform input method.
                if key != "escape" {
                    return;
                }
            }
            if self.obs.visible {
                self.obs_key(key, cx);
            } else if key == "escape" {
                if self.deck == Some(Deck::ProjectHome) && self.back_from_project_panel() {
                    cx.notify();
                } else {
                    self.apply(Act::Deck(None), window, cx);
                }
            }
            cx.stop_propagation();
            return;
        }
        // AltGr can be delivered as Ctrl+Alt plus a printable key.
        if self.editing_file() && m.control && m.alt && k.key_char.is_some() {
            return;
        }
        if self.composing()
            && let Some(feed) = self.feed()
        {
            if cmd
                && key == "c"
                && let Some(text) = feed.body.selected_text()
            {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                cx.stop_propagation();
                return;
            }
            if key != "c" {
                feed.clear_selection();
            }
        }
        if self.source_key(key, cmd, m.shift, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Some(preview) = self.inspector.preview.as_mut()
            && m == Modifiers::secondary_key()
            && key == "a"
        {
            preview.select_all(preview.diff && self.inspector.note_ui.split);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let action = if let Some(binding) = binding {
            Some(match binding {
                Binding::Chat => Act::Chat(Chat::Toggle),
                Binding::Handoff => Act::Modal(Dialog::Branch("handoff")),
                Binding::Review => Act::Modal(Dialog::Branch("review")),
                Binding::Dashboard => Act::Dashboard,
                Binding::Open => Act::Open,
                Binding::Split | Binding::Stack => {
                    Act::Pane(panes::Action::Split(binding == Binding::Stack))
                }
                Binding::Detach => Act::Pane(panes::Action::Detach),
                Binding::Close if project_preview => Act::Back,
                Binding::Close if project_agent => Act::Deck(Some(Deck::ProjectHome)),
                Binding::Close if self.panes.multi() => Act::Pane(panes::Action::Close),
                Binding::Close if self.inspector.preview.is_some() => Act::Back,
                Binding::Close => Act::Close(self.library.current),
                Binding::Drawer => Act::ToggleDrawer,
                Binding::Side => Act::ToggleSide,
                Binding::New | Binding::Quick => Act::New,
                Binding::Shell if self.project.is_none() => Act::Open,
                Binding::Shell => Self::launch_on(self.launch_target(), "shell"),
                Binding::Cycle => Act::Cycle,
                Binding::Jump => Act::Modal(Dialog::Jump),
                Binding::Refresh => Act::Refresh,
            })
        } else if cmd
            && key == "c"
            && (self.terminal.selection.is_some() || self.inspector.preview.is_some())
        {
            Some(Act::Copy)
        } else if key == "escape" && self.inspector.preview.is_some() {
            Some(Act::Back)
        } else if key == "escape" && self.error.is_some() && !project_agent {
            Some(Act::Acknowledge)
        } else if m.control && key == "c" && self.terminal.selection.is_some() {
            Some(Act::Copy)
        } else {
            None
        };
        if let Some(a) = action {
            cx.stop_propagation();
            self.apply(a, window, cx);
            return;
        }
        if self.inspector.preview.is_some() {
            return;
        }
        if self.composing()
            && let Some(id) = self.library.current
        {
            match key {
                "enter" if m.shift => self.typed("\n"),
                "enter" => self.apply(Act::Chat(Chat::Send), window, cx),
                "v" if cmd => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        self.typed(&t)
                    }
                }
                "c" | "x" if cmd => {
                    let f = self.library.feeds.entry(id).or_default();
                    cx.write_to_clipboard(ClipboardItem::new_string(crate::redaction::redact(
                        &f.editor.text,
                    )));
                    if key == "x" && f.editor.all {
                        f.editor = Default::default();
                    }
                }
                "tab" => {
                    if let Some(first) = self.suggestions().into_iter().next() {
                        self.apply(Act::Chat(Chat::Pick(first)), window, cx)
                    }
                }
                "escape" => self.input(Input::Key {
                    name: "escape".into(),
                    ctrl: false,
                    alt: false,
                    shift: false,
                }),
                "c" if m.control => self.apply(Act::Chat(Chat::Interrupt), window, cx),
                _ => {
                    if !self
                        .library
                        .feeds
                        .entry(id)
                        .or_default()
                        .editor
                        .edit(key, cmd)
                    {
                        return;
                    }
                }
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if cmd && key == "v" {
            if let Some(id) = self
                .terminal_session()
                .filter(|s| s.pid.is_some())
                .map(|s| s.id)
                && let Some(t) = cx.read_from_clipboard().and_then(|c| c.text())
            {
                if !ghostty_vt::paste::is_safe(&t) || t.contains('\r') {
                    self.dialog.active = Some(Dialog::Paste(id, t));
                } else {
                    self.input(Input::Paste(t));
                }
            }
        } else if m.platform {
            return;
        } else if !project_agent
            && key == "enter"
            && let Some(session) = self.terminal_session().filter(|s| s.exit.is_some())
        {
            self.activate(session.id);
        } else if m.shift && matches!(key, "pageup" | "pagedown") {
            let amount = self.terminal.last_size.get().1 as isize;
            self.input(Input::Scroll(if key == "pageup" {
                -amount
            } else {
                amount
            }));
        } else if m.control
            || m.alt
            || matches!(
                key,
                "escape"
                    | "enter"
                    | "backspace"
                    | "delete"
                    | "tab"
                    | "left"
                    | "right"
                    | "up"
                    | "down"
                    | "home"
                    | "end"
                    | "insert"
                    | "pageup"
                    | "pagedown"
            )
            || (key.starts_with('f') && key[1..].parse::<u8>().is_ok())
        {
            self.input(Input::Key {
                name: key.into(),
                ctrl: m.control,
                alt: m.alt,
                shift: m.shift,
            });
        } else {
            return;
        } // Printable text is delivered by the platform IME.
        cx.stop_propagation();
        cx.notify();
    }
}

impl EntityInputHandler for Workspace {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<String> {
        let utf: Vec<_> = self.marked.encode_utf16().collect();
        let slice = utf.get(r.clone())?;
        *actual = Some(r);
        Some(String::from_utf16_lossy(slice))
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<UTF16Selection> {
        let n = self.marked.encode_utf16().count();
        Some(UTF16Selection {
            range: n..n,
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Cx) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Cx) {
        self.caret.restart();
        self.marked.clear();
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Cx,
    ) {
        if self.dropdown.is_some() && self.marked.is_empty() {
            return;
        }
        self.caret.restart();
        self.marked.clear();
        if self.editing_file() {
            self.insert_source(text, None, cx);
        } else {
            self.typed(text);
        }
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        s: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Cx,
    ) {
        if (self.dropdown.is_some() && self.marked.is_empty())
            || (self.host_editor_active() && self.host_caret().is_none())
        {
            return;
        }
        self.caret.restart();
        self.marked = s.replace(['\n', '\r'], "");
        if self.bot_editor_open() {
            self.reveal_bot_name();
        }
        if matches!(self.dialog.active, Some(Dialog::Quick)) && !self.marked.is_empty() {
            self.dialog.quick_search = true;
        }
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<Bounds<Pixels>> {
        if self.dialog.active.is_none()
            && self.showing_extensions()
            && let Some(caret) = self.extensions.search_caret()
        {
            return Some(caret);
        }
        if self.bot_editor_open() {
            return Some(self.bot_name_caret());
        }
        if self.host_editor_active() {
            return self.host_caret();
        }
        if self.editing_file() {
            return self.source_caret();
        }
        if let Some(caret) = self.field_caret() {
            return Some(caret);
        }
        let (x, y) = self.terminal_frame().cursor.unwrap_or_default();
        let pos = if self.dialog.active.is_some() || self.deck == Some(Deck::Settings) {
            bounds.center()
        } else if self.composing() {
            point(bounds.center().x, bounds.bottom() - px(120.))
        } else {
            self.terminal.bounds.get().origin + self.terminal.cell.offset(x, y)
        };
        Some(Bounds::new(pos, self.terminal.cell.pixels()))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Cx,
    ) -> Option<usize> {
        None
    }
}
