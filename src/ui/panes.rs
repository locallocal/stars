//! Only the primary window owns the workspace event stream. A leaf is a view
//! of a stable session id. Removing, moving and zooming never close the PTY.
mod view;
mod windows;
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
            Self::Pair { a, b, .. } => a.first().or_else(|| b.first()),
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
pub(super) struct Tab(pub i64, pub Preset);
impl Render for Tab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .gap(px(8.))
            .bg(rgb(RAISED))
            .p(px(9.))
            .shadow_md()
            .rounded(px(9.))
            .child(self.1.icon(14.))
            .child(label(
                format!("#{}  ·  拖至边缘分屏", self.0),
                MAIN,
                Role::Hint,
            ))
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
        if self.library.current == id {
            self.select_remaining_pane();
        }
    }

    // A pane can contain a sleeping session. Selecting it must not start a process.
    pub(super) fn select_remaining_pane(&mut self) {
        self.panes.zoom = false;
        self.switch(self.panes.root.first());
        if let Some(active) = self.library.active()
            && self.project.as_ref().is_none_or(|p| p.root != active.root)
        {
            self.send(Cmd::Inspect(active.root.clone()));
        }
    }

    pub(super) fn pane_action(&mut self, a: Action, window: &mut Window, cx: &mut Cx) {
        self.dialog.active = None;
        match a {
            Action::Dock => {
                if self.panes.parent.is_some() {
                    self.return_to_dock(cx);
                    window.remove_window();
                }
            }
            Action::Detach => {
                if let Some(id) = self.library.current {
                    self.detach(id, cx)
                }
            }
            Action::Zoom => self.panes.zoom = !self.panes.zoom,
            Action::Close => self.unpin(self.library.current),
            Action::Split(vertical) => {
                if self.library.current.is_none() {
                    self.dialog.active = Some(Dialog::Quick);
                    return;
                }
                let next = self
                    .library
                    .items
                    .iter()
                    .find(|s| {
                        s.pid.is_some()
                            && !self.panes.root.has(Some(s.id))
                            && !self.panes.windows.contains_key(&s.id)
                    })
                    .map(|s| s.id);
                self.panes.root.split(
                    self.library.current,
                    next,
                    if vertical { Edge::Bottom } else { Edge::Right },
                );
                self.panes.zoom = false;
                self.layout.sidebar = Some(false);
                self.layout.drawer = Some(false);
                if let Some(id) = next {
                    self.activate(id)
                } else {
                    self.switch(None)
                }
            }
        }
        cx.notify();
    }
    pub(super) fn tab_handle(&self, id: i64, agent: Preset) -> Stateful<Div> {
        row()
            .id(("tab-handle", id as usize))
            .gap(px(5.))
            .cursor_move()
            .on_drag(Tab(id, agent), |tab, _, _, cx| cx.new(|_| *tab))
    }
    fn drop_tab(&mut self, id: i64, target: Option<i64>, cx: &mut Cx) {
        let edge = self
            .panes
            .drop
            .take()
            .filter(|(dst, _)| *dst == target)
            .map(|(_, edge)| edge);
        self.panes.dragging = None;
        if !self
            .library
            .items
            .iter()
            .any(|s| s.id == id && s.pid.is_some())
        {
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
            self.layout.sidebar = Some(false);
            self.layout.drawer = Some(false);
        }
        self.activate(id);
        cx.notify();
    }
    pub(super) fn drag_out(&mut self, win: &mut Window, cx: &mut Cx) {
        self.layout.dragging = false;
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
}
