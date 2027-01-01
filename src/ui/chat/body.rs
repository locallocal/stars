//! Chat text is indexed once per displayed version. Store byte ranges in the
//! readable text; expand tabs only for painting and translate pointer hits back.
mod format;
use super::*;
use crate::{extensions::themes, ui::inspector::syntax::Syntax};
use std::{
    cell::{OnceCell, RefCell},
    ops::Range,
};

#[derive(Default)]
pub(in crate::ui) struct State {
    documents: RefCell<HashMap<usize, Rc<Document>>>,
    selection: Cell<Option<Selection>>,
}

#[derive(Clone, Copy)]
struct Selection {
    id: usize,
    anchor: usize,
    head: usize,
}

impl Selection {
    fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

impl State {
    pub(super) fn retain(&mut self, keep: impl Fn(usize) -> bool) {
        self.documents.get_mut().retain(|i, _| keep(*i));
        if self.selection.get().is_some_and(|s| !keep(s.id)) {
            self.clear_selection();
        }
    }

    pub(in crate::ui) fn clear_selection(&self) {
        self.selection.set(None);
    }

    pub(in crate::ui) fn selected_text(&self) -> Option<String> {
        let selected = self.selection.get().filter(|s| s.anchor != s.head)?;
        let documents = self.documents.borrow();
        let doc = documents.get(&selected.id)?;
        doc.text.get(selected.range()).map(str::to_owned)
    }

    fn document(&self, i: usize, m: &Message, open: bool, cx: &Cx) -> Rc<Document> {
        let mut cache = self.documents.borrow_mut();
        if let Some(doc) = cache.get(&i)
            && doc.matches(m, open)
        {
            return doc.clone();
        }
        if self.selection.get().is_some_and(|s| s.id == i) {
            self.clear_selection();
        }
        let (doc, blocks) = Document::parse(m, open);
        let doc = Rc::new(doc);
        if !blocks.is_empty() {
            // Syntect's grammar loading and parsing must not stall streaming.
            let weak = Rc::downgrade(&doc);
            cx.spawn(async move |ws, cx| {
                if weak.strong_count() == 0 {
                    return;
                }
                let syntax = cx
                    .background_spawn(async move {
                        blocks
                            .into_iter()
                            .map(|(start, language, lines)| {
                                let end = start + lines.len();
                                let syntax =
                                    Syntax::fence(&language, lines.iter().map(String::as_str));
                                (start..end, syntax)
                            })
                            .collect()
                    })
                    .await;
                if let Some(doc) = weak.upgrade() {
                    let _ = doc.syntax.set(syntax);
                    let _ = ws.update(cx, |_, cx| cx.notify());
                }
            })
            .detach();
        }
        cache.insert(i, doc.clone());
        doc
    }
}

fn preview(text: &str) -> &str {
    let text = if text.len() <= 1400 {
        text
    } else {
        &text[..text.char_indices().nth(1400).map_or(text.len(), |(i, _)| i)]
    };
    text.match_indices('\n')
        .nth(31)
        .filter(|(i, _)| *i + 1 < text.len())
        .map_or(text, |(i, _)| &text[..i])
}

pub(super) fn needs_expand(m: &Message) -> bool {
    matches!(m.role.as_str(), "diff" | "tool")
        || m.role == "assistant" && (m.text.contains("```") || m.text.contains("~~~"))
        || preview(&m.text).len() != m.text.len()
}

struct Document {
    source: String,
    role: String,
    open: bool,
    clipped: bool,
    text: String,
    lines: Vec<Line>,
    widest: usize,
    syntax: OnceCell<Vec<(Range<usize>, Syntax)>>,
}

struct Line {
    bytes: Range<usize>,
    display: OnceCell<SharedString>,
    role: Role,
    tint: u32,
    marks: Vec<(Range<usize>, Mark)>,
}

#[derive(Debug, PartialEq, Eq)]
enum Mark {
    Bold,
    Italic,
    Code,
}

impl Mark {
    fn style(&self) -> HighlightStyle {
        let mut style = HighlightStyle::default();
        match self {
            Self::Bold => style.font_weight = Some(FontWeight::SEMIBOLD),
            Self::Italic => style.font_style = Some(FontStyle::Italic),
            Self::Code => style.color = Some(gpui::rgb(themes::source().ink(BLUE)).into()),
        }
        style
    }
}

#[derive(Default, Clone)]
struct Painted(Rc<RefCell<Vec<(usize, TextLayout)>>>);

impl Painted {
    fn hit(&self, doc: &Document, at: Point<Pixels>) -> Option<usize> {
        let lines = self.0.borrow();
        let (n, layout) = lines.iter().min_by_key(|(_, layout)| {
            let b = layout.bounds();
            (at.y - b.bottom()).max(b.top() - at.y).max(px(0.))
        })?;
        let mut index = layout.index_for_position(at).unwrap_or_else(|i| i);
        let bytes = &doc.lines[*n].bytes;
        let source = &doc.text[bytes.clone()];
        for (tab, _) in source.match_indices('\t') {
            if index <= tab {
                break;
            }
            if index < tab + 4 {
                index = tab + usize::from(index - tab >= 2);
                break;
            }
            index -= 3;
        }
        Some(bytes.start + source.floor_char_boundary(index))
    }
}

impl Document {
    fn matches(&self, m: &Message, open: bool) -> bool {
        if self.open != open || self.role != m.role {
            return false;
        }
        // Appending to a hidden tail must not replace the visible selection
        // or schedule another language parse.
        if self.clipped {
            self.source.len() < m.text.len() && self.source == preview(&m.text)
        } else {
            self.source == m.text
        }
    }

