//! Edits use the same UTF-8 positions as pointer selections. Only touched rows
//! are replaced. The undo log retains the removed and inserted bytes, not files.
use super::super::syntax::Syntax;
use super::{Drag, Ending, Point, Preview, Range, Selection, Unit};
use crate::{projects::MAX_BYTES, ui::inspector::preview::display_width};
use std::{cell::OnceCell, collections::VecDeque, path::PathBuf, rc::Rc, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub(in crate::ui::inspector) struct Document {
    pub root: PathBuf,
    pub original: Arc<str>,
    pub dirty: bool,
    pub saving: bool,
    len: usize,
    newline: &'static str,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
    history_bytes: usize,
    widths: Vec<usize>,
    pub(super) preferred_column: Option<usize>,
    previous: Option<Previous>,
}

// Reuse untouched rows while waiting for the syntax worker. Never apply
// byte offsets from the old parse to a row whose contents changed.
struct Previous {
    syntax: Rc<OnceCell<Syntax>>,
    count: usize,
    prefix: usize,
    suffix: usize,
}

struct Change {
    before: Range<Point>,
    after: Range<Point>,
    removed: String,
    inserted: String,
}

impl Change {
    fn bytes(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }
}

impl Preview {
    pub(in crate::ui::inspector) fn start_edit(&mut self, root: PathBuf, original: String) {
        let body = original.strip_prefix('\u{feff}').unwrap_or(&original);
        let newline = if body
            .split_once('\n')
            .is_some_and(|(first, _)| first.ends_with('\r'))
        {
            "\r\n"
        } else {
            "\n"
        };
        // Keep an editable row after a final newline, also for empty files.
        if body.len() != original.len() {
            self.lines = Arc::new(body.lines().map(String::from).collect());
            self.selection = Selection::new(body);
        }
        if body.is_empty() || body.ends_with('\n') {
            Arc::make_mut(&mut self.lines).push(String::new());
            self.selection.endings.push(Ending::Missing);
        }
        self.editor = Some(Box::new(Document {
            root,
            len: original.len(),
            original: original.into(),
            dirty: false,
            saving: false,
            newline,
            undo: VecDeque::new(),
            redo: Vec::new(),
            history_bytes: 0,
            widths: self.lines.iter().map(|s| display_width(s)).collect(),
            preferred_column: None,
            previous: None,
        }));
        if self.selection.drag.is_none() {
            self.set_cursor(Point::start(0), false);
        }
    }

    pub(in crate::ui::inspector) fn syntax_spans(&self, line: usize) -> &[(Range<usize>, u32)] {
        if let Some(syntax) = self.syntax.get() {
            return syntax.spans(line);
        }
        let Some(previous) = self.editor.as_ref().and_then(|e| e.previous.as_ref()) else {
            return &[];
        };
        let index = if line < previous.prefix {
            line
        } else if line >= self.lines.len() - previous.suffix {
            previous.count - (self.lines.len() - line)
        } else {
            return &[];
        };
        previous.syntax.get().map_or(&[], |s| s.spans(index))
    }

    pub(in crate::ui::inspector) fn save_contents(&self) -> String {
        let mut text = self.full_text();
        if self
            .editor
            .as_ref()
            .is_some_and(|e| e.original.starts_with('\u{feff}'))
        {
            text.insert(0, '\u{feff}');
        }
        text
    }

    pub(super) fn last_position(&self) -> Point {
        Point {
            line: self.lines.len().saturating_sub(1),
            byte: self.lines.last().map_or(0, String::len),
        }
    }

    fn edit_range(&self) -> Range<Point> {
        let range = self
            .selection
            .drag
            .as_ref()
            .map_or_else(|| Point::start(0)..Point::start(0), Drag::bounds);
        let end = self.last_position();
        range.start.min(end)..range.end.min(end)
    }

    fn head(&self) -> Point {
        let range = self.edit_range();
        if self
            .selection
            .drag
            .as_ref()
            .is_some_and(|d| d.head.start < d.anchor.start)
        {
            range.start
        } else {
            range.end
        }
    }

    pub(in crate::ui::inspector) fn cursor(&self) -> (usize, usize) {
        let p = self.head();
        (p.line, p.byte)
    }

    fn set_cursor(&mut self, to: Point, extend: bool) {
        let range = self.edit_range();
        let from = if !extend {
            to
        } else if self.head() == range.end {
            range.start
        } else {
            range.end
        };
        self.selection.drag = Some(Drag {
            anchor: from..from,
            head: to..to,
            unit: Unit::Character,
            old: None,
        });
    }

    fn adjacent(&self, from: Point, forward: bool) -> Point {
        let row = &self.lines[from.line];
        if forward {
            if let Some(s) = row[from.byte..].graphemes(true).next() {
                Point {
                    byte: from.byte + s.len(),
                    ..from
                }
            } else {
                Point::start(from.line + 1).min(self.last_position())
            }
        } else if let Some((byte, _)) = row[..from.byte].grapheme_indices(true).next_back() {
            Point { byte, ..from }
        } else if from.line > 0 {
            Point {
                line: from.line - 1,
                byte: self.lines[from.line - 1].len(),
            }
        } else {
            from
        }
    }

    pub(in crate::ui::inspector) fn move_cursor(
        &mut self,
        key: &str,
        extend: bool,
        command: bool,
        page: usize,
    ) {
        let at = self.head();
        let range = self.edit_range();
        let mut column = None;
        let to = match key {
            "up" if command => Point::start(0),
            "down" if command => self.last_position(),
            "home" if command => Point::start(0),
            "end" if command => self.last_position(),
            "home" => Point::start(at.line),
            "end" => Point {
                byte: self.lines[at.line].len(),
                ..at
            },
            "left" | "right" if command => Point {
                byte: if key == "left" {
                    0
                } else {
                    self.lines[at.line].len()
                },
                ..at
            },
            "left" | "right" if !extend && !range.is_empty() => {
                if key == "left" {
                    range.start
                } else {
                    range.end
                }
            }
            "left" | "right" => self.adjacent(at, key == "right"),
            _ => {
                let count = if key.starts_with("page") {
                    page.max(1)
                } else {
                    1
                };
                let line = if matches!(key, "up" | "pageup") {
                    at.line.saturating_sub(count)
                } else {
                    (at.line + count).min(self.last_position().line)
                };
                let goal = self
                    .editor
                    .as_ref()
                    .and_then(|e| e.preferred_column)
                    .unwrap_or_else(|| display_width(&self.lines[at.line][..at.byte]));
                column = Some(goal);
                let mut width = 0;
                let mut byte = 0;
                for grapheme in self.lines[line].graphemes(true) {
                    width += display_width(grapheme);
                    if width > goal {
                        break;
                    }
                    byte += grapheme.len();
                }
                Point { line, byte }
            }
        };
        self.set_cursor(to, extend);
        if let Some(e) = &mut self.editor {
            e.preferred_column = column;
        }
    }

    // The last replacement row inherits the terminator of the removed range.
    // Preserve mixed line endings in the surrounding document and in history.
    fn splice(&mut self, range: Range<Point>, value: &str, remove_len: usize) -> Point {
        let start = range.start;
        let end = range.end;
        let mut replacement = Selection::new(value);
        let mut rows: Vec<_> = value.lines().map(String::from).collect();
        if value.is_empty() || value.ends_with('\n') {
            replacement.endings.push(Ending::Missing);
            rows.push(String::new());
        }
        let last = rows.len() - 1;
        replacement.endings[last] = self.selection.endings[end.line];
        rows[0].insert_str(0, &self.lines[start.line][..start.byte]);
        let cursor = Point {
            line: start.line + last,
            byte: rows[last].len(),
        };
        rows[last].push_str(&self.lines[end.line][end.byte..]);
        let replaced = start.line..=end.line;
        self.selection
            .endings
            .splice(replaced.clone(), replacement.endings);
        if let Some(e) = &mut self.editor {
            let count = self.lines.len();
            if self.syntax.get().is_some() {
                e.previous = Some(Previous {
                    syntax: self.syntax.clone(),
                    count,
                    prefix: count,
                    suffix: count,
                });
            }
            if let Some(previous) = &mut e.previous {
                previous.prefix = previous.prefix.min(start.line);
                previous.suffix = previous.suffix.min(count - end.line - 1);
            }
            self.syntax = Default::default();
            e.preferred_column = None;
            e.len = e.len - remove_len + value.len();
            e.widths
                .splice(replaced.clone(), rows.iter().map(|s| display_width(s)));
            // Most edits do not shrink the longest row.
            self.widest = if replaced.contains(&self.widest) {
                e.widths
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, width)| *width)
                    .map_or(0, |(i, _)| i)
            } else {
                let previous = if self.widest > end.line {
                    self.widest - end.line + cursor.line
                } else {
                    self.widest
                };
                (start.line..=cursor.line)
                    .chain([previous])
                    .max_by_key(|&i| e.widths[i])
                    .unwrap_or(previous)
            };
        }
        Arc::make_mut(&mut self.lines).splice(replaced, rows);
        self.set_cursor(cursor, false);
        if let Some(e) = &self.editor {
            let dirty = e.len != e.original.len() || self.save_contents() != e.original.as_ref();
            if let Some(e) = &mut self.editor {
                e.dirty = dirty;
            }
        }
        cursor
    }

    pub(in crate::ui::inspector) fn replace_selection(
        &mut self,
        input: &str,
        delete: Option<bool>,
    ) -> Result<bool, &'static str> {
        let Some(e) = self.editor.as_ref() else {
            return Ok(false);
        };
        if input.contains('\0') {
            return Err("文本不能包含空字符");
        }
        if input.len() > MAX_BYTES {
            return Err("文件超过 512 KiB，无法保存");
        }
        let mut range = self.edit_range();
        if let Some(forward) = delete
            && range.is_empty()
        {
            if forward {
                range.end = self.adjacent(range.end, true);
            } else {
                range.start = self.adjacent(range.start, false);
            }
        }
        let removed = self.text_between(range.clone(), None);
        let mut inserted = input.replace("\r\n", "\n").replace('\r', "\n");
        if e.newline == "\r\n" {
            inserted = inserted.replace('\n', e.newline);
        }
        if e.len - removed.len() + inserted.len() > MAX_BYTES {
            return Err("文件超过 512 KiB，无法保存");
        }
        if removed == inserted {
            self.set_cursor(range.end, false);
            return Ok(false);
        }
        let end = self.splice(range.clone(), &inserted, removed.len());
        if let Some(e) = &mut self.editor {
            let change = Change {
                after: range.start..end,
                before: range,
                inserted,
                removed,
            };
            e.history_bytes += change.bytes();
            e.undo.push_back(change);
            e.redo.clear();
            while (e.undo.len() > 256 || e.history_bytes > 4 * MAX_BYTES)
                && let Some(old) = e.undo.pop_front()
            {
                e.history_bytes -= old.bytes();
            }
        }
        Ok(true)
    }

    pub(in crate::ui::inspector) fn undo_edit(&mut self, redo: bool) -> bool {
        let Some(e) = self.editor.as_mut() else {
            return false;
        };
        let Some(change) = (if redo {
            e.redo.pop()
        } else {
            e.undo.pop_back()
        }) else {
            return false;
        };
        if redo {
            self.splice(
                change.before.clone(),
                &change.inserted,
                change.removed.len(),
            );
        } else {
            self.splice(change.after.clone(), &change.removed, change.inserted.len());
        }
        if let Some(e) = &mut self.editor {
            if redo {
                e.history_bytes += change.bytes();
                e.undo.push_back(change);
            } else {
                e.history_bytes -= change.bytes();
                e.redo.push(change);
            }
        }
        true
    }
}
