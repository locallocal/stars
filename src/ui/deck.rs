use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::ui::settings::shortcuts::Binding;

mod agents;
pub(super) use agents::agent_grid;

pub(super) const INSET: f32 = 24.;
pub(super) const CARD_INSET: f32 = 17.;
pub(super) const GAP: f32 = 15.;

// The tools share the assistant page's frame. Keep headers and tabs outside
// the scroll viewport, including on pages with independently scrolling panes.
pub(super) fn page() -> Div {
    col().relative().size_full().min_h_0()
}

pub(super) fn header(symbol: &'static str, title: &'static str, hint: &'static str) -> Div {
    row()
        .debug_selector(|| "tool-header".into())
        .px(px(INSET))
        .pt(px(19.))
        .pb(px(11.))
        // Pages with tabs show the divider below the tabs instead.
        .border_b_1()
        .border_color(transparent_black())
        .gap(px(12.))
        .flex_none()
        .child(icon(symbol, NAV_ACCENT, 26.))
        .child(
            col()
                .debug_selector(|| "tool-heading".into())
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(label(title, MAIN, Role::Page).whitespace_normal())
                .child(label(hint, SUB, Role::Hint).whitespace_normal()),
        )
}

pub(super) fn compact_tabs(width: f32) -> bool {
    px(width) < Role::Body.width_for(88) + px(130.)
}

pub(super) fn tabs(id: impl Into<ElementId>, width: f32) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(|| "tool-tabs".into())
        .overflow_x_scroll()
        .flex_none()
        .h(Role::Body.line_height() + px(26.))
        .px(px(20.))
        .gap(px(if compact_tabs(width) { 5. } else { 15. }))
        .border_b_1()
        .border_color(rgb(BORDER))
}

pub(super) fn tab_label(text: impl Into<SharedString>, selected: bool) -> Div {
    label(
        text,
        if selected { NAV_ACCENT } else { SUB },
        if selected { Role::Emphasis } else { Role::Body },
    )
}

pub(super) fn content() -> Div {
    col()
        .debug_selector(|| "tool-body".into())
        .flex_1()
        .min_h_0()
        .px(px(INSET))
        .py(px(20.))
        .gap(px(GAP))
}

pub(super) fn body(id: impl Into<ElementId>) -> Stateful<Div> {
    content().id(id)
}

pub(super) fn card() -> Div {
    deck_card().p(px(CARD_INSET)).gap(px(13.))
}

pub(super) fn intro() -> Div {
    let accent = Hsla::from(rgb(NAV_ACCENT));
    let surface = Hsla::from(rgb(SURFACE));
    row()
        .flex_none()
        .rounded(px(12.))
        .border_1()
        .border_color(accent.opacity(0.24))
        .bg(linear_gradient(
            95.,
            linear_color_stop(surface, 0.),
            linear_color_stop(surface.blend(accent.opacity(0.095)), 1.),
        ))
        .px(px(22.))
        .py(px(18.))
        .gap(px(18.))
}

// The orbit is a tinted mask so it follows both built-in and imported themes.
pub(super) fn orbit([first, second, third]: [AnyElement; 3]) -> Div {
    let accent = Hsla::from(rgb(NAV_ACCENT));
    let mut art = div().relative().w(px(280.)).h(px(124.)).flex_none().child(
        svg()
            .path("bot-orbit")
            .size_full()
            .text_color(accent.opacity(0.67)),
    );
    for (x, y, item) in [
        (140., 62., None),
        (62., 48., Some(first)),
        (177., 19., Some(second)),
        (213., 80., Some(third)),
    ] {
        let radius = if item.is_some() { 17. } else { 26. };
        let node = row()
            .absolute()
            .top(px(y - radius))
            .left(px(x - radius))
            .size(px(2. * radius))
            .justify_center()
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(accent.opacity(0.33))
            .rounded_full()
            .shadow(vec![BoxShadow {
                color: accent.opacity(0.17),
                offset: Point::default(),
                blur_radius: px(13.),
                spread_radius: px(2.),
            }]);
        art = art.child(match item {
            None => node.child(icon("logo", NAV_ACCENT, 28.)),
            Some(art) => node.child(art),
        });
    }
    art
}

pub(super) fn tile(symbol: &'static str, accent: u32) -> Div {
    row()
        .size(px(33.))
        .flex_none()
        .rounded(px(9.))
        .justify_center()
        .bg(Hsla::from(rgb(accent)).opacity(0.11))
        .child(icon(symbol, accent, 18.))
}

pub(super) fn button_height() -> Pixels {
    (Role::Body.line_height() + px(12.)).max(px(31.))
}

impl Workspace {
    pub(super) fn page_primary(
        &self,
        id: impl Into<ElementId>,
        action: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        let accent = Hsla::from(rgb(NAV_ACCENT));
        self.plain_button(id, action, cx)
            .h(button_height())
            .px(px(13.))
            .rounded(px(7.))
            .bg(accent)
            .hover(move |b| b.bg(accent.blend(Hsla::from(rgb(MAIN)).opacity(0.13))))
            .active(move |b| b.bg(accent.blend(Hsla::from(rgb(CANVAS)).opacity(0.12))))
    }

    pub(super) fn page_secondary(
        &self,
        id: impl Into<ElementId>,
        action: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        layout::Sidebar::interactive(self.plain_button(id, action, cx), false)
            .h(button_height())
            .bg(rgb(RAISED))
            .border_1()
            .border_color(rgb(BORDER))
    }

