//! Selection uses original line indices and UTF-8 byte offsets. A split diff
//! keeps both sides in file order, even when two changes share a display row.
use super::Preview;
use std::ops::Range;
mod edit;
pub(super) use edit::Document;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Point {
    line: usize,
    byte: usize,
}

impl Point {
    fn start(line: usize) -> Self {
        Self { line, byte: 0 }
    }
}

#[derive(Clone, Copy)]
enum Unit {
    Character,
    Word,
    Line,
}

impl Unit {
    fn span(self, line: usize, text: &str, byte: usize) -> Range<Point> {
        let byte = text.floor_char_boundary(byte);
        let at = |byte| Point { line, byte };
        match self {
            Self::Character => at(byte)..at(byte),
            Self::Line => at(0)..Point::start(line + 1),
            Self::Word => {
                let range = word(text, byte);
                at(range.start)..at(range.end)
            }
        }
    }
}

fn word(text: &str, byte: usize) -> Range<usize> {
    let Some((byte, ch)) = text[byte..]
        .chars()
        .next()
        .map(|c| (byte, c))
        .or_else(|| text.char_indices().next_back())
    else {
        return 0..0;
    };
    let identifier = |c: char| {
        c == '_' || c.is_alphanumeric() || unicode_width::UnicodeWidthChar::width(c) == Some(0)
    };
    let matches: fn(char) -> bool = if identifier(ch) {
        identifier
    } else if ch.is_whitespace() {
        char::is_whitespace
    } else {
        return byte..byte + ch.len_utf8();
    };
    text[..byte].trim_end_matches(matches).len()
        ..text.len() - text[byte..].trim_start_matches(matches).len()
}

struct Drag {
    // Keep the entire initial word or line when dragging past the anchor.
    anchor: Range<Point>,
    head: Range<Point>,
    unit: Unit,
    old: Option<bool>,
}

impl Drag {
    fn bounds(&self) -> Range<Point> {
        self.anchor.start.min(self.head.start)..self.anchor.end.max(self.head.end)
    }

