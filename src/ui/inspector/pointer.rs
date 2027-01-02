//! Hit testing uses the shaped visible lines, including their actual scroll
//! offsets. Only display coordinates expand tabs. The selection stays in UTF-8.
use super::*;
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Pointer {
    painted: Rc<RefCell<Vec<Line>>>,
    drag: Option<Drag>,
    pub(super) measured_width: Rc<Cell<Pixels>>,
    pub(super) split_width: Rc<Cell<Option<Pixels>>>,
    font_size: Cell<Pixels>,
    pub(super) reveal: Rc<Cell<bool>>,
    pub(super) caret: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) title_bounds: Rc<Cell<Bounds<Pixels>>>,
    popup: Rc<Cell<Option<Point<Pixels>>>>,
}

struct Line {
    index: usize,
    old: Option<bool>,
    layout: TextLayout,
    cursor: Option<usize>,
    selection_start: Option<usize>,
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
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn invalidate_width(&self) {
        self.measured_width.set(px(0.));
        self.split_width.set(None);
    }

    pub(super) fn begin_frame(&self) {
        let size = Role::Code.size();
        if self.font_size.replace(size) != size {
            self.invalidate_width();
        }
        self.painted.borrow_mut().clear();
    }

    pub(super) fn track(
        &self,
        index: usize,
        old: Option<bool>,
        text: &StyledText,
        cursor: Option<usize>,
        selection_start: Option<usize>,
    ) -> impl IntoElement + use<> {
        let painted = self.painted.clone();
        let measured_width = self.measured_width.clone();
        let layout = text.layout().clone();
        // UniformList also requests a measurement row without prepainting it.
        // Its TextLayout has no position, so record only rows GPUI paints.
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                // A fallback font can make an ostensibly shorter row wider
                // than the Unicode cell estimate. Correct the scroll extent
                // as rows become visible without shaping the whole file.
                if let Some(line) = layout.line_layout_for_index(0) {
                    let width = line.unwrapped_layout.width.ceil();
                    if width > measured_width.get() {
                        measured_width.set(width);
                        if layout.bounds().right() > window.content_mask().bounds.right() {
                            window.request_animation_frame();
                        }
                    }
                }
                painted.borrow_mut().push(Line {
                    index,
                    old,
                    layout,
                    cursor,
                    selection_start,
                });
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
        if !bounds.contains(&event.position) {
            return;
        }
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
        } else if p.editor.is_some() {
            let last = p.lines.len().saturating_sub(1);
            p.begin_selection(last, None, p.lines[last].len(), 1, event.modifiers.shift);
        } else {
            p.clear_selection();
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(in crate::ui) fn end_preview_drag(&mut self, cx: &mut Cx) {
        if let Some(p) = &mut self.inspector.preview
            && p.pointer.drag.is_some()
        {
            p.end_drag();
            cx.notify();
        }
    }

    pub(in crate::ui) fn drag_preview(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Cx,
    ) {
        if !event.dragging() {
            self.end_preview_drag(cx);
            return;
        }
        let Some(p) = &mut self.inspector.preview else {
            return;
        };
        if let Some(drag) = &mut p.pointer.drag {
            drag.position = event.position;
            self.extend_preview_drag(window, cx);
        }
    }

    fn extend_preview_drag(&mut self, window: &mut Window, cx: &mut Cx) {
        if !self.has_inspector() || self.dialog.active.is_some() {
            self.end_preview_drag(cx);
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
        let (start, end) = match old {
            Some(true) => (bounds.left(), bounds.center().x),
            Some(false) => (bounds.center().x, bounds.right()),
            None => (bounds.left(), bounds.right()),
        };
        let next = point(
            (offset.x + delta(at.x, start, end)).clamp(-max.width, px(0.)),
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

// Use the actual shaped glyphs for both the IME and the selection affordance.
// Drawing once after the list avoids registering a separate caret per row.
impl Workspace {
    pub(in crate::ui) fn source_caret(&self) -> Option<Bounds<Pixels>> {
        self.inspector.preview.as_ref()?.pointer.caret.get()
    }

    pub(super) fn reveal_edit_cursor(&self, cx: &mut Cx) {
        if let Some(p) = &self.inspector.preview {
            let row = p.cursor().0;
            let scroll = &self.inspector.preview_scroll;
            let top = -scroll.0.borrow().base_handle.offset().y;
            let edge = if preview::source_row_height() * (row as f32) < top {
                ScrollStrategy::Top
            } else {
                ScrollStrategy::Bottom
            };
            scroll.scroll_to_item(row, edge);
            p.pointer.reveal.set(true);
            cx.notify();
        }
    }

    pub(super) fn source_overlay(&self, p: &Preview, cx: &Cx) -> Div {
        let overlay = div().absolute().inset_0();
        let selected = p.has_selection() && self.marked.is_empty();
        let side = p.selection_lines().and_then(|(_, _, side)| side);
        let pointer = &p.pointer;
        pointer.caret.set(None);
        if self.dialog.active.is_some()
            || pointer.drag.is_some()
            || self.layout.scrollbar.is_some()
            || (!selected && p.editor.is_none())
        {
            pointer.popup.set(None);
            return overlay;
        }
        let rows = pointer.painted.clone();
        let scroll = self.inspector.preview_scroll.0.borrow().base_handle.clone();
        let caret = pointer.caret.clone();
        let reveal = pointer.reveal.clone();
        let popup = pointer.popup.clone();
        let title = pointer.title_bounds.clone();
        let last = popup.get().filter(|_| selected);
        let marked = self.marked.clone();
        let layer = canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let bounds = scroll.bounds();
                let painted = rows.borrow();
                let mut column = bounds;
                if let Some(old) = side {
                    column.size.width /= 2.;
                    if !old {
                        column.origin.x = bounds.center().x;
                    }
                }
                // Virtual rows are painted top to bottom. A backwards drag
                // changes the caret, but never the beginning of the highlight.
                let anchor = if selected {
                    painted.iter().find_map(|row| {
                        let byte = row.selection_start?;
                        let line = row.layout.bounds();
                        if line.bottom() <= bounds.top() || line.top() >= bounds.bottom() {
                            return None;
                        }
                        let x = row.layout.position_for_index(byte)?.x;
                        let y = line.center().y - preview::source_row_height() / 2.;
                        Some(super::context::source_popup_point(
                            point(x, y),
                            column,
                            title.get(),
                        ))
                    })
                } else {
                    None
                };
                if popup.replace(anchor) != anchor {
                    let view = window.current_view();
                    cx.defer(move |cx| cx.notify(view));
                }
                let Some(mut rect) = painted.iter().find_map(|row| {
                    let point = row.layout.position_for_index(row.cursor?)?;
                    Some(Bounds::new(point, size(px(1.6), row.layout.line_height())))
                }) else {
                    return;
                };
                let mut width = px(0.);
                if !selected {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        if !marked.is_empty() {
                            let run = window.text_style().to_run(marked.len());
                            let line = window.text_system().shape_line(
                                marked.into(),
                                Role::Code.size(),
                                &[run],
                                None,
                            );
                            width = line.width;
                            window.paint_quad(fill(
                                Bounds::new(rect.origin, size(width, rect.size.height)),
                                rgb(RAISED),
                            ));
                            let _ = line.paint(rect.origin, rect.size.height, window, cx);
                            rect.origin.x += width;
                        }
                        caret.set(Some(rect));
                        caret::place(rect, window, cx);
                    });
                }
                if reveal.replace(false) || width > px(0.) {
                    let offset = scroll.offset();
                    let edge = bounds.right() - px(8.);
                    let x = rect.left().clamp((bounds.left() + px(6.)).min(edge), edge);
                    let desired = offset.x + x - rect.left();
                    let next = desired.clamp(-scroll.max_offset().width, px(0.));
                    // The visible glyphs can expand the measured extent next
                    // frame. Keep following the caret until it fits.
                    reveal.set(width == px(0.) && desired < next - px(0.5));
                    if (next - offset.x).abs() > px(0.5) {
                        scroll.set_offset(point(next, offset.y));
                        let view = window.current_view();
                        cx.defer(move |cx| cx.notify(view));
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .typography(Role::Code)
        .text_color(rgb(MAIN));
        overlay
            .child(layer)
            .children(last.map(|at| self.selection_popup(at, cx)))
    }
}

#[cfg(test)]
mod tests;