    pub(super) fn page_refresh(&self, id: &'static str, action: Act, cx: &Cx) -> Stateful<Div> {
        self.nav_glyph(id, "reload", action, cx)
            .debug_selector(|| "tool-refresh".into())
            .tooltip(layout::hint("刷新".ui_text(), None))
    }

    pub(super) fn page_tab(
        &self,
        id: impl Into<ElementId>,
        action: Act,
        selected: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.plain_button(id, action, cx)
            .h_full()
            .rounded_none()
            .border_b_2()
            .border_color(if selected {
                Hsla::from(rgb(NAV_ACCENT))
            } else {
                transparent_black()
            })
            .hover(|d| d.bg(Hsla::from(rgb(MAIN)).opacity(0.04)))
    }
}

impl Workspace {
    pub(super) fn open_run_preview(&mut self, session: i64, target: String) {
        self.run_bounds.set(None);
        self.run_preview = Some((session, target));
        self.send(Cmd::RunPreview(self.run_preview.clone()));
    }
    pub(super) fn close_run_preview(&mut self) {
        if self.run_preview.take().is_some() {
            self.send(Cmd::RunPreview(None));
        }
        self.run_bounds.set(None);
    }
    pub(super) fn run_surface(&self, _cx: &Cx) -> AnyElement {
        let tx = self.tx.clone();
        let last = self.run_bounds.clone();
        // Native WebKit surfaces sit above GPUI overlays.
        let show = self.dialog.active.is_none() && self.dropdown.is_none();
        let live = self.run_preview.is_some();
        col()
            .flex_1()
            .min_h_0()
            .relative()
            .justify_center()
            .items_center()
            .gap(px(9.))
            .bg(rgb(CODE))
            .rounded(px(7.))
            .child(icon("browser", if live { BLUE } else { MUTED }, 21.))
            .child(label(
                if live {
                    "在本机 WebKit 中预览"
                } else {
                    "选择执行 Agent 并打开本机页面"
                },
                SUB,
                Role::Hint,
            ))
            .when(live, |el| {
                el.child(
                    canvas(
                        |_, _, _| (),
                        move |area, _, win, _| {
                            let area = area.intersect(&win.content_mask().bounds);
                            let origin = win.bounds().origin + area.origin;
                            let bounds = if show
                                && area.size.height >= px(115.)
                                && area.size.width >= px(300.)
                            {
                                [origin.x, origin.y, area.size.width, area.size.height]
                                    .map(|n| f32::from(n) as f64)
                            } else {
                                [0.; 4]
                            };
                            if last.get() != Some(bounds)
                                && tx.try_send(Cmd::RunBounds(bounds)).is_ok()
                            {
                                last.set(Some(bounds));
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .into_any_element()
    }
    pub(super) fn field(&mut self, title: &str, value: &str, field: Field) {
        self.dialog.form = Default::default();
        self.dialog.form.insert(value);
        self.dialog.form_scroll = ScrollHandle::new();
        self.dialog.form_scroll.scroll_to_bottom();
        self.marked.clear();
        self.dialog.active = Some(Dialog::Field(title.into(), field));
    }
    pub(super) fn navigation(&self, sidebar: Option<layout::Sidebar>, cx: &Cx) -> Stateful<Div> {
        let mut list = layout::Sidebar::section()
            .id("workspace-page-links")
            .flex_shrink_0();
        for (deck, symbol, title, needs) in [
            (Deck::ProjectBot, "sparkle", "项目 Bot", 0),
            (
                Deck::Tasks,
                "grid",
                "任务面板",
                self.project.as_ref().map_or(0, |p| {
                    self.bots.task_count(self.workspace.project_root(&p.root))
                }),
            ),
            (Deck::Runs, "runs", "任务编排", self.runs.needs()),
            (Deck::Race, "race", "方案对比", 0),
            (Deck::Bots, "bots", "助手", self.bots.needs()),
            (Deck::Issues, "issues", "外部任务", 0),
            (Deck::Hosts, "hosts", "运行环境", 0),
        ] {
            if sidebar.is_some() && matches!(deck, Deck::Bots | Deck::Hosts) {
                continue;
            }
            if self.project.is_none() && !matches!(deck, Deck::Bots | Deck::Hosts) {
                continue;
            }
            let selected = self.deck == Some(deck);
            let action = if deck == Deck::Bots && needs > 0 && !selected {
                Act::Bots(bots::Action::Inbox)
            } else {
                Act::Deck((!selected).then_some(deck))
            };
            let button = self
                .plain_button(symbol, action, cx)
                .debug_selector(move || format!("nav-{symbol}"));
            let item = if let Some(sidebar) = sidebar {
                let entry = layout::Sidebar::item(button, symbol, title, selected);
                if needs > 0 {
                    entry.child(label(needs.to_string(), NAV_ACCENT, Role::Number))
                } else if deck == Deck::Runs {
                    sidebar.with_shortcut(entry, self.shortcut_label(Binding::Runs))
                } else {
                    entry
                }
            } else {
                layout::Sidebar::rail_item(button, symbol, title, selected).when(needs > 0, |el| {
                    el.child(dot(NAV_ACCENT).absolute().right(px(1.)).top(px(1.)))
                })
            };
            list = list.child(item);
        }
        list
    }
}
