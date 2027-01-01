//! Read the scrollable content's geometry at paint time so resizing a pane or
//! changing fonts updates the thumbs without a separate measurement pass.
use super::*;

pub(super) const TRACK: Pixels = px(10.);

pub(super) fn display_width(line: &str) -> usize {
    line.split('\t')
        .map(unicode_width::UnicodeWidthStr::width)
        .sum::<usize>()
        + line.matches('\t').count() * 4
}

struct Bar {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
}

fn bar(axis: Axis, scroll: &ScrollHandle) -> Option<Bar> {
    let bounds = scroll.bounds();
    let length = bounds.size.along(axis);
    let max = scroll.max_offset().along(axis);
    if max <= px(0.) || length <= TRACK {
        return None;
    }
    let track = Bounds::new(
        bounds
            .origin
            .apply_along(axis.invert(), |v| v + bounds.size.along(axis.invert())),
        bounds.size.apply_along(axis.invert(), |_| TRACK),
    );
    let span = (length * (length / (length + max)))
        .max(px(24.).min(length / 2.))
        .min(length - px(6.));
    let fraction = (-scroll.offset().along(axis) / max).clamp(0., 1.);
    let thumb = Bounds::new(
        track
            .origin
            .apply_along(axis, |v| v + (length - span) * fraction),
        track.size.apply_along(axis, |_| span),
    );
    Some(Bar { track, thumb })
}

pub(super) struct Drag {
    axis: Axis,
    grab: Pixels,
    scroll: ScrollHandle,
}

impl Drag {
    fn start(axis: Axis, position: Point<Pixels>, scroll: &ScrollHandle, bar: &Bar) -> Self {
        let within = position.along(axis) - bar.thumb.origin.along(axis);
        let grab = if (px(0.)..=bar.thumb.size.along(axis)).contains(&within) {
            within
        } else {
            bar.thumb.size.along(axis) / 2.
        };
        let drag = Self {
            axis,
            grab,
            scroll: scroll.clone(),
        };
        drag.update(position);
        drag
    }

    fn begin(position: Point<Pixels>, scroll: &ScrollHandle) -> Option<Self> {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            if let Some(bar) = bar(axis, scroll)
                && bar.track.contains(&position)
            {
                return Some(Self::start(axis, position, scroll, &bar));
            }
        }
        None
    }

    fn update(&self, position: Point<Pixels>) {
        let scroll = &self.scroll;
        let axis = self.axis;
        let Some(bar) = bar(axis, scroll) else { return };
        let travel = bar.track.size.along(axis) - bar.thumb.size.along(axis);
        let delta = position.along(axis) - bar.track.origin.along(axis) - self.grab;
        let offset = -scroll.max_offset().along(axis) * (delta / travel).clamp(0., 1.);
        scroll.set_offset(scroll.offset().apply_along(axis, |_| offset));
    }
}

impl Workspace {
    pub(super) fn finish_scrollbar(&mut self, cx: &mut Cx) -> bool {
        if self.layout.scrollbar.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn move_scrollbar(&mut self, event: &MouseMoveEvent, cx: &mut Cx) -> bool {
        if !event.dragging() {
            return self.finish_scrollbar(cx);
        }
        if let Some(drag) = &self.layout.scrollbar {
            drag.update(event.position);
            cx.notify();
            return true;
        }
        false
    }
}

fn paint_thumb(thumb: Bounds<Pixels>, window: &mut Window) {
    let hovered = thumb.contains(&window.mouse_position());
    let color = Hsla::from(rgb(if hovered { SUB } else { MUTED }));
    window.paint_quad(fill(thumb.inset(px(2.)), color.opacity(0.78)).corner_radii(px(3.)));
}

fn paint_bars(scroll: &ScrollHandle, window: &mut Window) {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        if let Some(bar) = bar(axis, scroll) {
            paint_thumb(bar.thumb, window);
        }
    }
}

fn scroll_wheel(scroll: &ScrollHandle, event: &ScrollWheelEvent, window: &Window, cx: &mut Cx) {
    let max = scroll.max_offset();
    let mut delta = event.delta.pixel_delta(window.line_height());
    // Some platforms already translate Shift+wheel into a horizontal delta.
    let shift = event.shift && delta.x == px(0.) && max.width > px(0.);
    if shift {
        delta = point(delta.y, px(0.));
    }
    // Only bubble to the conversation at an edge of the code block.
    let offset = scroll.offset();
    let next = point(
        (offset.x + delta.x).clamp(-max.width, px(0.)),
        (offset.y + delta.y).clamp(-max.height, px(0.)),
    );
    if next != offset || shift {
        cx.stop_propagation();
    }
    if next != offset {
        scroll.set_offset(next);
        cx.notify();
    }
}