    fn line(&self, n: usize, selected: Option<&Range<usize>>, painted: &Painted) -> Div {
        let row = &self.lines[n];
        let raw = &self.text[row.bytes.clone()];
        let tabs: Vec<_> = raw.match_indices('\t').map(|(i, _)| i).collect();
        let offset = |byte| byte + 3 * tabs.partition_point(|&tab| tab < byte);
        let map = |r: &Range<usize>| offset(r.start)..offset(r.end);
        let palette = themes::source();
        let colors = self
            .syntax
            .get()
            .and_then(|blocks| {
                let (range, syntax) = blocks.get(blocks.partition_point(|(r, _)| r.end <= n))?;
                range.contains(&n).then(|| syntax.spans(n - range.start))
            })
            .unwrap_or_default()
            .iter()
            .map(|(range, ink)| {
                (
                    map(range),
                    HighlightStyle::from(gpui::rgb(palette.ink(*ink))),
                )
            });
        let marks = row
            .marks
            .iter()
            .map(|(range, mark)| (map(range), mark.style()));
        let selected = selected.and_then(|range| {
            let part = range.start.max(row.bytes.start)..range.end.min(row.bytes.end);
            (!part.is_empty()).then(|| {
                (
                    offset(part.start - row.bytes.start)..offset(part.end - row.bytes.start),
                    HighlightStyle {
                        background_color: Some(gpui::rgb(palette.selection).into()),
                        ..Default::default()
                    },
                )
            })
        });
        let display = row.display.get_or_init(|| {
            if raw.is_empty() {
                " ".into()
            } else if tabs.is_empty() {
                SharedString::new(raw)
            } else {
                raw.replace('\t', "    ").into()
            }
        });
        let text = StyledText::new(display.clone());
        let spans = colors.chain(marks);
        let text = if let Some(bg) = selected {
            text.with_highlights(combine_highlights(spans, [bg]))
        } else {
            text.with_highlights(spans)
        };
        let layout = text.layout().clone();
        let painted = painted.clone();
        div()
            .relative()
            .typography(row.role)
            .text_color(gpui::rgb(palette.ink(row.tint)))
            .when(row.role == Role::Code, |d| d.bg(rgb(CODE)))
            .child(text)
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, _, _| {
                        painted.0.borrow_mut().push((n, layout));
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

pub(super) fn render(
    i: usize,
    m: &Message,
    expanded: Option<&Expanded>,
    state: &State,
    cx: &Cx,
) -> Div {
    let doc = state.document(i, m, expanded.is_some(), cx);
    let painted = Painted::default();
    let selected = state
        .selection
        .get()
        .filter(|s| s.id == i)
        .map(Selection::range);
    let body = col()
        .min_w_0()
        .flex_shrink_0()
        .cursor_text()
        .debug_selector(move || format!("chat-text-{i}"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let doc = doc.clone();
                let painted = painted.clone();
                move |w, event: &MouseDownEvent, window, cx| {
                    if let Some(anchor) = painted.hit(&doc, event.position)
                        && let Some(feed) = w.feed()
                    {
                        feed.body.selection.set(Some(Selection {
                            id: i,
                            anchor,
                            head: anchor,
                        }));
                        w.chat_focus = true;
                        w.focus.focus(window);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }),
        )
        .when(selected.is_some(), |d| {
            d.on_mouse_down_out(cx.listener(|w, _, _, cx| {
                if let Some(feed) = w.feed() {
                    feed.body.clear_selection();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener({
                let doc = doc.clone();
                let painted = painted.clone();
                move |w, event: &MouseMoveEvent, _, cx| {
                    if event.dragging()
                        && let Some(feed) = w.feed()
                        && let Some(s) = feed.body.selection.get().filter(|s| s.id == i)
                        && let Some(head) = painted.hit(&doc, event.position)
                        && head != s.head
                    {
                        feed.body.selection.set(Some(Selection { head, ..s }));
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }))
        });
    let count = doc.lines.len();
    if count == 0 {
        return body;
    }
    if let Some(expanded) = expanded
        && (count > 32 || doc.lines.iter().any(|line| line.role == Role::Code))
    {
        let handle = &expanded.scroll;
        let measured = expanded.measured.clone();
        if expanded.font_size.replace(Role::Code.size()) != Role::Code.size() {
            measured.set(px(0.));
        }
        let widest = doc.widest;
        let pitch = Role::Heading.line_height().max(Role::Code.line_height()) + px(3.);
        let height = pitch * count.min(16) + scrollbars::TRACK;
        let list = uniform_list(("chat-output", i), count, move |range, _, _| {
            range
                .map(|n| {
                    let measured = measured.clone();
                    row().h(pitch).min_w_full().child(
                        doc.line(n, selected.as_ref(), &painted)
                            .debug_selector(move || format!("output-{i}-line-{n}"))
                            .whitespace_nowrap()
                            .flex_none()
                            .pr(px(10.))
                            .when(n == widest, |line| line.min_w(measured.get()))
                            .when(n != widest, |line| {
                                // Fallback fonts can make a shorter line wider.
                                line.child(
                                    canvas(
                                        |_, _, _| (),
                                        move |bounds, _, win, cx| {
                                            let width = bounds.size.width.ceil();
                                            if width > measured.get()
                                                && width > win.content_mask().bounds.size.width
                                            {
                                                measured.set(width);
                                                let view = win.current_view();
                                                cx.defer(move |cx| cx.notify(view));
                                            }
                                        },
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                            }),
                    )
                })
                .collect()
        })
        .track_scroll(handle.clone())
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(Some(widest));
        let scroll = handle.0.borrow().base_handle.clone();
        body.w_full()
            .h(height)
            .flex_none()
            .child(scrollbars::inline_viewport(list, scroll, cx))
    } else {
        body.gap(px(3.)).children((0..count).map(|n| {
            doc.line(n, selected.as_ref(), &painted)
                .min_w_0()
                .w_full()
                .debug_selector(move || format!("output-{i}-line-{n}"))
        }))
    }
}

#[cfg(test)]
mod tests;
