//! One transient list above the page or dialog. The trigger's painted bounds
//! include any scrolling and sidebar offsets in its ancestors.
use super::*;
use crate::extensions::themes::NAV_ACCENT;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Space(spaces::Picker),
    Usage(usize),
    LaunchHost,
    LaunchAccount,
    Runs,
    Bot(bots::Picker),
}

impl Kind {
    fn row_id(self) -> &'static str {
        match self {
            Self::Space(_) => "space-pick",
            Self::Usage(_) => "obs-pick",
            Self::LaunchHost => "launcher-host-option",
            Self::LaunchAccount => "launcher-account-option",
            Self::Runs => "run-pick",
            Self::Bot(_) => "bot-option",
        }
    }

    fn minimum_width(self) -> Pixels {
        match self {
            Self::Usage(1) | Self::Bot(bots::Picker::Project) => px(380.),
            Self::Runs => px(450.).max(Role::Body.width_for(45) + px(110.)),
            _ => px(212.),
        }
    }
}

pub(super) struct Choice {
    title: String,
    selected: bool,
    action: Act,
    pub(super) icon: Option<&'static str>,
    pub(super) status: Option<(&'static str, u32, String)>,
}

impl Choice {
    pub(super) fn new(title: String, selected: bool, action: Act) -> Self {
        Self {
            title,
            selected,
            action,
            icon: None,
            status: None,
        }
    }
}

pub(super) struct Menu {
    kind: Kind,
    anchor: Bounds<Pixels>,
    items: Vec<Choice>,
    cursor: usize,
    scroll: UniformListScrollHandle,
}

// The panel has a 1 px border and 5 px padding on each edge.
const PANEL_PADDING: Pixels = px(12.);
const MARGIN: Pixels = px(10.);

impl Menu {
    fn bounds(&self, viewport: Size<Pixels>) -> Bounds<Pixels> {
        let anchor = self.anchor;
        let gap = px(5.);
        let row_height = row_height();
        let width = anchor
            .size
            .width
            .max(self.kind.minimum_width())
            .min(viewport.width - MARGIN * 2.);
        let desired = row_height * self.items.len().min(8) as f32 + PANEL_PADDING;
        let below = viewport.height - anchor.bottom() - MARGIN - gap;
        let above = anchor.top() - MARGIN - gap;
        let flip = below < desired && above > below;
        let height = desired
            .min(below.max(above))
            .max(row_height + PANEL_PADDING);
        let y = if flip {
            anchor.top() - gap - height
        } else {
            anchor.bottom() + gap
        };
        let x = anchor
            .left()
            .min(viewport.width - MARGIN - width)
            .max(MARGIN);
        Bounds::new(point(x, y), size(width, height))
    }
}

fn row_height() -> Pixels {
    deck::button_height() + px(3.)
}

impl Workspace {
    pub(super) fn dropdown_open(&self, kind: Kind) -> bool {
        self.dropdown.as_ref().is_some_and(|menu| menu.kind == kind)
    }

    pub(super) fn dropdown_button(
        &self,
        id: impl Into<ElementId>,
        kind: Kind,
        cx: &Cx,
    ) -> Stateful<Div> {
        let bounds = Rc::new(Cell::default());
        self.page_secondary(id, Act::Dropdown(kind, bounds.clone()), cx)
            .relative()
            .when(self.dropdown_open(kind), |d| {
                d.border_color(rgb(NAV_ACCENT))
            })
            .child(
                // The canvas fills the inside of the button's 1 px border.
                canvas(|_, _, _| (), move |b, _, _, _| bounds.set(b.dilate(px(1.))))
                    .absolute()
                    .inset_0(),
            )
    }

    pub(super) fn toggle_dropdown(&mut self, kind: Kind, anchor: Bounds<Pixels>) {
        if self.dropdown.take().is_some_and(|menu| menu.kind == kind) {
            return;
        }
        if kind == Kind::Space(spaces::Picker::Workspaces) {
            // Refresh attention counts on demand, without polling while closed.
            self.send(Cmd::RefreshWorkspace);
        }
        let items = match kind {
            Kind::Space(picker) => self.space_choices(picker),
            Kind::Usage(k) => self.obs_choices(k),
            Kind::LaunchHost => self.launch_host_choices(),
            Kind::LaunchAccount => self.launch_account_choices(),
            Kind::Runs => self.run_choices(),
            Kind::Bot(picker) => self.bot_choices(picker),
        };
        if items.is_empty() {
            return;
        }
        let cursor = items.iter().position(|item| item.selected).unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(cursor, ScrollStrategy::Center);
        self.dropdown = Some(Menu {
            kind,
            anchor,
            items,
            cursor,
            scroll,
        });
    }

    pub(super) fn refresh_workspace_menu(&mut self) {
        if !self.dropdown_open(Kind::Space(spaces::Picker::Workspaces)) {
            return;
        }
        let items = self.space_choices(spaces::Picker::Workspaces);
        if let Some(menu) = &mut self.dropdown {
            menu.cursor = menu.cursor.min(items.len().saturating_sub(1));
            menu.items = items;
        }
    }

