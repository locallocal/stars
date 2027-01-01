//! Parse the preview snapshot once. Ranges are UTF-8 byte offsets into the
//! original lines, before tab expansion. Theme tokens are resolved at paint time.
use crate::{
    extensions::themes::{BLUE, GOLD, GREEN, MUTED, RED},
    notes::DiffRows,
};
use std::{ops::Range, path::Path, sync::LazyLock};
use two_face::re_exports::syntect::{
    easy::ScopeRangeIterator,
    parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet},
};

static GRAMMARS: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_no_newlines);
static COLORS: LazyLock<Vec<(Scope, u32)>> = LazyLock::new(|| {
    [
        ("comment", MUTED),
        ("string", GREEN),
        ("keyword", GOLD),
        ("storage", GOLD),
        ("constant", RED),
        ("entity.name", BLUE),
        ("entity.other.attribute-name", GOLD),
        ("support", BLUE),
        ("variable.function", BLUE),
        ("variable.language", RED),
        ("variable.other.key", BLUE),
        ("markup.heading", GOLD),
        ("markup.raw", GREEN),
        ("invalid", RED),
    ]
    .map(|(name, color)| (Scope::new(name).expect("static syntax scope"), color))
    .into()
});

// Minified assets and generated code can be a single half-megabyte line.
// Keep them selectable without running the regex engine on those lines.
const MAX_LINE_BYTES: usize = 4096;
type Span = (Range<usize>, u32);

#[derive(Default)]
pub(in crate::ui) struct Syntax {
    starts: Vec<usize>,
    tokens: Vec<Span>,
}

fn grammar(path: &str, first: &str) -> Option<&'static SyntaxReference> {
    // Never reopen a file to infer the language. Preview data has already
    // passed the project's path checks and redaction.
    let path = Path::new(path);
    let name = path.file_name()?.to_str()?;
    let syntax = GRAMMARS
        .find_syntax_by_extension(name)
        .or_else(|| GRAMMARS.find_syntax_by_extension(path.extension()?.to_str()?))
        .or_else(|| {
            if first.starts_with("#!") && first.len() <= MAX_LINE_BYTES {
                GRAMMARS.find_syntax_by_first_line(first)
            } else {
                None
            }
        })?;
    (syntax.name != "Plain Text").then_some(syntax)
}

impl Syntax {
    /// Markdown identifies a grammar by language name or extension, not by path.
    pub(in crate::ui) fn fence<'a>(language: &str, lines: impl Iterator<Item = &'a str>) -> Self {
        let mut result = Self::default();
        let Some(syntax) = GRAMMARS.find_syntax_by_token(language) else {
            return result;
        };
        let mut parser = Parser::new(syntax);
        for line in lines {
            result.starts.push(result.tokens.len());
            parser.line(line, 0, Some(&mut result.tokens));
        }
        result.starts.push(result.tokens.len());
        result
    }

    pub(in crate::ui) fn parse(path: &str, lines: &[String], diff: Option<&DiffRows>) -> Self {
        let mut result = Self::default();
        let Some(syntax) = lines.first().and_then(|first| grammar(path, first)) else {
            return result;
        };
        let mut current = Parser::new(syntax);
        let mut original = diff.map(|_| Parser::new(syntax));
        result.starts.reserve(lines.len() + 1);
        for (i, line) in lines.iter().enumerate() {
            result.starts.push(result.tokens.len());
            if let (Some(rows), Some(old)) = (diff, &mut original) {
                let meta = rows.unified[i];
                if meta.old.is_none() && meta.new.is_none() {
                    if line.starts_with("@@ ") {
                        *old = Parser::new(syntax);
                        current = Parser::new(syntax);
                    }
                    continue;
                }
                // A deleted comment opener must not affect the working tree.
                // Context advances both parsers but only needs one visible row.
                if meta.old.is_some() {
                    old.line(line, 1, meta.new.is_none().then_some(&mut result.tokens));
                }
                if meta.new.is_some() {
                    current.line(line, 1, Some(&mut result.tokens));
                }
            } else {
                current.line(line, 0, Some(&mut result.tokens));
            }
        }
        result.starts.push(result.tokens.len());
        result
    }

    pub(in crate::ui) fn spans(&self, row: usize) -> &[Span] {
        match self.starts.get(row..) {
            Some([start, end, ..]) => &self.tokens[*start..*end],
            _ => &[],
        }
    }
}

struct Parser {
    syntax: &'static SyntaxReference,
    state: ParseState,
    stack: ScopeStack,
}

