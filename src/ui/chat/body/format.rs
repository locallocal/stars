//! Recognize common assistant formatting without reinterpreting prompts,
//! approval requests, tool output, or code as rich text.
use super::*;
use std::sync::LazyLock;

fn markdown(mut line: &str, out: &mut String, row: &mut Line) {
    static MARKS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"`[^`]+`|\*\*[^*]+\*\*|__[^_]+__|\*[^*\s][^*]*\*")
            .expect("inline markdown")
    });
    let heading = line.trim_start_matches('#');
    if (1..=6).contains(&(line.len() - heading.len())) && heading.starts_with(' ') {
        row.role = Role::Heading;
        line = &heading[1..];
    } else if line.starts_with("- ") || line.starts_with("* ") {
        out.push_str("• ");
        line = &line[2..];
    } else if line.starts_with("> ") {
        row.tint = SUB;
        out.push_str("│ ");
        line = &line[2..];
    }
    let mut at = 0;
    for mark in MARKS.find_iter(line) {
        out.push_str(&line[at..mark.start()]);
        let raw = mark.as_str();
        let (style, border) = if raw.starts_with('`') {
            (Mark::Code, 1)
        } else if raw.starts_with("**") || raw.starts_with("__") {
            (Mark::Bold, 2)
        } else {
            (Mark::Italic, 1)
        };
        let start = out.len() - row.bytes.start;
        out.push_str(&raw[border..raw.len() - border]);
        row.marks.push((start..out.len() - row.bytes.start, style));
        at = mark.end();
    }
    out.push_str(&line[at..]);
}

type Block = (usize, String, Vec<String>);

impl Document {
    pub(super) fn parse(m: &Message, open: bool) -> (Self, Vec<Block>) {
        let raw = if open { &m.text } else { preview(&m.text) };
        let mut text = String::with_capacity(raw.len());
        let mut lines = Vec::new();
        let mut blocks = Vec::<Block>::new();
        let mut widest = 0;
        let mut width = 0;
        let literal = matches!(m.role.as_str(), "tool" | "diff");
        let mut fence = None;
        for line in raw.lines() {
            let trimmed = line.trim_start();
            if let Some((delimiter, _)) = fence {
                if trimmed.trim_end() == delimiter {
                    fence = None;
                    continue;
                }
            } else if m.role == "assistant"
                && let Some(delimiter) = ["```", "~~~"].into_iter().find(|s| trimmed.starts_with(s))
                && !trimmed[3..].contains(delimiter)
            {
                let language = trimmed[3..].split_whitespace().next().unwrap_or("");
                if !language.is_empty() {
                    blocks.push((lines.len(), language.to_owned(), Vec::new()));
                }
                fence = Some((delimiter, language));
                continue;
            }
            if !lines.is_empty() {
                text.push('\n');
            }
            let mut row = Line {
                bytes: text.len()..text.len(),
                display: OnceCell::new(),
                role: Role::Body,
                tint: MAIN,
                marks: Vec::new(),
            };
            if literal || fence.is_some() {
                row.role = Role::Code;
                if m.role == "diff" || matches!(fence, Some((_, "diff" | "patch"))) {
                    row.tint = match line.as_bytes().first() {
                        Some(b'+') => GREEN,
                        Some(b'-') => RED,
                        Some(b'@') => BLUE,
                        _ => MAIN,
                    };
                } else if fence.is_some_and(|(_, language)| !language.is_empty())
                    && let Some((_, _, code)) = blocks.last_mut()
                {
                    code.push(line.to_owned());
                }
                text.push_str(line);
            } else if m.role == "assistant" {
                markdown(line, &mut text, &mut row);
            } else {
                text.push_str(line);
            }
            row.bytes.end = text.len();
            if open {
                let cells = scrollbars::display_width(&text[row.bytes.clone()]);
                if cells > width {
                    width = cells;
                    widest = lines.len();
                }
            }
            lines.push(row);
        }
        if raw.len() < m.text.len()
            && let Some(last) = lines.last_mut()
        {
            text.push('…');
            last.bytes.end = text.len();
        }
        let doc = Self {
            source: raw.to_owned(),
            role: m.role.clone(),
            open,
            clipped: raw.len() < m.text.len(),
            text,
            lines,
            widest,
            syntax: OnceCell::new(),
        };
        blocks.retain(|(_, _, lines)| !lines.is_empty());
        (doc, blocks)
    }
}
