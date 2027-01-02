use super::*;
use crate::extensions::themes::NAV_ACCENT;

/// Shared horizontal measure for Settings and the workspace tools. Keep the
/// scrollable viewport full width and inset its contents, not its scrollbar.
#[derive(Clone, Copy)]
pub(super) struct PageLayout {
    pub(super) width: f32,
    pub(super) inset: f32,
}

impl PageLayout {
    pub(super) fn new(window_width: f32, available: f32) -> Self {
        let pad = if window_width < 900. {
            20.
        } else {
            (available * 0.05).min(54.)
        };
        let width = (available - 2. * pad - 1.).min(1080.);
        Self {
            width,
            inset: (available - width) * 0.5,
        }
    }
}

pub(super) const CARD_INSET: f32 = 17.;
pub(super) const GAP: f32 = 15.;

// The tools share the assistant page's frame. Keep headers and tabs outside
// the scroll viewport, including on pages with independently scrolling panes.
pub(super) fn page() -> Div {
    col().relative().size_full().min_h_0()
}

pub(super) fn header(
    page: PageLayout,
    symbol: &'static str,
    title: &'static str,
    hint: &'static str,
) -> Div {
    row()
        .debug_selector(|| "tool-header".into())
        .px(px(page.inset))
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

pub(super) fn tabs(id: impl Into<ElementId>, page: PageLayout) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(|| "tool-tabs".into())
        .overflow_x_scroll()
        .flex_none()
        .h(Role::Body.line_height() + px(26.))
        .px(px(page.inset))
        .gap(px(if compact_tabs(page.width) { 5. } else { 15. }))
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

pub(super) fn content(page: PageLayout) -> Div {
    col()
        .debug_selector(|| "tool-body".into())
        .flex_1()
        .min_h_0()
        .px(px(page.inset))
        .py(px(20.))
        .gap(px(GAP))
}

pub(super) fn body(page: PageLayout, id: impl Into<ElementId>) -> Stateful<Div> {
    content(page).id(id)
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
    pub(super) fn field(&mut self, title: &str, value: &str, field: Field) {
        self.dialog.form = Default::default();
        self.dialog.form.insert(value);
        self.dialog.form_scroll = ScrollHandle::new();
        self.dialog.form_scroll.scroll_to_bottom();
        self.marked.clear();
        self.dialog.active = Some(Dialog::Field(title.into(), field));
    }
}