    fn accepts(&self, old: Option<bool>) -> bool {
        // A full-width hunk header belongs to both columns.
        self.old.is_none() || old.is_none() || old == self.old
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ending {
    Lf,
    CrLf,
    Missing,
}

pub(super) struct Selection {
    drag: Option<Drag>,
    endings: Vec<Ending>,
}

impl Selection {
    fn endings(contents: &str) -> impl Iterator<Item = Ending> {
        contents.split_inclusive('\n').map(|line| {
            if line.ends_with("\r\n") {
                Ending::CrLf
            } else if line.ends_with('\n') {
                Ending::Lf
            } else {
                Ending::Missing
            }
        })
    }

    pub(super) fn new(contents: &str) -> Self {
        // str::lines removes the terminators. Keep one byte per line so that
        // copying also preserves mixed endings and an unterminated final line.
        Self {
            drag: None,
            endings: Self::endings(contents).collect(),
        }
    }
}

fn line_range(bounds: &Range<Point>, line: usize, len: usize) -> Option<Range<usize>> {
    if bounds.is_empty() || line < bounds.start.line || Point::start(line) >= bounds.end {
        return None;
    }
    let start = if line == bounds.start.line {
        bounds.start.byte
    } else {
        0
    };
    let end = if line == bounds.end.line {
        bounds.end.byte
    } else {
        len
    };
    Some(start..end)
}

impl Preview {
    // Share the rows with the worker without rebuilding the entire file on the UI thread.
    pub(super) fn text_matcher(&self) -> impl FnOnce(&str) -> bool + use<> {
        let lines = self.lines.clone();
        let endings = self.selection.endings.clone();
        move |text| text.lines().eq(lines.iter()) && Selection::endings(text).eq(endings)
    }

    pub(super) fn selection_lines(&self) -> Option<(usize, usize, Option<bool>)> {
        let drag = self.selection.drag.as_ref()?;
        let range = drag.bounds();
        if range.is_empty() || range.start.line >= self.lines.len() {
            return None;
        }
        let last = range
            .end
            .line
            .saturating_sub(usize::from(range.end.byte == 0));
        Some((range.start.line, last, drag.old))
    }

    pub(in crate::ui) fn begin_selection(
        &mut self,
        index: usize,
        old: Option<bool>,
        byte: usize,
        clicks: usize,
        extend: bool,
    ) {
        let Some(text) = self.lines.get(index) else {
            return;
        };
        if let Some(editor) = &mut self.editor {
            editor.preferred_column = None;
        }
        let unit = match clicks {
            0 | 1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let head = unit.span(index, text, byte);
        if extend && let Some(drag) = self.selection.drag.as_mut().filter(|d| d.accepts(old)) {
            drag.head = head;
            drag.unit = unit;
            drag.old = drag.old.or(old);
        } else {
            self.selection.drag = Some(Drag {
                anchor: head.clone(),
                head,
                unit,
                old,
            });
        }
    }

    pub(in crate::ui) fn extend_selection(&mut self, index: usize, old: Option<bool>, byte: usize) {
        if let Some(drag) = self.selection.drag.as_mut()
            && drag.accepts(old)
            && let Some(text) = self.lines.get(index)
        {
            drag.head = drag.unit.span(index, text, byte);
            drag.old = drag.old.or(old);
        }
    }

    pub(in crate::ui) fn clear_selection(&mut self) {
        self.selection.drag = None;
    }

    pub(in crate::ui) fn has_selection(&self) -> bool {
        self.selection
            .drag
            .as_ref()
            .is_some_and(|d| !d.bounds().is_empty())
    }

    pub(in crate::ui) fn select_all(&mut self, split: bool) {
        let start = Point::start(0);
        let end = if self.editor.is_some() {
            self.last_position()
        } else {
            Point::start(self.lines.len())
        };
        let old = split.then(|| {
            self.selection
                .drag
                .as_ref()
                .and_then(|d| d.old)
                .unwrap_or(false)
        });
        self.selection.drag = Some(Drag {
            anchor: start..start,
            head: end..end,
            unit: Unit::Character,
            old,
        });
    }

    pub(in crate::ui) fn selection_range(
        &self,
        index: usize,
        old: Option<bool>,
    ) -> Option<Range<usize>> {
        let drag = self.selection.drag.as_ref().filter(|d| d.accepts(old))?;
        line_range(&drag.bounds(), index, self.lines.get(index)?.len())
    }

    pub(in crate::ui) fn copy_text(&self) -> String {
        let (bounds, old) = self
            .selection
            .drag
            .as_ref()
            .map(|d| (d.bounds(), d.old))
            .filter(|(range, _)| !range.is_empty())
            .unwrap_or_else(|| (Point::start(0)..Point::start(self.lines.len()), None));
        self.text_between(bounds, old)
    }

    pub(super) fn full_text(&self) -> String {
        self.text_between(Point::start(0)..Point::start(self.lines.len()), None)
    }

    fn text_between(&self, bounds: Range<Point>, old: Option<bool>) -> String {
        let mut result = String::new();
        let limit = self.lines.len().min(bounds.end.line + 1);
        for i in bounds.start.line..limit {
            if let Some(old) = old
                && let Some(rows) = &self.diff_rows
                && rows.unified[i]
                    .changed()
                    .is_some_and(|anchor| anchor.old != old)
            {
                continue;
            }
            let text = &self.lines[i];
            if let Some(range) = line_range(&bounds, i, text.len()) {
                result.push_str(&text[range]);
                if i < bounds.end.line {
                    result.push_str(match self.selection.endings[i] {
                        Ending::CrLf => "\r\n",
                        Ending::Lf => "\n",
                        Ending::Missing => "",
                    });
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::Preview;
    use crate::ui::inspector::State;

    fn preview(text: &str, diff: bool) -> Preview {
        let path = String::from("test.rs");
        let mut state = State {
            pending: Some((path.clone(), diff)),
            ..Default::default()
        };
        assert!(state.accept_preview(path, diff, text));
        state.preview.unwrap()
    }

    #[test]
    fn selection_copies_original_bytes_and_reverses_across_empty_lines() {
        let text = "a\t文\r\n\n🐦!\r\n";
        let mut p = preview(text, false);
        assert_eq!(p.copy_text(), text);
        p.begin_selection(2, None, 4, 1, false);
        assert!(!p.has_selection());
        p.extend_selection(0, None, 1);
        assert!(p.has_selection());
        assert_eq!(p.copy_text(), "\t文\r\n\n🐦");
        assert_eq!(p.selection_range(0, None), Some(1..5));
        assert_eq!(p.selection_range(1, None), Some(0..0));
        assert_eq!(p.selection_range(2, None), Some(0..4));
        p.begin_selection(0, None, 4, 1, true);
        assert_eq!(p.copy_text(), "文\r\n\n🐦");
        p.select_all(false);
        assert_eq!(p.copy_text(), text);
        p.clear_selection();
        assert!(!p.has_selection());
        assert_eq!(p.selection_range(0, None), None);
        assert_eq!(p.copy_text(), text);
    }

    #[test]
    fn word_and_line_drags_retain_the_whole_initial_unit() {
        let mut p = preview("fn 语言_1() {\n\tcafe\u{301}\n\n}", false);
        p.begin_selection(0, None, 4, 2, false);
        assert_eq!(p.copy_text(), "语言_1");
        p.extend_selection(1, None, 2);
        assert_eq!(p.copy_text(), "语言_1() {\n\tcafe\u{301}");
        p.extend_selection(0, None, 0);
        assert_eq!(p.copy_text(), "fn 语言_1");
        p.begin_selection(2, None, 0, 3, false);
        assert_eq!(p.copy_text(), "\n");
        p.extend_selection(1, None, 3);
        assert_eq!(p.copy_text(), "\tcafe\u{301}\n\n");
        p.extend_selection(3, None, usize::MAX);
        assert_eq!(p.copy_text(), "\n}");
    }

    #[test]
    fn split_columns_skip_unpaired_edits_but_share_context_and_headers() {
        let text = "@@ -1,4 +1,3 @@\n x\n-old\n-extra\n+new\n y\n";
        let mut p = preview(text, true);
        p.begin_selection(1, Some(false), 1, 1, false);
        p.extend_selection(3, Some(true), 2);
        assert_eq!(p.selection_range(1, Some(false)), None);
        p.extend_selection(5, Some(false), 2);
        assert_eq!(p.copy_text(), "x\n+new\n y");
        assert_eq!(p.selection_range(1, Some(true)), None);
        assert_eq!(p.selection_range(1, Some(false)), Some(1..2));
        p.begin_selection(5, Some(true), 2, 1, false);
        p.extend_selection(1, Some(true), 0);
        assert_eq!(p.copy_text(), " x\n-old\n-extra\n y");
        p.select_all(true);
        assert_eq!(p.copy_text(), "@@ -1,4 +1,3 @@\n x\n-old\n-extra\n y\n");
        assert!(p.selection_range(0, None).is_some());
        p.clear_selection();
        p.select_all(true);
        assert_eq!(p.copy_text(), "@@ -1,4 +1,3 @@\n x\n+new\n y\n");
        p.select_all(false);
        assert_eq!(p.copy_text(), text);
    }

    #[test]
    fn no_synthetic_newline_or_text_for_empty_and_unterminated_files() {
        for text in ["", "\n", "\r\n", "line\r", "one\n\ntwo"] {
            let mut p = preview(text, false);
            p.select_all(false);
            assert_eq!(p.copy_text(), text);
        }
    }
}
