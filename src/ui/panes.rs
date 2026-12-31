//! Only the primary window owns the workspace event stream. A leaf is a view
//! of a stable session id. Removing, moving and zooming never close the PTY.
use super::*;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub(super) enum Action {
    Split(bool),
    Close,
    Zoom,
    Detach,
    Dock,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}
impl Edge {
    fn at(b: Bounds<Pixels>, p: Point<Pixels>) -> Option<Self> {
        if !b.contains(&p) {
            return None;
        }
        let x = f32::from(p.x - b.left()) / f32::from(b.size.width);
        let y = f32::from(p.y - b.top()) / f32::from(b.size.height);
        let (edge, d) = [
            (Self::Left, x),
            (Self::Top, y),
            (Self::Right, 1. - x),
            (Self::Bottom, 1. - y),
        ]
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
        (d < 0.29).then_some(edge)
    }
    fn vertical(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
    fn first(self) -> bool {
        matches!(self, Self::Top | Self::Left)
    }
}
enum Tree {
    Leaf(Option<i64>),
    Pair {
        vertical: bool,
        ratio: Rc<Cell<f32>>,
        bounds: Rc<Cell<Bounds<Pixels>>>,
        a: Box<Tree>,
        b: Box<Tree>,
    },
}
impl Default for Tree {
    fn default() -> Self {
        Self::Leaf(None)
    }
}
impl Tree {
    fn has(&self, id: Option<i64>) -> bool {
        match self {
            Self::Leaf(v) => *v == id,
            Self::Pair { a, b, .. } => a.has(id) || b.has(id),
        }
    }
    fn ids(&self, out: &mut Vec<i64>) {
        match self {
            Self::Leaf(id) => out.extend(*id),
            Self::Pair { a, b, .. } => {
                a.ids(out);
                b.ids(out)
            }
        }
    }
    fn first(&self) -> Option<i64> {
        match self {
            Self::Leaf(id) => *id,
            Self::Pair { a, .. } => a.first(),
        }
    }
    fn leaf(&mut self, id: Option<i64>) -> Option<&mut Tree> {
        match self {
            Self::Leaf(v) if *v != id => None,
            Self::Leaf(_) => Some(self),
            Self::Pair { a, b, .. } => a.leaf(id).or_else(|| b.leaf(id)),
        }
    }
    fn remove(&mut self, id: Option<i64>) {
        if let Self::Pair { a, b, .. } = self {
            if matches!(**a,Self::Leaf(v) if v==id) {
                *self = std::mem::take(b.as_mut());
            } else if matches!(**b,Self::Leaf(v) if v==id) {
                *self = std::mem::take(a.as_mut());
            } else if a.has(id) {
                a.remove(id)
            } else {
                b.remove(id)
            }
        } else if self.has(id) {
            *self = Self::default()
        }
    }
    fn split(&mut self, target: Option<i64>, new: Option<i64>, edge: Edge) {
        if target == new || !self.has(target) {
            return;
        }
        if self.has(new) {
            self.remove(new);
        }
        if let Some(leaf) = self.leaf(target) {
            let (left, right) = if edge.first() {
                (new, target)
            } else {
                (target, new)
            };
            *leaf = Self::Pair {
                vertical: edge.vertical(),
                ratio: Rc::new(Cell::new(0.5)),
                bounds: Default::default(),
                a: Box::new(Self::Leaf(left)),
                b: Box::new(Self::Leaf(right)),
            };
        }
    }
}
struct DragDivider {
    vertical: bool,
    bounds: Bounds<Pixels>,
    ratio: Rc<Cell<f32>>,
}
#[derive(Clone, Copy)]
pub(super) struct Tab(pub i64);
impl Render for Tab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .gap(px(8.))
            .bg(rgb(RAISED))
            .p(px(9.))
            .shadow_md()
            .rounded(px(9.))
            .child(icon("terminal", BLUE, 14.))
            .child(mono(format!("#{}  ·  拖至边缘分屏", self.0), MAIN, 12.))
    }
}
type SizeCache = RefCell<HashMap<i64, Rc<Cell<(u16, u16)>>>>;
#[derive(Default)]
pub(super) struct State {
    root: Tree,
    pub parent: Option<WeakEntity<Workspace>>,
    pub windows: HashMap<i64, WindowHandle<Workspace>>,
    visible: Vec<i64>,
    sizes: SizeCache,
    zoom: bool,
    resizing: Option<DragDivider>,
    drop: Option<(Option<i64>, Edge)>,
    dragging: Option<i64>,
}
impl State {
    pub fn contains(&self, id: i64) -> bool {
        self.root.has(Some(id))
    }
    pub fn multi(&self) -> bool {
        matches!(self.root, Tree::Pair { .. })
    }
    pub fn size_for(&self, id: i64) -> Rc<Cell<(u16, u16)>> {
        self.sizes.borrow_mut().entry(id).or_default().clone()
    }
    pub fn select(&mut self, old: Option<i64>, next: Option<i64>) {
        if let Some(id) = old {
            self.sizes.borrow_mut().remove(&id);
        }
        if self.root.has(next) {
            return;
        }
        if let Some(v) = self.root.leaf(old) {
            *v = Tree::Leaf(next)
        } else {
            self.root = Tree::Leaf(next)
        }
    }
    pub fn retain(&mut self, sessions: &[Session]) {
        let mut ids = vec![];
        self.root.ids(&mut ids);
        for id in ids {
            if !sessions.iter().any(|s| s.id == id) {
                self.root.remove(Some(id));
                self.sizes.borrow_mut().remove(&id);
            }
        }
    }
}
impl Workspace {
    pub(super) fn subscribe(&mut self) {
        if self.panes.parent.is_some() {
            return;
        }
        let mut ids = vec![];
        if !self.obs.visible {
            match self.deck {
                Some(Deck::Runs) => ids.extend(self.runs.visible()),
                None if !self.panes.zoom => self.panes.root.ids(&mut ids),
                _ => (),
            }
        }
        ids.extend(self.panes.windows.keys().copied());
        ids.sort_unstable();
        ids.dedup();
        if ids != self.panes.visible && self.tx.try_send(Cmd::Visible(ids.clone())).is_ok() {
            self.panes.visible = ids;
        }
    }
    fn unpin(&mut self, id: Option<i64>) {
        self.panes.root.remove(id);
        self.panes.zoom = false;
        if self.current == id {
            let next = self.panes.root.first();
            if let Some(next) = next {
                self.switch(Some(next));
                if let Some(active) = self.active()
                    && Some(active.root.clone()) != self.root()
                {
                    self.send(Cmd::Inspect(active.root.clone()));
                }
            } else {
                self.switch(None)
            }
        }
    }
    pub(super) fn pane_action(&mut self, a: Action, window: &mut Window, cx: &mut Cx) {
        self.dialog = None;
        match a {
            Action::Dock => {
                if self.panes.parent.is_some() {
                    self.return_to_dock(cx);
                    window.remove_window();
                }
            }
            Action::Detach => {
                if let Some(id) = self.current {
                    self.detach(id, cx)
                }
            }
            Action::Zoom => self.panes.zoom = !self.panes.zoom,
            Action::Close => self.unpin(self.current),
            Action::Split(vertical) => {
                if self.current.is_none() {
                    self.dialog = Some(Dialog::Quick);
                    return;
                }
                let next = self
                    .sessions
                    .iter()
                    .find(|s| {
                        s.pid.is_some()
                            && !self.panes.root.has(Some(s.id))
                            && !self.panes.windows.contains_key(&s.id)
                    })
                    .map(|s| s.id);
                self.panes.root.split(
                    self.current,
                    next,
                    if vertical { Edge::Bottom } else { Edge::Right },
                );
                self.panes.zoom = false;
                self.sidebar = Some(false);
                self.drawer = Some(false);
                if let Some(id) = next {
                    self.activate(id)
                } else {
                    self.switch(None)
                }
            }
        }
        cx.notify();
    }
    pub(super) fn sync_children(&mut self, cx: &mut Cx) {
        self.panes.windows.retain(|id, handle| {
            let session = self.sessions.iter().find(|s| s.id == *id).cloned();
            let retain = session.is_some();
            let ok = handle
                .update(cx, |w, win, cx| {
                    if let Some(mut s) = session {
                        s.link.chat = false;
                        w.sessions = vec![s];
                        cx.notify();
                    } else {
                        win.remove_window()
                    }
                })
                .is_ok();
            ok && retain
        });
    }
    pub(super) fn reclaim(&mut self, id: i64, cx: &mut Cx) {
        if let Some(win) = self.panes.windows.remove(&id) {
            let _ = win.update(cx, |_, window, _| window.remove_window());
            self.panes.sizes.borrow_mut().remove(&id);
        }
    }
    pub(super) fn return_to_dock(&mut self, cx: &mut Cx) {
        if let (Some(parent), Some(id)) = (self.panes.parent.clone(), self.current) {
            cx.defer(move |cx| {
                let _ = parent.update(cx, |ws, cx| {
                    if ws.panes.windows.remove(&id).is_some() {
                        ws.panes.sizes.borrow_mut().remove(&id);
                        if ws.current.is_none() {
                            ws.switch(Some(id));
                        } else if !ws.panes.root.has(Some(id)) {
                            ws.panes.root.split(ws.current, Some(id), Edge::Right);
                        }
                        ws.panes.zoom = false;
                        if let Some(s) = ws.sessions.iter().find(|s| s.id == id)
                            && s.pid.is_some()
                            && ws.current == Some(id)
                            && ws.root().as_ref() != Some(&s.root)
                        {
                            ws.send(Cmd::Inspect(s.root.clone()));
                        }
                        cx.notify();
                    }
                });
            });
        }
    }
    fn detach(&mut self, id: i64, cx: &mut Cx) {
        if self.panes.windows.contains_key(&id) || self.panes.parent.is_some() {
            return;
        }
        let Some(mut session) = self
            .sessions
            .iter()
            .find(|s| s.id == id && s.pid.is_some())
            .cloned()
        else {
            self.error = Some("请选择正在运行的会话".into());
            return;
        };
        session.link.chat = false;
        let frame = self.frames.get(&id).cloned().unwrap_or_default();
        let tx = self.tx.clone();
        let parent = cx.weak_entity();
        let bounds = Bounds::centered(None, size(px(780.), px(510.)), cx);
        match cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(360.), px(230.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(format!("Stars · {} #{id}", preset(&session.agent).name).into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(14.), px(14.))),
                }),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(move |cx| {
                    let mut ws = Workspace::new(tx, async_channel::bounded(1).1, win, cx);
                    ws.panes.parent = Some(parent);
                    ws.sessions.push(session);
                    ws.current = Some(id);
                    ws.frame = frame;
                    ws
                })
            },
        ) {
            Ok(handle) => {
                self.panes.windows.insert(id, handle);
                self.unpin(Some(id));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub(super) fn child_bar(&self, cx: &Cx) -> Div {
        let id = self.current.unwrap_or_default();
        let active = self.active();
        let p = active
            .map(|s| preset(&s.agent))
            .unwrap_or_else(|| preset("shell"));
        row()
            .w_full()
            .h(px(44.))
            .flex_shrink_0()
            .pl(px(83.))
            .pr(px(12.))
            .gap(px(10.))
            .bg(rgb(SIDE))
            .window_control_area(WindowControlArea::Drag)
            .child(
                self.tab_handle(id, cx)
                    .child(icon(p.id, p.color, 15.))
                    .child(label(format!("{}  #{id}", p.name), MAIN, 12.)),
            )
            .child(mono(
                active
                    .and_then(|s| s.pid)
                    .map_or_else(|| "进程已退出".to_string(), |pid| format!("PID {pid}")),
                SUB,
                10.,
            ))
            .child(grow())
            .child(
                self.button("reattach", Act::Pane(Action::Dock), cx)
                    .child(icon("back", BLUE, 14.))
                    .child(label("移回主窗", BLUE, 12.)),
            )
    }
    pub(super) fn tab_handle(&self, id: i64, _cx: &Cx) -> Stateful<Div> {
        row()
            .id(("tab-handle", id as usize))
            .gap(px(5.))
            .cursor_move()
            .on_drag(Tab(id), |tab, _, _, cx| cx.new(|_| *tab))
    }
    fn drop_tab(&mut self, id: i64, target: Option<i64>, cx: &mut Cx) {
        let edge = self
            .panes
            .drop
            .take()
            .filter(|(dst, _)| *dst == target)
            .map(|(_, edge)| edge);
        self.panes.dragging = None;
        if !self.sessions.iter().any(|s| s.id == id && s.pid.is_some()) {
            return;
        }
        self.reclaim(id, cx);
        if let Some(edge) = edge {
            if target == Some(id) {
                self.panes.root.split(
                    target,
                    None,
                    match edge {
                        Edge::Left => Edge::Right,
                        Edge::Right => Edge::Left,
                        Edge::Top => Edge::Bottom,
                        Edge::Bottom => Edge::Top,
                    },
                );
            } else {
                self.panes.root.split(target, Some(id), edge);
            }
            self.panes.zoom = false;
            self.sidebar = Some(false);
            self.drawer = Some(false);
        }
        self.activate(id);
        cx.notify();
    }
    pub(super) fn drag_out(&mut self, win: &mut Window, cx: &mut Cx) {
        self.dragging = false;
        self.panes.resizing = None;
        if let Some(id) = self.panes.dragging.take() {
            if self.panes.parent.is_some() {
                self.return_to_dock(cx);
                win.remove_window();
            } else {
                self.detach(id, cx);
            }
        }
        self.panes.drop = None;
        cx.notify();
    }
    pub(super) fn end_drag(&mut self, cx: &mut Cx) {
        self.panes.resizing = None;
        self.panes.dragging = None;
        if self.panes.drop.take().is_some() {
            cx.notify();
        }
    }
    pub(super) fn handle_drag(&mut self, ev: &DragMoveEvent<Tab>, cx: &mut Cx) {
        self.panes.dragging = Some(ev.drag(cx).0);
    }
    pub(super) fn adjust_divider(&mut self, e: &MouseMoveEvent, cx: &mut Cx) {
        if let Some(v) = &self.panes.resizing
            && e.dragging()
        {
            let b = v.bounds;
            let ratio = if v.vertical {
                f32::from(e.position.y - b.top()) / f32::from(b.size.height)
            } else {
                f32::from(e.position.x - b.left()) / f32::from(b.size.width)
            };
            v.ratio.set(ratio.clamp(0.16, 0.84));
            cx.notify();
        }
    }
    pub(super) fn tiling(&self, w: f32, h: f32, cx: &Cx) -> AnyElement {
        if self.panes.zoom {
            self.leaf(self.current, w, h, cx)
        } else {
            self.tile(&self.panes.root, w, h, cx)
        }
    }
    fn tile(&self, tree: &Tree, w: f32, h: f32, cx: &Cx) -> AnyElement {
        let Tree::Pair {
            vertical,
            ratio,
            bounds,
            a,
            b,
        } = tree
        else {
            return self.leaf(tree.first(), w, h, cx);
        };
        let vertical = *vertical;
        let extent = (if vertical { h } else { w } - 6.).max(0.);
        let min: f32 = if vertical { 145. } else { 205. };
        let min = min.min(extent / 2.);
        let first = (extent * ratio.get()).clamp(min, extent - min);
        let (left, right) = if vertical {
            (
                self.tile(a, w, first, cx),
                self.tile(b, w, extent - first, cx),
            )
        } else {
            (
                self.tile(a, first, h, cx),
                self.tile(b, extent - first, h, cx),
            )
        };
        let measure = bounds.clone();
        let drag = bounds.clone();
        let ratio = ratio.clone();
        let handle = div()
            .id(("divider", Rc::as_ptr(&ratio) as usize))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .when(vertical, |el| el.h(px(6.)).w_full().cursor_row_resize())
            .when(!vertical, |el| el.w(px(6.)).h_full().cursor_col_resize())
            .hover(|s| s.bg(rgb(0x1a566d)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, _, _, cx| {
                    ws.panes.resizing = Some(DragDivider {
                        vertical,
                        bounds: drag.get(),
                        ratio: ratio.clone(),
                    });
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .bg(rgb(LINE))
                    .when(vertical, |el| el.w_full().h(px(1.)))
                    .when(!vertical, |el| el.h_full().w(px(1.))),
            );
        div()
            .flex()
            .relative()
            .size_full()
            .overflow_hidden()
            .when(vertical, |d| d.flex_col())
            .child(
                canvas(|_, _, _| (), move |b, _, _, _| measure.set(b))
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .overflow_hidden()
                    .when(vertical, |d| d.w_full().h(px(first)))
                    .when(!vertical, |d| d.h_full().w(px(first)))
                    .child(left),
            )
            .child(handle)
            .child(
                div()
                    .min_w_0()
                    .min_h_0()
                    .flex_1()
                    .overflow_hidden()
                    .when(vertical, |d| d.w_full())
                    .when(!vertical, |d| d.h_full())
                    .child(right),
            )
            .into_any_element()
    }
    fn background_view(&self, id: i64, h: f32, cx: &Cx) -> AnyElement {
        if let Some((preview, _)) = self.pinned.get(&id) {
            let mut lines = col().size_full().gap(px(2.)).overflow_hidden().child(
                row()
                    .gap(px(8.))
                    .mb(px(8.))
                    .child(icon(if preview.diff { "diff" } else { "files" }, GOLD, 13.))
                    .child(mono(preview.path.clone(), SUB, 12.).truncate()),
            );
            for line in preview.lines.iter().take((h / 19.) as usize) {
                let color = if preview.diff && line.starts_with('+') {
                    GREEN
                } else if preview.diff && line.starts_with('-') {
                    RED
                } else {
                    SUB
                };
                lines = lines.child(
                    mono(cut(line, 240), color, 12.)
                        .line_height(px(17.))
                        .truncate(),
                );
            }
            return lines.into_any_element();
        }
        if self.sessions.iter().any(|s| s.id == id && s.link.chat)
            && let Some(feed) = self.feeds.get(&id)
        {
            let msgs = feed.cards().rev().take(10).collect::<Vec<_>>();
            if !msgs.is_empty() {
                let mut cards = col()
                    .size_full()
                    .overflow_hidden()
                    .gap(px(8.))
                    .justify_end();
                for m in msgs.into_iter().rev() {
                    let (name, tint) = match m.role.as_str() {
                        "user" => ("YOU", GOLD),
                        "assistant" => ("AGENT", BLUE),
                        "approval" => ("等待确认", GOLD),
                        _ => ("EVENT", SUB),
                    };
                    cards = cards.child(
                        col()
                            .p(px(9.))
                            .gap(px(4.))
                            .rounded(px(8.))
                            .bg(rgb(SURFACE))
                            .flex_shrink_0()
                            .child(mono(name, tint, 10.))
                            .child(
                                div()
                                    .text_color(rgb(MAIN))
                                    .text_size(px(12.))
                                    .line_height(px(19.))
                                    .child(cut(&m.text, 166)),
                            ),
                    );
                }
                return cards.into_any_element();
            }
        }
        self.monitor(id, cx)
    }
    fn leaf(&self, id: Option<i64>, w: f32, h: f32, cx: &Cx) -> AnyElement {
        let current = id == self.current;
        let body = if current {
            self.viewport(w, h, cx).w_full().into_any_element()
        } else if let Some(id) = id {
            let s = self.sessions.iter().find(|s| s.id == id);
            let p = preset(s.map_or("shell", |s| s.agent.as_str()));
            col()
                .size_full()
                .overflow_hidden()
                .bg(rgb(CODE))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |ws, _, win, cx| ws.apply(Act::Session(id), win, cx)),
                )
                .child(
                    row()
                        .h(px(37.))
                        .px(px(12.))
                        .flex_shrink_0()
                        .gap(px(6.))
                        .bg(rgb(SIDE))
                        .child(
                            self.tab_handle(id, cx)
                                .child(icon(p.id, p.color, 14.))
                                .child(label(format!("{}  #{id}", p.name), MAIN, 12.)),
                        )
                        .child(grow())
                        .child(mono(
                            s.map_or_else(String::new, |s| cut(&name(&s.root), 17)),
                            MUTED,
                            11.,
                        )),
                )
                .child(
                    div()
                        .min_h_0()
                        .flex_1()
                        .p(px(8.))
                        .child(self.background_view(id, h, cx)),
                )
                .into_any_element()
        } else {
            col()
                .size_full()
                .justify_center()
                .items_center()
                .child(
                    self.button("blank-tile", Act::New, cx)
                        .child(icon("plus", GOLD, 16.))
                        .child(label("选择会话", MAIN, 12.)),
                )
                .into_any_element()
        };
        div()
            .id(("tile", id.unwrap_or_default() as usize))
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            .when(current && self.panes.multi(), |d| {
                d.border_1().border_color(rgb(0x246581))
            })
            .on_drag_move(cx.listener(move |ws, ev: &DragMoveEvent<Tab>, _, cx| {
                if ev.bounds.contains(&ev.event.position) {
                    let next = Edge::at(ev.bounds, ev.event.position).map(|edge| (id, edge));
                    if ws.panes.drop != next {
                        ws.panes.drop = next;
                        cx.notify();
                    }
                }
            }))
            .on_drop(cx.listener(move |ws, tab: &Tab, _, cx| ws.drop_tab(tab.0, id, cx)))
            .child(body)
            .children(
                self.panes
                    .drop
                    .filter(|(dst, _)| *dst == id)
                    .map(|(_, edge)| {
                        div()
                            .absolute()
                            .bg(rgba(0x38bdf837))
                            .border_2()
                            .border_color(rgb(BLUE))
                            .rounded(px(7.))
                            .when(edge.vertical(), |d| {
                                d.left_0()
                                    .w_full()
                                    .h(relative(0.48))
                                    .when(edge.first(), |d| d.top_0())
                                    .when(!edge.first(), |d| d.bottom_0())
                            })
                            .when(!edge.vertical(), |d| {
                                d.top_0()
                                    .h_full()
                                    .w(relative(0.48))
                                    .when(edge.first(), |d| d.left_0())
                                    .when(!edge.first(), |d| d.right_0())
                            })
                    }),
            )
            .into_any_element()
    }
}
