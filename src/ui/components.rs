//! Theme-aware GPUI primitives used by the workspace and its tool pages.
use super::{Act, Cx, Role, Typography, Workspace};
use crate::agents::{Preset, icons::ICONS};
use crate::extensions::themes;
use crate::extensions::themes::{BORDER, CANVAS, GOLD, LINE, MAIN, RAISED, SUB, SURFACE};
use gpui::{prelude::*, *};

pub(super) fn rgb(value: u32) -> Rgba {
    gpui::rgb(crate::extensions::themes::color(value))
}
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

/// Keep a fixed SVG raster in the atlas while the GPU scales the visible sprite.
pub(super) fn paint_mask(
    window: &mut Window,
    cx: &App,
    name: &'static str,
    target: Bounds<Pixels>,
    raster: Size<Pixels>,
    ink: Hsla,
) {
    // GPUI culls against the untransformed raster. Anchor it on a visible,
    // pixel-aligned point and order the layer by the final visible size.
    let visible = window.content_mask().bounds.intersect(&target);
    if visible.is_empty() {
        return;
    }
    let scale = window.scale_factor();
    let bounds = Bounds::centered_at(visible.center(), raster);
    let origin = bounds.origin.scale(scale).map(|p| p.round())
        + point(raster.width * 0.5, raster.height * 0.5).scale(scale);
    let transform = TransformationMatrix::unit()
        .translate(target.center().scale(scale))
        .scale(size(
            target.size.width / raster.width,
            target.size.height / raster.height,
        ))
        .translate(Point::default() - origin);
    window.paint_layer(visible, |window| {
        let _ = window.paint_svg(bounds, name.into(), transform, ink, cx);
    });
}

impl Preset {
    /// GPUI's svg() paints an alpha mask. Only the two monochrome marks use it.
    /// img() keeps the original gradients and brand colors across themes.
    pub(super) fn icon(self, size: f32) -> Div {
        let slot = div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center();
        let Some(mark) = ICONS.iter().find(|mark| mark.id == self.id) else {
            return slot.child(icon("shell", self.color, size));
        };
        let ink = match self.id {
            "grok" => Some(if themes::is_light() {
                0x050505
            } else {
                0xfcfcfc
            }),
            "pi" => Some(if themes::is_light() {
                0x111111
            } else {
                0xf6f6f6
            }),
            _ => None,
        };
        if let Some(color) = ink {
            return slot.child(
                svg()
                    .path(mark.path)
                    .size_full()
                    .text_color(gpui::rgb(color)),
            );
        }

        // Keep transparent product marks legible without recoloring the artwork.
        let backdrop = match (self.id, themes::is_light()) {
            ("traecli" | "opencode", true) => Some(0x0a0b0d),
            ("qwen", false) => Some(0xf6f6f6),
            _ => None,
        };
        let image = img(ImageSource::Resource(Resource::Embedded(mark.path.into())))
            .object_fit(ObjectFit::Contain)
            .size_full();
        slot.when_some(backdrop, |tile, color| {
            tile.bg(gpui::rgb(color))
                .rounded(px(size * 0.21))
                .p(px(size * 0.10))
        })
        .child(image)
    }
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
pub(super) fn label(t: impl Into<SharedString>, color: u32, role: Role) -> Div {
    div()
        .typography(role)
        .text_color(rgb(color))
        .whitespace_nowrap()
        .child(t.ui_text())
}

// Lay the label out against the final available width. An unconstrained
// intrinsic text measurement can otherwise clip the last glyph mid-character.
pub(super) fn fitted_label(text: impl Into<SharedString>, color: u32, role: Role) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .relative()
        .h(role.line_height())
        .child(label(text, color, role).absolute().inset_0().truncate())
}

pub(super) fn dot(color: u32) -> Div {
    div()
        .size(px(6.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(color))
}
pub(super) fn tag(t: impl Into<SharedString>) -> Div {
    chip(t, Role::Badge)
}
pub(super) fn keycap(t: impl Into<SharedString>) -> Div {
    chip(t, Role::Key)
}
fn chip(t: impl Into<SharedString>, role: Role) -> Div {
    label(t, SUB, role)
        .px(px(5.))
        .py(px(1.))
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
    label(t, MAIN, Role::Heading)
}

pub(super) fn deck_text(t: impl UiText, color: u32) -> Div {
    div()
        .typography(Role::Body)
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
    // GPUI accepts one hover style per element. Navigation supplies its own.
    pub(super) fn plain_button(
        &self,
        id: impl Into<ElementId>,
        act: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .rounded(px(6.))
            .cursor_pointer()
            .gap(px(7.))
            .px(px(9.))
            .h(px(29.))
            .flex_shrink_0()
            .on_click(cx.listener(move |w, _, window, cx| {
                cx.stop_propagation();
                w.apply(act.clone(), window, cx);
            }))
    }
    pub(super) fn button(&self, id: impl Into<ElementId>, act: Act, cx: &Cx) -> Stateful<Div> {
        self.plain_button(id, act, cx)
            .hover(|s| s.bg(rgb(0x232c40)).text_color(rgb(MAIN)))
            .active(|s| s.bg(rgb(LINE)))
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
            .child(label(title, CANVAS, Role::Emphasis))
    }
}
