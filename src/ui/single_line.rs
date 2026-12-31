//! Text geometry shared by single-line fields. Paint, mouse hit testing and
//! the platform IME all use the same shaped glyph positions.
use super::*;
use crate::extensions::themes::{self, NAV_ACCENT};
use std::{cell::RefCell, ops::Range};

#[derive(Default)]
pub(super) struct Viewport {
    pub(super) offset: Cell<Pixels>,
    pub(super) caret: Cell<Bounds<Pixels>>,
    pub(super) reveal: Cell<bool>,
}

impl Viewport {
    fn paint_selection(
        &self,
        line: &ShapedLine,
        height: Pixels,
        bounds: Bounds<Pixels>,
        head: usize,
        selection: Range<usize>,
        window: &mut Window,
    ) -> Pixels {
        let x = line.x_for_index(head);
        let width = (bounds.size.width - px(2.)).max(px(0.));
        // Keep the cursor in view without shifting long paths on every arrow press.
        let offset = self
            .offset
            .get()
            .clamp(x - width, x)
            .clamp(px(0.), (line.width - width).max(px(0.)));
        self.offset.set(offset);
        let left = bounds.left() - offset;
        let top = bounds.center().y - height / 2.;
        let caret = Bounds::new(point(left + x, top), size(px(1.5), height));
        self.caret.set(caret);
        if selection.is_empty() {
            window.paint_quad(fill(caret, rgb(NAV_ACCENT)));
        } else {
            let from = line.x_for_index(selection.start);
            let to = line.x_for_index(selection.end);
            window.paint_quad(fill(
                Bounds::new(
                    point(left + from.min(to), top),
                    size((to - from).abs(), height),
                ),
                gpui::rgb(themes::source().selection),
            ));
        }
        left
    }
}

pub(super) struct Selection {
    pub(super) viewport: Rc<Viewport>,
    pub(super) scroll: ScrollHandle,
    pub(super) head: usize,
    pub(super) range: Range<usize>,
}

pub(super) fn render(
    text: SharedString,
    color: u32,
    role: Role,
    active: Option<Selection>,
) -> (impl IntoElement, impl Fn(Pixels) -> usize + Clone) {
    let reveal = active
        .as_ref()
        .filter(|s| s.viewport.reveal.replace(false))
        .map(|s| s.scroll.clone());
    let hit = Rc::new(RefCell::new(None::<(ShapedLine, Pixels)>));
    let painted = hit.clone();
    let index = move |x: Pixels| {
        hit.borrow()
            .as_ref()
            .map_or(0, |(line, left)| line.closest_index_for_x(x - *left))
    };
    let view = canvas(
        move |bounds, win, _| {
            if let Some(scroll) = reveal {
                reveal_field(&scroll, bounds, win);
            }
        },
        move |bounds, _, win, cx| {
            let run = TextRun {
                len: text.len(),
                font: win.text_style().font(),
                color: rgb(color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = win
                .text_system()
                .shape_line(text, role.size(), &[run], None);
            let height = role.line_height();
            let left = if let Some(s) = active {
                s.viewport
                    .paint_selection(&line, height, bounds, s.head, s.range, win)
            } else {
                bounds.left()
            };
            let origin = point(left, bounds.center().y - height / 2.);
            let _ = line.paint(origin, height, win, cx);
            painted.replace(Some((line, origin.x)));
        },
    )
    .size_full();
    (view, index)
}

fn reveal_field(scroll: &ScrollHandle, field: Bounds<Pixels>, window: &mut Window) {
    let bounds = scroll.bounds();
    let padding = px(36.);
    let delta = (bounds.top() + padding - field.top()).max(px(0.))
        + (bounds.bottom() - padding - field.bottom()).min(px(0.));
    let offset = scroll.offset();
    let y = (offset.y + delta).clamp(-scroll.max_offset().height, px(0.));
    if y != offset.y {
        scroll.set_offset(point(offset.x, y));
        window.request_animation_frame();
    }
}