    pub(super) fn dismiss_stale_dropdown(&mut self) {
        let Some(menu) = &self.dropdown else { return };
        let valid = match menu.kind {
            Kind::Usage(_) => self.obs.visible && self.dialog.active.is_none(),
            Kind::LaunchHost if matches!(self.dialog.active, Some(Dialog::Quick)) => {
                self.project.is_some()
            }
            Kind::LaunchHost | Kind::LaunchAccount => {
                self.project.is_some()
                    && self.deck.is_none()
                    && self.dialog.active.is_none()
                    && !self.obs.visible
            }
            Kind::Runs => self.can_switch_runs() && self.dialog.active.is_none(),
            Kind::Space(spaces::Picker::Workspaces | spaces::Picker::Project) => {
                self.dialog.active.is_none() || self.project_composing()
            }
            Kind::Space(_) => matches!(
                self.dialog.active,
                Some(Dialog::Space(spaces::Form::Add(_)))
            ),
            Kind::Bot(kind) => self.bot_dropdown_available(kind),
        };
        if !valid {
            self.dropdown = None;
        }
    }

    pub(super) fn dropdown_key(&mut self, key: &str, window: &mut Window, cx: &mut Cx) {
        let Some(menu) = &mut self.dropdown else {
            return;
        };
        let count = menu.items.len();
        match key {
            "escape" | "esc" | "tab" => self.dropdown = None,
            "enter" => {
                let action = menu.items[menu.cursor].action.clone();
                self.apply(action, window, cx);
            }
            "up" | "down" | "home" | "end" => {
                menu.cursor = match key {
                    "up" => (menu.cursor + count - 1) % count,
                    "down" => (menu.cursor + 1) % count,
                    "home" => 0,
                    _ => count - 1,
                };
                menu.scroll
                    .scroll_to_item(menu.cursor, ScrollStrategy::Center);
            }
            _ => return,
        }
        cx.notify();
    }

    fn dropdown_row(&self, i: usize, cx: &Cx) -> Option<Stateful<Div>> {
        let menu = self.dropdown.as_ref()?;
        let item = menu.items.get(i)?;
        let id = menu.kind.row_id();
        let ink = if item.selected { NAV_ACCENT } else { MAIN };
        let role = if menu.kind == Kind::Usage(1) && i > 0 {
            Role::Code
        } else {
            Role::Body
        };
        let mut button = self
            .plain_button((id, i), item.action.clone(), cx)
            .debug_selector(move || format!("{id}-{i}"))
            .w_full()
            .h(row_height())
            .tooltip(layout::hint(item.title.clone().into(), None))
            .when_some(item.icon, |b, name| b.child(icon(name, SUB, 14.)));
        if let Some((_, color, _)) = item.status {
            button = button.child(dot(color));
        }
        button = button.child(fitted_label(item.title.clone(), ink, role));
        if let Some((status, color, time)) = &item.status {
            button = button
                .child(label(*status, *color, Role::Badge))
                .child(label(time.clone(), MUTED, Role::Key));
        }
        Some(
            layout::Sidebar::interactive(button, menu.cursor == i)
                .when(item.selected, |b| b.child(icon("check", NAV_ACCENT, 14.))),
        )
    }

    pub(super) fn dropdown_layer(&self, viewport: Size<Pixels>, cx: &Cx) -> Option<AnyElement> {
        let menu = self.dropdown.as_ref()?;
        let anchor = menu.anchor;
        let bounds = menu.bounds(viewport);
        let list = uniform_list(
            "dropdown-options",
            menu.items.len(),
            cx.processor(|w, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| w.dropdown_row(i, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(menu.scroll.clone())
        .size_full();
        let overflow = row_height() * menu.items.len() as f32 > bounds.size.height - PANEL_PADDING;
        let close = cx.listener(|w, _: &(), _, cx| {
            w.dropdown = None;
            cx.notify();
        });
        let panel = col()
            .id("dropdown-panel")
            .debug_selector(|| "dropdown-panel".into())
            .relative()
            .w(bounds.size.width)
            .h(bounds.size.height)
            .p(px(5.))
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(SURFACE))
            .shadow_lg()
            .occlude()
            .child(self.caret.cover())
            .on_mouse_down_out(cx.listener(move |w, e: &MouseDownEvent, _, cx| {
                if !anchor.contains(&e.position) {
                    w.dropdown = None;
                    cx.notify();
                }
            }))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .relative()
                    .size_full()
                    .when(overflow, |d| d.pr(scrollbars::TRACK))
                    .child(list)
                    .when(overflow, |d| {
                        d.child(
                            scrollbars::scrollbar_layer(
                                menu.scroll.0.borrow().base_handle.clone(),
                                cx,
                            )
                            .top_0()
                            .right_0()
                            .w(scrollbars::TRACK)
                            .h_full(),
                        )
                    }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        // Scrolling the page moves the trigger. Scrolls inside the
                        // menu stay local even at the first and last row.
                        window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture && !bounds.contains(&e.position) {
                                close(&(), window, cx);
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        Some(
            anchored()
                .position(bounds.origin)
                .snap_to_window_with_margin(MARGIN)
                .child(panel)
                .into_any_element(),
        )
    }
}
