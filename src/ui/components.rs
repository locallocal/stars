//! Theme-aware GPUI primitives used by the workspace and its tool pages.
use super::{Act, Cx, Workspace};
use crate::extensions::themes::{BORDER, CANVAS, GOLD, LINE, MAIN, RAISED, SUB, SURFACE};
use gpui::{prelude::*, *};

pub(super) fn rgb(value: u32) -> Rgba {
    gpui::rgb(crate::extensions::themes::color(value))
}
pub(super) const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};
pub(super) const MOD: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl "
};
pub(super) fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub(super) fn col() -> Div {
    div().flex().flex_col()
}
pub(super) fn grow() -> Div {
    div().flex_1().min_w_0()
}
pub(super) fn icon(name: &'static str, color: u32, n: f32) -> Svg {
    svg()
        .path(name)
        .size(px(n))
        .flex_shrink_0()
        .text_color(rgb(color))
}
/// Owned strings are user or project data unless explicitly translated.
pub(super) trait UiText: Into<SharedString> {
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
pub(super) fn label(t: impl Into<SharedString>, color: u32, n: f32) -> Div {
    div()
        .text_size(px(n))
        .text_color(rgb(color))
        .whitespace_nowrap()
        .child(t.ui_text())
}
pub(super) fn mono(t: impl Into<SharedString>, color: u32, n: f32) -> Div {
    let value: SharedString = t.into();
    label(value, color, n).font_family(MONO)
}
pub(super) fn dot(color: u32) -> Div {
    div()
        .size(px(6.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(color))
}
pub(super) fn tag(t: impl Into<SharedString>) -> Div {
    label(t, SUB, 10.)
        .font_family(MONO)
        .px(px(5.))
        .line_height(px(17.))
        .rounded(px(4.))
        .bg(rgb(RAISED))
        .border_1()
        .border_color(rgb(LINE))
}

pub(super) fn deck_card() -> Div {
    col()
        .min_w_0()
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(12.))
        .p(px(16.))
        .gap(px(10.))
}

pub(super) fn deck_title(t: impl UiText) -> Div {
    label(t, MAIN, 14.).font_weight(FontWeight::SEMIBOLD)
}

pub(super) fn deck_text(t: impl UiText, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(19.))
        .text_color(rgb(color))
        .child(t.ui_text())
}

pub(super) fn deck_overlay(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x030509bf))
}

impl Workspace {
    pub(super) fn button(&self, id: impl Into<ElementId>, act: Act, cx: &Cx) -> Stateful<Div> {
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
    pub(super) fn glyph(
        &self,
        id: &'static str,
        symbol: &'static str,
        act: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.button(id, act, cx)
            .size(px(27.))
            .px_0()
            .justify_center()
            .child(icon(symbol, SUB, 15.))
    }
}

impl Workspace {
    pub(super) fn primary(
        &self,
        id: &'static str,
        title: &'static str,
        act: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .rounded(px(7.))
            .cursor_pointer()
            .flex_shrink_0()
            .on_click(cx.listener(move |w, _, win, cx| w.apply(act.clone(), win, cx)))
            .px(px(15.))
            .justify_center()
            .h(px(33.))
            .bg(rgb(GOLD))
            .hover(|d| d.bg(rgb(0xffba4c)))
            .child(label(title, CANVAS, 13.).font_weight(FontWeight::SEMIBOLD))
    }
}
