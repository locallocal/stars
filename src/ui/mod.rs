mod bots;
mod chat;
mod deck;
mod extensions;
mod hosts;
mod issues;
mod notes;
mod observatory;
mod panels;
mod panes;
mod race;
mod remote;
mod runs;
use crate::{
    ledger::{Bucket, Limits, Link, Profile},
    transcript::Message,
};
use std::collections::HashMap;
mod icons;
mod input;
mod inspector;
mod launcher;
mod layout;
pub use icons::Assets;

use crate::{
    engine::{self, Command as Cmd, Update},
    projects::Snapshot,
    pty::{PRESETS, Preset},
    store::Session,
    vt::{Frame, Input},
};
use gpui::{prelude::*, *};
use std::{
    cell::Cell,
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

actions!(stars, [Quit]);
use crate::extensions::themes::{
    BLUE, BORDER, CANVAS, CODE, GOLD, GREEN, LINE, MAIN, MUTED, RAISED, RED, SIDE, SUB, SURFACE,
};

fn rgb(value: u32) -> Rgba {
    gpui::rgb(crate::extensions::themes::color(value))
}
const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};
const MOD: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl "
};
type Cx<'a> = Context<'a, Workspace>;
type Position = (usize, usize);

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn grow() -> Div {
    div().flex_1().min_w_0()
}
fn icon(name: &'static str, color: u32, n: f32) -> Svg {
    svg()
        .path(name)
        .size(px(n))
        .flex_shrink_0()
        .text_color(rgb(color))
}
/// Owned strings are user or project data unless explicitly translated.
trait UiText: Into<SharedString> {
    fn ui_text(self) -> SharedString {
        let value = self.into();
        if let ArcCow::Borrowed(key) = &*value
            && let Some(text) = crate::extensions::locale::translate(key)
        {
            return text.into();
        }
        value
    }
}
impl<T: Into<SharedString>> UiText for T {}
fn label(t: impl Into<SharedString>, color: u32, n: f32) -> Div {
    div()
        .text_size(px(n))
        .text_color(rgb(color))
        .whitespace_nowrap()
        .child(t.ui_text())
}
fn mono(t: impl Into<SharedString>, color: u32, n: f32) -> Div {
    let value: SharedString = t.into();
    label(value, color, n).font_family(MONO)
}
fn dot(color: u32) -> Div {
    div()
        .size(px(6.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(color))
}
fn tag(t: impl Into<SharedString>) -> Div {
    label(t, SUB, 10.)
        .font_family(MONO)
        .px(px(5.))
        .line_height(px(17.))
        .rounded(px(4.))
        .bg(rgb(RAISED))
        .border_1()
        .border_color(rgb(LINE))
}
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn preset(id: &str) -> Preset {
    PRESETS
        .iter()
        .find(|p| p.id == id)
        .copied()
        .unwrap_or(PRESETS[10])
}
fn cut(t: &str, budget: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    if unicode_width::UnicodeWidthStr::width(t) <= budget {
        return t.to_owned();
    }
    let mut left = budget.saturating_sub(1);
    let mut out = String::new();
    for c in t.chars() {
        let w = c.width().unwrap_or(0);
        if w > left {
            break;
        }
        left -= w;
        out.push(c);
    }
    out.push('…');
    out
}
fn compact(n: u64) -> String {
    match n {
        0 => "—".into(),
        1..=9999 => n.to_string(),
        10000..=999999 => format!("{:.1}K", n as f64 / 1e3),
        1000000..=999999999 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.1}B", n as f64 / 1e9),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Deck {
    Hosts,
    Extensions,
    Remote,
    Runs,
    Race,
    Bots,
    Issues,
}
#[derive(Clone)]
enum Field {
    Hosts(hosts::Action),
    Extensions(extensions::Action),
    Runs(runs::Action),
    Bots(bots::Action),
    Race(race::Action),
}
#[derive(Clone)]
enum Dialog {
    Field(String, Field),
    Note,
    Profiles,
    AddProfile,
    Budget(i64),
    Address,
    Branch(&'static str),
    Quick,
    Trees,
    Create,
    Jump,
    Info,
    Programs,
    Metrics,
    Remove(PathBuf),
    Confirm {
        target: Option<i64>,
        ports: Vec<u16>,
        unknown: bool,
    },
    Paste(i64, String),
}
#[derive(Clone)]
enum Act {
    Remote(crate::remote::Request),
    JumpFilter,
    Deck(Option<Deck>),
    Hosts(hosts::Action),
    Extensions(extensions::Action),
    Runs(runs::Action),
    Race(race::Action),
    Bots(bots::Action),
    Issues(issues::Action),
    Pane(panes::Action),
    Note(notes::Action),
    Obs(observatory::Action),
    Dashboard,
    Chat(chat::Action),
    Account(i64),
    Panel(&'static str),
    Browser(String),
    HideBrowser,
    Child(&'static str, &'static str),
    History(i64),
    Open,
    Inspect(PathBuf),
    Remove(PathBuf),
    Refresh,
    New,
    Start(&'static str),
    Session(i64),
    Close(Option<i64>),
    End(Option<i64>),
    Keep(Option<i64>),
    Cycle,
    ToggleSide,
    ToggleDrawer,
    Tab(bool),
    Modal(Dialog),
    Dismiss,
    Submit,
    Acknowledge,
    File(String, bool),
    Directory(String),
    Back,
    Copy,
    ScrollEnd,
    Detect,
    Pick(&'static str),
    Reset(&'static str),
    ConfirmPaste,
}

struct Preview {
    path: String,
    diff: bool,
    lines: Vec<String>,
    diff_rows: Option<crate::notes::DiffRows>,
    widest: usize,
}

pub struct Workspace {
    deck: Option<Deck>,
    hosts: hosts::State,
    extensions: extensions::State,
    remote: crate::remote::Status,
    jump_filter: usize,
    run_preview: Option<(i64, String)>,
    run_bounds: Rc<Cell<Option<[f64; 4]>>>,
    form: chat::Editor,
    form_scroll: ScrollHandle,
    runs: runs::State,
    bots: bots::State,
    race: race::State,
    issues: issues::State,
    issue_cache: HashMap<(PathBuf, crate::integrations::Source), Vec<crate::integrations::Item>>,
    panes: panes::State,
    pinned: HashMap<i64, (Preview, UniformListScrollHandle)>,
    disconnected: bool,
    frames: HashMap<i64, Arc<Frame>>,
    notes: Vec<crate::notes::Note>,
    note_ui: notes::NoteUi,
    feeds: HashMap<i64, chat::Feed>,
    split: bool,
    chat_focus: bool,
    panel: &'static str,
    address: String,
    picked: Option<String>,
    host_bounds: Option<[f64; 4]>,
    obs: observatory::State,
    buckets: Vec<Bucket>,
    limits: Vec<Limits>,
    profiles: Vec<Profile>,
    profile: i64,
    last_report: std::time::Instant,
    tx: engine::Sender,
    focus: FocusHandle,
    roots: Vec<PathBuf>,
    project: Option<Arc<Snapshot>>,
    launchers: std::collections::HashMap<String, PathBuf>,
    available: Vec<&'static str>,
    sessions: Vec<Session>,
    current: Option<i64>,
    frame: Arc<Frame>,
    sidebar: Option<bool>,
    drawer: Option<bool>,
    diff: bool,
    compact: bool,
    drawer_width: f32,
    dragging: bool,
    expanded: HashSet<String>,
    tree: Vec<inspector::Entry>,
    file_scroll: UniformListScrollHandle,
    preview: Option<Preview>,
    preview_scroll: UniformListScrollHandle,
    pending: Option<(String, bool)>,
    dialog: Option<Dialog>,
    query: String,
    marked: String,
    index: usize,
    error: Option<String>,
    busy: bool,
    checking: bool,
    health: Vec<(f32, f64)>,
    term_font: SharedString,
    terminal_bounds: Rc<Cell<Bounds<Pixels>>>,
    last_size: Rc<Cell<(u16, u16)>>,
    select: Option<(Position, Position)>,
    selecting: bool,
    wheel: f32,
}
impl Drop for Workspace {
    fn drop(&mut self) {
        if self.panes.parent.is_none() {
            let _ = self.tx.try_send(Cmd::Shutdown);
        }
    }
}

impl Workspace {
    pub fn new(
        tx: engine::Sender,
        events: async_channel::Receiver<Update>,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        let handle = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            handle
                .update(cx, |this, cx| {
                    if this.disconnected {
                        return true;
                    }
                    if this.panes.parent.is_some() {
                        this.return_to_dock(cx);
                        true
                    } else {
                        this.request_close(None, cx);
                        false
                    }
                })
                .unwrap_or(true)
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |w, window, cx| {
                        w.update(event, window, cx);
                        while let Ok(next) = events.try_recv() {
                            w.update(next, window, cx);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let available = cx.text_system().all_font_names();
        let term_font = [
            "JetBrainsMono Nerd Font Mono",
            "Hack Nerd Font Mono",
            "MesloLGS NF",
            "JetBrains Mono",
            "Maple Mono NF CN",
        ]
        .into_iter()
        .find(|name| available.iter().any(|f| f == *name))
        .unwrap_or(MONO)
        .into();
        Self {
            term_font,
            deck: None,
            hosts: Default::default(),
            extensions: Default::default(),
            remote: Default::default(),
            jump_filter: 0,
            run_preview: None,
            run_bounds: Default::default(),
            form: Default::default(),
            form_scroll: ScrollHandle::new(),
            runs: Default::default(),
            bots: Default::default(),
            race: Default::default(),
            issues: Default::default(),
            issue_cache: Default::default(),
            panes: Default::default(),
            pinned: Default::default(),
            disconnected: false,
            frames: Default::default(),
            feeds: Default::default(),
            split: false,
            chat_focus: true,
            notes: vec![],
            note_ui: Default::default(),
            panel: "",
            address: String::new(),
            picked: None,
            host_bounds: None,
            obs: Default::default(),
            buckets: vec![],
            limits: vec![],
            profiles: vec![],
            profile: 0,
            last_report: std::time::Instant::now(),
            tx,
            focus,
            roots: vec![],
            project: None,
            launchers: Default::default(),
            available: vec![],
            sessions: vec![],
            current: None,
            frame: Arc::default(),
            sidebar: None,
            drawer: None,
            diff: false,
            compact: false,
            drawer_width: 0.,
            dragging: false,
            expanded: HashSet::new(),
            tree: vec![],
            file_scroll: UniformListScrollHandle::new(),
            preview: None,
            preview_scroll: UniformListScrollHandle::new(),
            pending: None,
            dialog: None,
            query: String::new(),
            marked: String::new(),
            index: 0,
            error: None,
            busy: false,
            checking: false,
            health: vec![],
            terminal_bounds: Rc::default(),
            last_size: Rc::default(),
            select: None,
            selecting: false,
            wheel: 0.,
        }
    }
    fn send(&mut self, cmd: Cmd) {
        if self.tx.try_send(cmd).is_err() {
            self.busy = false;
            self.checking = false;
            for f in self.feeds.values_mut() {
                f.sending = false;
            }
            self.error = Some("后台忙或已停止，请重试".into());
        }
    }
    fn root(&self) -> Option<PathBuf> {
        self.project.as_ref().map(|p| p.root.clone())
    }
    fn active(&self) -> Option<&Session> {
        self.sessions.iter().find(|s| Some(s.id) == self.current)
    }
    fn running(&self) -> usize {
        self.sessions.iter().filter(|s| s.pid.is_some()).count()
    }
    fn switch(&mut self, id: Option<i64>) {
        if self.panes.multi()
            && let Some(old) = self.current
            && let Some(p) = self.preview.take()
        {
            self.pinned.insert(old, (p, self.preview_scroll.clone()));
        }
        self.preview = None;
        self.pending = None;
        self.select = None;
        self.marked.clear();
        self.frame = id
            .and_then(|i| self.frames.get(&i).cloned())
            .unwrap_or_default();
        self.panes.select(self.current, id);
        self.current = id;
        self.pinned.retain(|id, _| self.panes.contains(*id));
        self.restore_view();
        self.split = false;
        self.chat_focus = true;
        self.last_size.set((0, 0));
        self.send(Cmd::Select(id));
    }
    fn restore_view(&mut self) {
        if let Some(id) = self.current
            && self.preview.is_none()
            && self
                .active()
                .is_some_and(|s| Some(&s.root) == self.root().as_ref())
            && let Some((p, scroll)) = self.pinned.remove(&id)
        {
            self.preview = Some(p);
            self.preview_scroll = scroll;
        }
    }
    fn update(&mut self, event: Update, window: &mut Window, cx: &mut Cx) {
        match event {
            Update::RunPreviewError(id, e) => {
                if self.run_preview.as_ref().is_some_and(|p| p.0 == id) {
                    self.close_run_preview();
                    self.error = Some(e);
                }
            }
            Update::Hosts(e) => self.hosts_event(e, cx),
            Update::Remote(e) => self.remote = e,
            Update::Runs(e) => self.runs_event(e, cx),
            Update::Bots(e) => self.bots_event(e, cx),
            Update::Race(e) => self.race_event(e, cx),
            Update::Issues(e) => self.issues_event(e),
            Update::Profiles(p, id) => {
                self.profiles = p;
                self.profile = id;
            }
            Update::Limits(l) => self.limits = l,
            Update::Buckets(b) => self.buckets = b,
            Update::Notes(root, notes) => {
                if self.root() == Some(root) {
                    self.notes = notes;
                    self.note_updated();
                }
            }
            Update::Address(root, address) => {
                if self.root() == Some(root) {
                    self.address = address.unwrap_or_default();
                }
            }
            Update::Picked(root, text) => {
                if self.root().as_ref() == Some(&root) {
                    if self
                        .active()
                        .is_some_and(|s| s.agent != "shell" && s.pid.is_some() && s.root == root)
                    {
                        self.stage_feedback(text);
                    } else {
                        self.picked = Some(text);
                        self.panel = "browser";
                        self.drawer = Some(true);
                    }
                }
            }
            Update::Sent(id, text) => {
                let f = self.feeds.entry(id).or_default();
                f.sending = false;
                if f.editor.text == text {
                    f.editor = Default::default();
                }
                f.add_prompt(text.clone());
            }
            Update::Messages(id, messages) => {
                let f = self.feeds.entry(id).or_default();
                f.receive(messages);
            }
            Update::Hook(id, m) => {
                self.feeds.entry(id).or_default().hook(m);
            }
            Update::Seed(id, text) => {
                if !self.sessions.iter().any(|s| s.id == id) {
                    return;
                }
                if self.run_preview.as_ref().is_some_and(|p| p.0 == id)
                    && self.deck == Some(Deck::Runs)
                {
                    self.feeds.entry(id).or_default().editor.append(&text);
                    self.error = Some(format!("元素与截图已加入 #{id} 的 Chat 草稿"));
                } else if self.current == Some(id) {
                    self.stage_feedback(text)
                } else {
                    self.feeds.entry(id).or_default().editor.append(&text);
                }
            }
            Update::Symbols(id, q, items) => {
                if let Some(f) = self.feeds.get_mut(&id)
                    && f.editor.mention() == Some(q.as_str())
                {
                    f.symbols = items;
                }
            }

            Update::Library(roots, mut sessions) => {
                for s in &mut sessions {
                    if let Some(prev) = self.sessions.iter().find(|old| old.id == s.id) {
                        s.exit = prev.exit;
                    }
                }
                self.sessions = sessions;
                self.sync_children(cx);
                self.panes.retain(&self.sessions);
                self.frames
                    .retain(|k, _| self.sessions.iter().any(|s| s.id == *k));
                self.feeds
                    .retain(|id, _| self.sessions.iter().any(|s| s.id == *id));
                self.roots = roots;
                if self.current.is_some() && self.active().is_none() {
                    self.switch(None);
                }
                if self.root().is_some_and(|r| !self.roots.contains(&r)) {
                    self.project = None;
                    self.notes.clear();
                    self.note_ui = Default::default();
                    self.picked = None;
                    self.address.clear();
                    self.tree.clear();
                    self.switch(None);
                    if let Some(next) = self.roots.first() {
                        self.send(Cmd::Inspect(next.clone()));
                    }
                }
            }
            Update::Detected(list, paths) => {
                self.available = list;
                self.launchers = paths;
            }
            Update::Project(project, select) => {
                let changed = self.root().as_ref() != Some(&project.root);
                if !select && changed {
                    return;
                }
                if select {
                    self.busy = false;
                    if changed {
                        if self.active().is_none_or(|s| s.root != project.root) {
                            self.switch(None);
                        }
                        self.expanded.clear();
                        self.notes.clear();
                        self.note_ui = Default::default();
                        self.picked = None;
                        self.address.clear();
                        self.preview = None;
                        self.pending = None;
                        self.file_scroll = UniformListScrollHandle::new();
                    }
                }
                self.project = Some(project);
                self.restore_view();
                self.rebuild_tree();
            }
            Update::Preview(root, path, diff, contents) => {
                if self.root().as_ref() == Some(&root)
                    && self.pending.as_ref() == Some(&(path.clone(), diff))
                {
                    self.pending = None;
                    let lines: Vec<_> = contents.lines().map(|s| s.replace('\t', "    ")).collect();
                    let widest = lines
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, l)| unicode_width::UnicodeWidthStr::width(l.as_str()))
                        .map_or(0, |(i, _)| i);
                    self.preview = Some(Preview {
                        path,
                        diff,
                        diff_rows: diff.then(|| crate::notes::DiffRows::parse(&lines)),
                        lines,
                        widest,
                    });
                    self.preview_scroll = UniformListScrollHandle::new();
                    self.locate_note();
                    self.marked.clear();
                }
            }
            Update::Started(s) => {
                self.busy = false;
                let id = s.id;
                self.sessions.retain(|old| old.id != id);
                self.sessions.push(s);
                self.feeds.entry(id).or_default().restart();
                self.obs.visible = false;
                self.deck = None;
                self.switch(Some(id));
            }
            Update::Frame(id, f) => {
                self.frames.insert(id, f.clone());
                if let Some(handle) = self.panes.windows.get(&id) {
                    let _ = handle.update(cx, |child, _, cx| {
                        child.frame = f.clone();
                        cx.notify();
                    });
                }
                if self.current == Some(id) {
                    self.frame = f;
                }
            }
            Update::Metrics(id, m) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
                    s.metrics = m;
                }
            }
            Update::Exited(id, code) => {
                if let Some(feed) = self.feeds.get_mut(&id) {
                    feed.sending = false;
                }
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
                    s.pid = None;
                    s.exit = Some(code);
                }
                self.sync_children(cx);
            }
            Update::Guard(target, ports, unknown) => {
                self.checking = false;
                let alive = target.map_or(self.running() > 0, |id| {
                    self.sessions.iter().any(|s| s.id == id && s.pid.is_some())
                });
                if !alive && ports.is_empty() && !unknown {
                    self.send(Cmd::Close(target));
                } else {
                    self.dialog = Some(Dialog::Confirm {
                        target,
                        ports,
                        unknown,
                    });
                }
            }
            Update::Health(cpu, mem) => {
                if self.obs.visible && self.last_report.elapsed().as_secs() >= 4 {
                    self.last_report = std::time::Instant::now();
                    self.send(Cmd::Dashboard);
                }
                if self.health.len() >= 24 {
                    self.health.remove(0);
                }
                self.health.push((cpu, mem));
            }
            Update::Unavailable(e) => {
                self.disconnected = true;
                self.error = Some(e);
                self.checking = false;
            }
            Update::Error(e) => {
                self.error = Some(e);
                self.note_failed();
                for f in self.feeds.values_mut() {
                    f.sending = false;
                }
                self.pending = None;
                self.busy = false;
                self.checking = false;
            }
            Update::Quit => {
                for (_, handle) in self.panes.windows.drain() {
                    let _ = handle.update(cx, |_, w, _| w.remove_window());
                }
                window.remove_window();
            }
        }
    }
    pub fn request_close(&mut self, target: Option<i64>, cx: &mut Cx) {
        if self.disconnected && target.is_none() {
            cx.quit();
            return;
        }
        if !self.checking {
            self.checking = true;
            self.send(Cmd::Check(target));
        }
        cx.notify();
    }
    fn open(&mut self, cx: &mut Cx) {
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("打开项目".into()),
        });
        cx.spawn(async move |weak, cx| {
            let result = result.await;
            let _ = weak.update(cx, |w, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(p) = paths.first() {
                            w.busy = true;
                            w.send(Cmd::Inspect(p.clone()));
                        }
                    }
                    Ok(Err(e)) => w.error = Some(e.to_string()),
                    _ => (),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn activate(&mut self, id: i64) {
        if let Some(s) = self.sessions.iter().find(|s| s.id == id).cloned() {
            if Some(&s.root) != self.root().as_ref() {
                self.busy = true;
                self.send(Cmd::Inspect(s.root.clone()));
            }
            if s.pid.is_some() {
                self.switch(Some(id));
            } else {
                self.busy = true;
                self.send(Cmd::Start(s.root, s.agent, Some(id), s.link));
            }
        }
    }
    fn apply(&mut self, action: Act, window: &mut Window, cx: &mut Cx) {
        use Act::*;
        self.error = None;
        self.focus.focus(window);
        if matches!(
            action,
            Session(_)
                | History(_)
                | New
                | Cycle
                | Inspect(_)
                | Panel(_)
                | Tab(_)
                | File(_, _)
                | Dashboard
                | Pane(_)
                | Chat(_)
        ) {
            self.deck = None;
        }
        match action {
            Deck(d) => {
                self.dialog = None;
                self.deck = d;
                self.obs.visible = false;
            }
            Hosts(a) => {
                self.dialog = None;
                self.hosts_action(a, cx);
            }
            Extensions(a) => self.extensions_action(a, cx),
            Remote(r) => self.send(Cmd::Remote(r)),
            JumpFilter => {
                self.jump_filter = (self.jump_filter + 1) % launcher::FILTERS.len();
                self.index = 0;
            }
            Runs(a) => self.runs_action(a, cx),
            Race(a) => self.race_action(a, cx),
            Bots(a) => {
                self.dialog = None;
                self.bots_action(a, cx);
            }
            Issues(a) => self.issues_action(a, cx),
            Pane(a) => self.pane_action(a, window, cx),
            Note(a) => self.note_action(a, window, cx),
            Chat(a) => self.chat_action(a, window, cx),
            Obs(a) => self.obs_action(a, cx),
            Dashboard => {
                self.dialog = None;
                self.obs.visible = !self.obs.visible;
                if self.obs.visible {
                    self.last_report = std::time::Instant::now();
                    self.send(Cmd::Dashboard);
                }
            }
            Account(id) => {
                self.profile = id;
                self.send(Cmd::Profile(id));
                self.dialog = None;
            }
            Panel(panel) => {
                self.dialog = None;
                self.panel = panel;
                self.drawer = Some(true);
            }
            Browser(target) => {
                if let Some(root) = self.root() {
                    self.dialog = None;
                    self.send(Cmd::Browser(root, target));
                }
            }
            HideBrowser => self.send(Cmd::HideBrowser),
            Child(kind, agent) => self.child_session(kind, agent),
            History(id) => self.history(id),
            Open => {
                self.dialog = None;
                self.open(cx);
            }
            Inspect(path) => {
                self.dialog = None;
                self.busy = true;
                self.send(Cmd::Inspect(path));
            }
            Remove(root) => {
                self.dialog = None;
                self.send(Cmd::Forget(root));
            }
            Refresh => {
                if let Some(root) = self.root() {
                    self.busy = true;
                    self.send(Cmd::Inspect(root));
                    if let Some(p) = &self.preview {
                        self.apply(File(p.path.clone(), p.diff), window, cx);
                    }
                }
            }
            New => {
                self.dialog = None;
                self.switch(None);
                self.send(Cmd::Detect);
            }
            Pick(id) => {
                let result = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("选择可执行程序".into()),
                });
                cx.spawn(async move |weak, cx| {
                    let result = result.await;
                    let _ = weak.update(cx, |w, cx| {
                        match result {
                            Ok(Ok(Some(paths))) => {
                                if let Some(p) = paths.first() {
                                    w.send(Cmd::Configure(id, Some(p.clone())));
                                }
                            }
                            Ok(Err(e)) => w.error = Some(e.to_string()),
                            _ => (),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Reset(id) => self.send(Cmd::Configure(id, None)),
            Start(agent) => {
                self.dialog = None;
                if let Some(root) = self.root() {
                    self.busy = true;
                    self.send(Cmd::Start(
                        root,
                        agent.into(),
                        None,
                        Link {
                            profile: self.profile,
                            ..Default::default()
                        },
                    ));
                } else {
                    self.open(cx);
                }
            }
            Session(id) => {
                self.dialog = None;
                self.reclaim(id, cx);
                self.activate(id);
            }
            Close(target) => self.request_close(target, cx),
            End(target) => {
                self.dialog = None;
                self.send(Cmd::Close(target));
            }
            Keep(target) => {
                self.dialog = None;
                if target.is_none() {
                    window.minimize_window();
                } else if target == self.current {
                    self.switch(None);
                }
            }
            Cycle => {
                let active: Vec<_> = self
                    .sessions
                    .iter()
                    .filter(|s| s.pid.is_some())
                    .map(|s| s.id)
                    .collect();
                if !active.is_empty() {
                    let next = active
                        .iter()
                        .position(|id| Some(*id) == self.current)
                        .map_or(0, |i| (i + 1) % active.len());
                    self.activate(active[next]);
                } else {
                    self.switch(None);
                }
            }
            ToggleSide => self.sidebar = Some(!self.sidebar.unwrap_or(!self.compact)),
            ToggleDrawer => self.drawer = Some(!self.drawer.unwrap_or(!self.compact)),
            Tab(diff) => {
                self.dialog = None;
                self.panel = "";
                self.diff = diff;
                self.drawer = Some(true);
                self.file_scroll = UniformListScrollHandle::new();
                self.rebuild_tree();
            }
            Modal(d) => {
                self.jump_filter = 0;
                self.query.clear();
                self.marked.clear();
                self.index = 0;
                if matches!(d, Dialog::Address) {
                    self.query = self.address.clone();
                }
                if let Dialog::Budget(id) = d
                    && let Some(p) = self.profiles.iter().find(|p| p.id == id)
                {
                    self.query = format!("{} {}", p.short, p.long);
                }
                if matches!(d, Dialog::Branch(_)) && self.active().is_none() {
                    self.error = Some("请先选择一个会话".into());
                    cx.notify();
                    return;
                }
                if matches!(d, Dialog::Quick) {
                    self.index = PRESETS[..10]
                        .iter()
                        .position(|p| self.available.contains(&p.id))
                        .unwrap_or(0);
                }
                self.dialog = Some(d);
            }
            Dismiss => {
                self.marked.clear();
                self.dialog = None;
            }
            Submit => match self.dialog.clone() {
                Some(Dialog::Field(_, f)) => {
                    let value = self.form.text.clone();
                    self.dialog = None;
                    match f {
                        Field::Hosts(a) => self.hosts_field(a, value, cx),
                        Field::Extensions(a) => self.extensions_field(a, value, cx),
                        Field::Runs(a) => self.runs_field(a, value, cx),
                        Field::Race(a) => self.race_field(a, value, cx),
                        Field::Bots(a) => self.bots_field(a, value, cx),
                    }
                }
                Some(Dialog::Note) => self.note_submit(cx),
                Some(Dialog::AddProfile) => {
                    self.send(Cmd::AddProfile(self.query.clone()));
                    self.dialog = Some(Dialog::Profiles);
                }
                Some(Dialog::Budget(id)) => {
                    self.send(Cmd::Budget(id, self.query.clone()));
                    self.dialog = Some(Dialog::Profiles);
                }
                Some(Dialog::Address) => {
                    let url = self.query.clone();
                    self.apply(Browser(url), window, cx);
                }
                Some(Dialog::Quick) => {
                    let p = PRESETS[self.index.min(9)];
                    self.apply(
                        if self.available.contains(&p.id) {
                            Start(p.id)
                        } else {
                            Modal(Dialog::Programs)
                        },
                        window,
                        cx,
                    );
                }
                Some(Dialog::Create) => {
                    if self.query.is_empty() {
                        self.error = Some("请输入分支名".into());
                    } else if let Some(path) = self.root() {
                        self.busy = true;
                        self.dialog = None;
                        self.send(Cmd::Create(path, self.query.clone()));
                    }
                }
                Some(Dialog::Jump) => {
                    if let Some((_, act)) = self.results().get(self.index) {
                        self.dialog = None;
                        self.apply(act.clone(), window, cx);
                    }
                }
                _ => (),
            },
            Acknowledge => (),
            File(path, diff) => {
                if let Some(root) = self.root() {
                    self.pending = Some((path.clone(), diff));
                    self.send(Cmd::Preview(root, path, diff));
                }
            }
            Directory(path) => {
                if !self.expanded.remove(&path) {
                    self.expanded.insert(path);
                }
                self.rebuild_tree();
            }
            Back => {
                self.preview = None;
                self.pending = None;
            }
            Copy => {
                let text = if let Some(p) = &self.preview {
                    Some(p.lines.join("\n"))
                } else {
                    self.select.take().map(|(a, b)| self.frame.copy(a, b))
                };
                if let Some(t) = text {
                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                }
            }
            ScrollEnd => self.input(Input::Scroll(1_000_000)),
            Detect => self.send(Cmd::Detect),
            ConfirmPaste => {
                if let Some(Dialog::Paste(id, text)) = self.dialog.take() {
                    self.send(Cmd::Input(id, Input::Paste(text)));
                }
            }
        }
        cx.notify();
    }
    fn button(&self, id: impl Into<ElementId>, act: Act, cx: &Cx) -> Stateful<Div> {
        row()
            .id(id)
            .rounded(px(6.))
            .cursor_pointer()
            .gap(px(7.))
            .px(px(9.))
            .h(px(29.))
            .flex_shrink_0()
            .hover(|s| s.bg(rgb(0x232c40)).text_color(rgb(MAIN)))
            .active(|s| s.bg(rgb(LINE)))
            .on_click(cx.listener(move |w, _, window, cx| {
                cx.stop_propagation();
                w.apply(act.clone(), window, cx);
            }))
    }
    fn glyph(&self, id: &'static str, symbol: &'static str, act: Act, cx: &Cx) -> Stateful<Div> {
        self.button(id, act, cx)
            .size(px(27.))
            .px_0()
            .justify_center()
            .child(icon(symbol, SUB, 15.))
    }
}

#[cfg(test)]
mod tests;
