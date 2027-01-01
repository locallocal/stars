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
        if !selection.is_empty() {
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
    pub(super) scroll: Option<ScrollHandle>,
    pub(super) head: usize,
    pub(super) range: Range<usize>,
}

pub(super) fn render(
    text: SharedString,
    color: u32,
    role: Role,
    active: Option<Selection>,
) -> (impl IntoElement, impl Fn(Pixels) -> usize + Clone) {
    let reveal_scroll = active
        .as_ref()
        .filter(|s| s.viewport.reveal.replace(false))
        .and_then(|s| s.scroll.clone());
    let hit = Rc::new(RefCell::new(None::<(ShapedLine, Pixels)>));
    let painted = hit.clone();
    let index = move |x: Pixels| {
        hit.borrow()
            .as_ref()
            .map_or(0, |(line, left)| line.closest_index_for_x(x - *left))
    };
    let view = canvas(
        move |bounds, win, cx| {
            if let Some(scroll) = reveal_scroll {
                reveal(&scroll, bounds, px(36.), win, cx);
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
            let left = if let Some(s) = &active {
                s.viewport
                    .paint_selection(&line, height, bounds, s.head, s.range.clone(), win)
            } else {
                bounds.left()
            };
            let origin = point(left, bounds.center().y - height / 2.);
            let _ = line.paint(origin, height, win, cx);
            if let Some(s) = active {
                win.paint_quad(fill(s.viewport.caret.get(), rgb(NAV_ACCENT)));
            }
            painted.replace(Some((line, origin.x)));
        },
    )
    .size_full();
    (view, index)
}

// Follow a field or caret only when editing. User-initiated wheel scrolling
// remains independent while reading previous lines of a draft.
pub(super) fn reveal(
    scroll: &ScrollHandle,
    field: Bounds<Pixels>,
    padding: Pixels,
    window: &Window,
    cx: &mut App,
) {
    let bounds = scroll.bounds();
    let delta = (bounds.top() + padding - field.top()).max(px(0.))
        + (bounds.bottom() - padding - field.bottom()).min(px(0.));
    let offset = scroll.offset();
    let y = (offset.y + delta).clamp(-scroll.max_offset().height, px(0.));
    if y != offset.y {
        scroll.set_offset(point(offset.x, y));
        let view = window.current_view();
        cx.defer(move |cx| cx.notify(view));
    }
}