impl Parser {
    fn new(syntax: &'static SyntaxReference) -> Self {
        Self {
            syntax,
            state: ParseState::new(syntax),
            stack: ScopeStack::new(),
        }
    }

    fn line(&mut self, text: &str, prefix: usize, mut output: Option<&mut Vec<Span>>) {
        let source = &text[prefix..];
        if source.len() > MAX_LINE_BYTES {
            *self = Self::new(self.syntax);
            return;
        }
        let Ok(ops) = self.state.parse_line(source, &GRAMMARS) else {
            *self = Self::new(self.syntax);
            return;
        };
        let mut previous = None;
        for (range, op) in ScopeRangeIterator::new(&ops, source) {
            if self.stack.apply(op).is_err() || self.stack.len() > 256 {
                *self = Self::new(self.syntax);
                return;
            }
            let Some(spans) = output.as_deref_mut() else {
                continue;
            };
            if range.is_empty() {
                continue;
            }
            let ink = self.stack.as_slice().iter().rev().find_map(|scope| {
                COLORS
                    .iter()
                    .find_map(|(pattern, ink)| pattern.is_prefix_of(*scope).then_some(*ink))
            });
            if let Some(color) = ink {
                if previous == ink
                    && let Some((last, _)) = spans.last_mut()
                {
                    last.end = prefix + range.end;
                } else {
                    spans.push((prefix + range.start..prefix + range.end, color));
                }
            }
            previous = ink;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(path: &str, src: &str, diff: bool) -> Syntax {
        let lines = src.lines().map(String::from).collect::<Vec<_>>();
        let rows = diff.then(|| DiffRows::parse(&lines));
        let syntax = Syntax::parse(path, &lines, rows.as_ref());
        for (row, line) in lines.iter().enumerate() {
            let mut end = usize::from(diff);
            for (range, _) in syntax.spans(row) {
                assert!(end <= range.start && !range.is_empty());
                assert!(line.get(range.clone()).is_some());
                end = range.end;
            }
        }
        syntax
    }

    #[test]
    fn source_ranges_survive_unicode_tabs_and_multiline_comments() {
        let source = "/* 开始\n\t注释 */ let msg = \"🌟\";\nfn main() {}";
        let syntax = parse("src/main.rs", source, false);
        let line = source.lines().nth(1).unwrap();
        let ink = |text| {
            let byte = line.find(text).unwrap();
            syntax
                .spans(1)
                .iter()
                .find(|(r, _)| r.contains(&byte))
                .map(|(_, ink)| *ink)
        };
        assert_eq!(ink("注释"), Some(MUTED));
        assert_eq!(ink("let"), Some(GOLD));
        assert_eq!(ink("🌟"), Some(GREEN));
        assert!(syntax.spans(2).iter().any(|(_, ink)| *ink == BLUE));
        assert!(syntax.spans(3).is_empty());
    }

    #[test]
    fn diff_prefixes_and_headers_stay_unstyled_and_hunks_are_isolated() {
        let patch = "--- a/x.rs\n+++ b/x.rs\n@@ -1,2 +1,2 @@\n-/*\n+let x = 5;\n let y = 1;\n@@ -15 +15 @@\n-fn old() {}\n+fn new() {}";
        let syntax = parse("x.rs", patch, true);
        for row in [0, 1, 2, 6] {
            assert!(syntax.spans(row).is_empty());
        }
        assert_eq!(syntax.spans(3)[0].1, MUTED);
        for (row, keyword) in [(4, "let"), (5, "let"), (7, "fn"), (8, "fn")] {
            assert_eq!(syntax.spans(row)[0], (1..1 + keyword.len(), GOLD));
        }
    }

    #[test]
    fn recognizes_common_names_and_extensions_and_skips_generated_lines() {
        for (name, source) in [
            ("Cargo.toml", "edition = \"2024\""),
            ("Dockerfile", "FROM scratch"),
            ("cli.py", "def main():"),
            ("main.ts", "const n = 1;"),
            ("package.json", "{\"v\": 3}"),
        ] {
            assert!(!parse(name, source, false).spans(0).is_empty(), "{name}");
        }
        let long = format!("{}\nlet x = 5;", "x".repeat(MAX_LINE_BYTES + 1));
        let syntax = parse("x.rs", &long, false);
        assert!(syntax.spans(0).is_empty());
        assert!(!syntax.spans(1).is_empty());
        assert!(
            parse("file.unknown", "fn main() {}", false)
                .spans(0)
                .is_empty()
        );
    }
}
