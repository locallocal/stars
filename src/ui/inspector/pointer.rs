//! Hit testing uses the shaped visible lines, including their actual scroll
//! offsets. Only display coordinates expand tabs. The selection stays in UTF-8.
use super::*;
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Pointer {
    painted: Rc<RefCell<Vec<Line>>>,
    drag: Option<Drag>,
}

struct Line {
    index: usize,
    old: Option<bool>,
    layout: TextLayout,
}

struct Drag {
    old: Option<bool>,
    position: Point<Pixels>,
    word: bool,
    scrolling: bool,
}

fn source_byte(text: &str, mut display: usize) -> usize {
    for (start, _) in text.match_indices('\t') {
        if display <= start {
            break;
        }
        if display < start + 4 {
            return start + usize::from(display - start >= 2);
        }
        display -= 3;
    }
    text.floor_char_boundary(display)
}

impl Pointer {
    pub(super) fn begin_frame(&self) {
        self.painted.borrow_mut().clear();
    }

    pub(super) fn track(
        &self,
        index: usize,
        old: Option<bool>,
        text: &StyledText,
    ) -> impl IntoElement + use<> {
        let painted = self.painted.clone();
        let layout = text.layout().clone();
        // UniformList also requests a measurement row without prepainting it.
        // Its TextLayout has no position, so record only rows GPUI paints.
        canvas(
            |_, _, _| (),
            move |_, _, _, _| {
                painted.borrow_mut().push(Line { index, old, layout });
            },
        )
        .absolute()
        .inset_0()
    }

    fn hit(
        &self,
        at: Point<Pixels>,
        old: Option<bool>,
        word: bool,
        pressed: bool,
    ) -> Option<(usize, usize)> {
        let rows = self.painted.borrow();
        let line = rows
            .iter()
            .filter(|line| line.old.is_none() || line.old == old)
            .min_by_key(|line| (line.layout.bounds().center().y - at.y).abs())?;
        let bounds = line.layout.bounds();
        // A click in a blank half of a patch is not a click on its neighbour.
        if pressed && (bounds.center().y - at.y).abs() > preview::source_row_height() / 2. {
            return None;
        }
        let x = at.x - bounds.left();
        let layout = line.layout.line_layout_for_index(0)?;
        let shaped = &layout.unwrapped_layout;
        let byte = if word {
            shaped.index_for_x(x).unwrap_or(shaped.len)
        } else {
            // GPUI rounds past the final glyph as soon as its left edge
            // is reached. Include its right edge in the midpoint test too.
            let nearest = shaped.closest_index_for_x(x);
            if nearest == shaped.len
                && let Some(last) = shaped.runs.last().and_then(|r| r.glyphs.last())
                && x < (last.position.x + shaped.width) / 2.
            {
                last.index
            } else {
                nearest
            }
        };
        Some((line.index, byte))
    }
}

impl Preview {
    pub(in crate::ui) fn end_drag(&mut self) {
        self.pointer.drag = None;
    }
}

impl Workspace {
    pub(super) fn start_preview_drag(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Cx,
    ) {
        let Some(p) = self.inspector.preview.as_mut() else {
            return;
        };
        self.focus.focus(window);
        let bounds = self
            .inspector
            .preview_scroll
            .0
            .borrow()
            .base_handle
            .bounds();
        let old = (self.inspector.note_ui.split && p.diff_rows.is_some())
            .then_some(event.position.x < bounds.center().x);
        let word = event.click_count == 2;
        if let Some((index, byte)) = p.pointer.hit(event.position, old, word, true) {
            let byte = source_byte(&p.lines[index], byte);
            p.begin_selection(index, old, byte, event.click_count, event.modifiers.shift);
            p.pointer.drag = Some(Drag {
                old,
                position: event.position,
                word,
                scrolling: false,
            });
        } else {
            p.clear_selection();
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(in crate::ui) fn end_preview_drag(&mut self) {
        if let Some(p) = &mut self.inspector.preview {
            p.end_drag();
        }
    }

    pub(in crate::ui) fn drag_preview(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Cx,
    ) {
        if let Some(p) = &mut self.inspector.preview
            && let Some(drag) = &mut p.pointer.drag
        {
            if !event.dragging() {
                p.end_drag();
                return;
            }
            drag.position = event.position;
            self.extend_preview_drag(window, cx);
        }
    }

    fn extend_preview_drag(&mut self, window: &mut Window, cx: &mut Cx) {
        if !self.on_workspace() || self.dialog.active.is_some() {
            self.end_preview_drag();
            return;
        }
        let Some(p) = &mut self.inspector.preview else {
            return;
        };
        let Some(drag) = &p.pointer.drag else { return };
        let at = drag.position;
        let old = drag.old;
        let scrolling = drag.scrolling;
        if let Some((i, byte)) = p.pointer.hit(at, old, drag.word, false) {
            p.extend_selection(i, old, source_byte(&p.lines[i], byte));
            cx.notify();
        }
        if scrolling {
            return;
        }
        let list = self.inspector.preview_scroll.0.borrow();
        let scroll = &list.base_handle;
        let bounds = scroll.bounds();
        let offset = scroll.offset();
        let max = scroll.max_offset();
        let delta = |v: Pixels, start: Pixels, end: Pixels| {
            (v.clamp(start, end) - v).clamp(px(-24.), px(24.))
        };
        let next = point(
            (offset.x + delta(at.x, bounds.left(), bounds.right())).clamp(-max.width, px(0.)),
            (offset.y + delta(at.y, bounds.top(), bounds.bottom())).clamp(-max.height, px(0.)),
        );
        if next != offset {
            scroll.set_offset(next);
            if let Some(drag) = &mut p.pointer.drag {
                drag.scrolling = true;
            }
            cx.on_next_frame(window, |w, window, cx| {
                if let Some(p) = &mut w.inspector.preview
                    && let Some(drag) = &mut p.pointer.drag
                    && drag.scrolling
                {
                    drag.scrolling = false;
                    w.extend_preview_drag(window, cx);
                }
            });
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests;