pub(super) fn scrollbar_layer(scroll: ScrollHandle, cx: &Cx) -> Div {
    let wheel = scroll.clone();
    let pressed = scroll.clone();
    div()
        .absolute()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |w, event: &MouseDownEvent, _, cx| {
                if let Some(drag) = Drag::begin(event.position, &pressed) {
                    w.layout.scrollbar = Some(drag);
                    cx.stop_propagation();
                    cx.notify();
                }
            }),
        )
        .on_scroll_wheel(
            cx.listener(move |_, event, window, cx| scroll_wheel(&wheel, event, window, cx)),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| paint_bars(&scroll, window),
            )
            .size_full(),
        )
}

// Keep the same lifetime and identity as the original scrollable div. Different
// tabs get independent offsets without retaining handles for unmounted pages.
#[derive(IntoElement)]
struct PageBody {
    content: Stateful<Div>,
    workspace: Entity<Workspace>,
}

impl RenderOnce for PageBody {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = Element::id(&self.content).expect("scrollable page requires an id");
        let handle = window.use_keyed_state(id, cx, |_, _| ScrollHandle::new());
        let scroll = handle.read(cx).clone();
        self.workspace
            .update(cx, |_, cx| tracked_page_viewport(self.content, &scroll, cx))
    }
}

pub(super) fn page_viewport(content: Stateful<Div>, cx: &Cx) -> Div {
    col().flex_1().min_w_0().min_h_0().child(PageBody {
        content,
        workspace: cx.entity(),
    })
}

pub(super) fn tracked_page_viewport(content: Stateful<Div>, scroll: &ScrollHandle, cx: &Cx) -> Div {
    let pressed = scroll.clone();
    let wheel = scroll.clone();
    let track = div()
        .debug_selector(|| "page-scrollbar".into())
        .size_full()
        // Leave move and release events visible to the workspace drag handler.
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |w, e: &MouseDownEvent, _, cx| {
                if let Some(bar) = bar(Axis::Vertical, &pressed) {
                    w.layout.scrollbar =
                        Some(Drag::start(Axis::Vertical, e.position, &pressed, &bar));
                    cx.stop_propagation();
                    cx.notify();
                }
            }),
        )
        .on_scroll_wheel(cx.listener(move |_, e, window, cx| scroll_wheel(&wheel, e, window, cx)));
    let handle = scroll.clone();
    // The content is prepainted first. Only mount a hit target when it actually
    // overflows, and pin it to the visible edge of horizontally clipped tools.
    let layer = canvas(
        move |_, window, cx| {
            let mut bar = bar(Axis::Vertical, &handle)?;
            let visible = handle.bounds().intersect(&window.content_mask().bounds);
            if visible.is_empty() || visible.size.width < TRACK {
                return None;
            }
            bar.track.origin.x = visible.right() - TRACK;
            bar.thumb.origin.x = bar.track.origin.x;
            let mut track = track.into_any_element();
            track.prepaint_as_root(
                bar.track.origin,
                bar.track.size.map(AvailableSpace::Definite),
                window,
                cx,
            );
            Some((track, bar.thumb))
        },
        |_, state, window, cx| {
            if let Some((mut track, thumb)) = state {
                track.paint(window, cx);
                paint_thumb(thumb, window);
            }
        },
    );
    col()
        .relative()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .child(
            content
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(scroll),
        )
        .child(layer.absolute().inset_0())
}

/// The sidebar's right inset leaves room for a track outside the rows and
/// before the resize grip. Keep native wheel handling over the content.
pub(super) fn vertical_viewport(content: Stateful<Div>, scroll: &ScrollHandle, cx: &Cx) -> Div {
    col()
        .relative()
        .min_h_0()
        .flex_1()
        .child(
            content
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(scroll),
        )
        .child(
            scrollbar_layer(scroll.clone(), cx)
                .debug_selector(|| "sidebar-scrollbar".into())
                .top_0()
                .right(-TRACK)
                .w(TRACK)
                .h_full()
                .overflow_hidden(),
        )
}

pub(super) fn inline_viewport(list: UniformList, scroll: ScrollHandle, cx: &Cx) -> Div {
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .right(TRACK)
                .bottom(TRACK)
                .child(list.size_full()),
        )
        .child(scrollbar_layer(scroll, cx).inset_0())
}
