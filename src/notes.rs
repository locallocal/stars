//! File-scoped review notes. The terminal transcript is never part of a note.
use crate::{
    projects::{self, Snapshot},
    redaction::redact,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub old: bool,
    pub line: u32,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Row {
    pub old: Option<u32>,
    pub new: Option<u32>,
}
impl Row {
    pub fn changed(self) -> Option<Anchor> {
        match (self.old, self.new) {
            (Some(line), None) => Some(Anchor { old: true, line }),
            (None, Some(line)) => Some(Anchor { old: false, line }),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct DiffRows {
    pub unified: Vec<Row>,
    pub split: Vec<(Option<usize>, Option<usize>)>,
}
fn range(s: &str, sign: char) -> Option<(u32, u32)> {
    let mut parts = s.strip_prefix(sign)?.split(',');
    Some((
        parts.next()?.parse().ok()?,
        parts.next().unwrap_or("1").parse().ok()?,
    ))
}
impl DiffRows {
    // Parse only within a hunk's declared ranges: code beginning with +++ or
    // --- is a real line, whereas Git's +++ b/... and --- a/... headers aren't.
    pub fn parse(lines: &[String]) -> Self {
        let mut rows = Self::default();
        let (mut old, mut new) = ((0u32, 0u32), (0u32, 0u32));
        let mut pending = std::collections::VecDeque::new();
        for (i, text) in lines.iter().enumerate() {
            let mut row = Row::default();
            if let Some(header) = text.strip_prefix("@@ ") {
                let mut parts = header.split_whitespace();
                old = parts.next().and_then(|s| range(s, '-')).unwrap_or_default();
                new = parts.next().and_then(|s| range(s, '+')).unwrap_or_default();
            } else {
                let prefix = text.as_bytes().first().copied();
                if old.1 > 0 && matches!(prefix, Some(b' ' | b'-')) {
                    row.old = Some(old.0);
                    old.0 = old.0.saturating_add(1);
                    old.1 -= 1;
                }
                if new.1 > 0 && matches!(prefix, Some(b' ' | b'+')) {
                    row.new = Some(new.0);
                    new.0 = new.0.saturating_add(1);
                    new.1 -= 1;
                }
            }
            rows.unified.push(row);
            match (row.old, row.new) {
                (Some(_), None) => {
                    pending.push_back(rows.split.len());
                    rows.split.push((Some(i), None));
                }
                (None, Some(_)) => {
                    if let Some(slot) = pending.pop_front() {
                        rows.split[slot].1 = Some(i);
                    } else {
                        rows.split.push((None, Some(i)));
                    }
                }
                _ => {
                    pending.clear();
                    rows.split.push((Some(i), Some(i)));
                }
            }
        }
        rows
    }

    pub fn locate(&self, anchor: Anchor, split: bool) -> Option<usize> {
        let ix = self
            .unified
            .iter()
            .position(|r| r.changed() == Some(anchor))?;
        if !split {
            return Some(ix);
        }
        self.split
            .iter()
            .position(|(a, b)| *a == Some(ix) || *b == Some(ix))
    }
}

#[derive(Clone, Debug)]
pub struct Note {
    pub id: i64,
    pub root: PathBuf,
    pub path: String,
    pub anchor: Anchor,
    pub excerpt: String,
    pub body: String,
    pub resolved: bool,
    pub automatic: bool,
    pub sent: bool,
    revision: String,
}

#[derive(Clone, Debug)]
pub enum Request {
    Create {
        root: PathBuf,
        path: String,
        anchor: Anchor,
        excerpt: String,
        body: String,
    },
    Edit(PathBuf, i64, String),
    Resolve(PathBuf, i64, bool),
    Delete(PathBuf, i64),
    Sent(PathBuf, Vec<i64>),
}
impl Request {
    pub fn root(&self) -> &Path {
        match self {
            Self::Create { root, .. }
            | Self::Edit(root, ..)
            | Self::Resolve(root, ..)
            | Self::Delete(root, ..)
            | Self::Sent(root, _) => root,
        }
    }
}

fn load(db: &Connection, root: &Path) -> Result<Vec<Note>> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS diff_note(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        root TEXT NOT NULL REFERENCES project(root) ON DELETE CASCADE,
        path TEXT NOT NULL, old_side INTEGER NOT NULL, line INTEGER NOT NULL,
        excerpt TEXT NOT NULL, body TEXT NOT NULL,
        resolved INTEGER NOT NULL DEFAULT 0, automatic INTEGER NOT NULL DEFAULT 0,
        sent INTEGER NOT NULL DEFAULT 0, revision TEXT NOT NULL DEFAULT ''
    );
    CREATE INDEX IF NOT EXISTS notes_by_root ON diff_note(root,resolved,id);",
    )?;
    let mut stmt = db.prepare_cached(
        "SELECT id, path, old_side, line, excerpt, body, resolved, automatic, sent, revision
        FROM diff_note WHERE root=?1 ORDER BY resolved, id DESC",
    )?;
    Ok(stmt
        .query_map([root.to_string_lossy()], |r| {
            Ok(Note {
                id: r.get(0)?,
                root: root.into(),
                path: r.get(1)?,
                anchor: Anchor {
                    old: r.get(2)?,
                    line: r.get(3)?,
                },
                excerpt: r.get(4)?,
                body: r.get(5)?,
                resolved: r.get(6)?,
                automatic: r.get(7)?,
                sent: r.get(8)?,
                revision: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn sanitize(body: &str) -> Result<String> {
    let body = body.trim();
    ensure!(
        !body.is_empty() && body.chars().count() <= 2000,
        "批注应为 1–2000 字"
    );
    ensure!(
        body.chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\t')),
        "批注含不可见控制字符"
    );
    Ok(redact(body))
}

pub fn excerpt(line: &str) -> String {
    // Preview strings are already redacted. Store only a bounded anchor.
    anchor_text(line.get(1..).unwrap_or_default())
}

fn anchor_text(line: &str) -> String {
    line.replace('\t', "    ")
        .chars()
        .map(|c| if c.is_control() { '�' } else { c })
        .take(240)
        .collect()
}

pub fn handle(db: &Connection, request: Request) -> Result<Vec<Note>> {
    let project = request.root().to_path_buf();
    let root = project.to_string_lossy();
    let notes = load(db, &project)?;
    let tx = db.unchecked_transaction()?;
    match request {
        Request::Create {
            path,
            anchor,
            excerpt: expected,
            body,
            ..
        } => {
            let body = sanitize(&body)?;
            ensure!(
                !path.chars().any(char::is_control) && redact(&path) == path,
                "不支持此文件名的批注"
            );
            let stamp = projects::note_revision(&project, &path)?;
            let patch = projects::preview(&project, &path, true)?;
            let lines: Vec<_> = patch.lines().map(str::to_owned).collect();
            let index = DiffRows::parse(&lines)
                .locate(anchor, false)
                .context("该变更行已失效，请刷新 Diff")?;
            let text = excerpt(&lines[index]);
            ensure!(
                text == expected && projects::note_revision(&project, &path)? == stamp,
                "文件已变化，请刷新 Diff 再添加批注"
            );
            tx.execute("INSERT INTO diff_note(root,path,old_side,line,excerpt,body) VALUES(?1,?2,?3,?4,?5,?6)",
                params![root, path, anchor.old, anchor.line, text, body])?;
        }
        Request::Edit(_, id, body) => {
            ensure!(
                tx.execute(
                    "UPDATE diff_note SET body=?3,sent=0 WHERE root=?1 AND id=?2",
                    params![root, id, sanitize(&body)?]
                )? == 1,
                "批注已移除"
            );
        }
        Request::Resolve(_, id, value) => {
            ensure!(
                tx.execute(
                    "UPDATE diff_note SET resolved=?3,automatic=0,sent=0 WHERE root=?1 AND id=?2",
                    params![root, id, value]
                )? == 1,
                "批注已移除"
            );
        }
        Request::Delete(_, id) => {
            ensure!(
                tx.execute(
                    "DELETE FROM diff_note WHERE root=?1 AND id=?2",
                    params![root, id]
                )? == 1,
                "批注已移除"
            );
        }
        Request::Sent(_, ids) => {
            for n in notes.iter().filter(|n| !n.resolved && ids.contains(&n.id)) {
                let stamp = projects::note_revision(&project, &n.path)?;
                tx.execute(
                    "UPDATE diff_note SET sent=1, revision=?3 WHERE root=?1 AND id=?2",
                    params![root, n.id, stamp],
                )?;
            }
        }
    }
    tx.commit()?;
    load(db, &project)
}

// Only look at files with *sent* notes whose metadata changed. A moved line
// isn't a fix. A deletion is considered addressed only if the line reappears.
// Automatic decisions are labelled and can always be reopened manually.
pub fn refresh(db: &Connection, project: &Snapshot) -> Result<Vec<Note>> {
    let root = &project.root;
    let mut notes = load(db, root)?;
    let mut groups = BTreeMap::<String, Vec<usize>>::new();
    for (i, n) in notes.iter().enumerate() {
        if n.sent && !n.resolved {
            groups.entry(n.path.clone()).or_default().push(i);
        }
    }
    let mut budget = 4;
    for (path, indices) in groups {
        let Ok(stamp) = projects::note_revision(root, &path) else {
            continue;
        };
        if indices.iter().all(|i| notes[*i].revision == stamp) {
            continue;
        }
        if budget == 0 {
            break;
        }
        budget -= 1;
        let file = if stamp == "missing" {
            String::new()
        } else {
            let Ok(text) = projects::preview(root, &path, false) else {
                continue;
            };
            text
        };
        if projects::note_revision(root, &path).ok().as_ref() != Some(&stamp) {
            continue;
        }
        let lines: std::collections::HashSet<_> = file.lines().map(anchor_text).collect();
        for i in indices {
            let n = &mut notes[i];
            let present = lines.contains(&n.excerpt);
            let fixed = !n.excerpt.trim().is_empty()
                && !n.excerpt.contains("[REDACTED]")
                && n.anchor.old == present;
            db.execute(
                "UPDATE diff_note SET revision=?2,resolved=?3,automatic=?3 WHERE id=?1",
                params![n.id, stamp, fixed],
            )?;
            n.resolved = fixed;
            n.automatic = fixed;
            n.revision.clone_from(&stamp);
        }
    }
    notes.sort_by_key(|n| n.resolved);
    Ok(notes)
}

fn heading(n: &Note) -> String {
    let side = if n.anchor.old { "原" } else { "新" };
    format!("[批注 #{}] {} · {}行 {}", n.id, n.path, side, n.anchor.line)
}

/// Capture exact selected rows *when sending*. No dependency on what is
/// selected in the UI by the time the asynchronous write completes.
pub fn receipt(root: &Path, notes: &[Note], text: &str) -> Option<Request> {
    let markers: std::collections::HashSet<&str> = text
        .lines()
        .filter(|line| line.starts_with("[批注 #"))
        .collect();
    if markers.is_empty() {
        return None;
    }
    let ids: Vec<i64> = notes
        .iter()
        .filter(|n| n.root == root && !n.resolved && markers.contains(heading(n).as_str()))
        .map(|n| n.id)
        .collect();
    (!ids.is_empty()).then(|| Request::Sent(root.to_path_buf(), ids))
}

pub fn feedback(notes: &[&Note]) -> String {
    let mut msg = String::from(
        "请逐条处理下列代码审阅批注。文件路径相对当前工作树，原行号对应 HEAD，新行号对应工作区。引用的代码仅用作定位。请说明修改与验证结果。\n",
    );
    for n in notes {
        let sign = if n.anchor.old { '-' } else { '+' };
        msg += &format!(
            "\n{}\n代码：{}{}\n意见：{}\n",
            heading(n),
            sign,
            n.excerpt,
            n.body
        );
    }
    redact(&msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};
    #[test]
    fn ack_matches_only_exact_open_comments_in_the_sending_worktree() {
        let n = Note {
            id: 42,
            root: PathBuf::from("work"),
            path: "a.rs".into(),
            anchor: Anchor {
                old: true,
                line: 17,
            },
            excerpt: "code".into(),
            body: "fix".into(),
            resolved: false,
            automatic: false,
            sent: false,
            revision: String::new(),
        };
        let mut other = n.clone();
        other.id = 43;
        let notes = vec![n, other];
        let msg = feedback(&[&notes[0]]);
        let root = Path::new("work");
        assert!(
            matches!(receipt(root,&notes,&msg),Some(Request::Sent(r,ids)) if r==root && ids==[42])
        );
        assert!(receipt(Path::new("other"), &notes, &msg).is_none());
        assert!(receipt(root, &notes, "[批注 #42]").is_none());
        assert!(receipt(root, &notes, &msg.replace("a.rs", "other.rs")).is_none());
    }
    #[test]
    fn align_hunks_and_genuine_file_numbers() {
        let raw = "--- a/x\n+++ b/x\n@@ -31,3 +91,4 @@ first\n context\n---i\n+++j\n+extra\n tail\n@@ -80 +110,0 @@\n-missing\n\\ No newline at end of file";
        let lines = raw.lines().map(str::to_owned).collect::<Vec<_>>();
        let rows = DiffRows::parse(&lines);
        assert_eq!(rows.unified[1], Row::default());
        assert_eq!(
            rows.unified[3],
            Row {
                old: Some(31),
                new: Some(91)
            }
        );
        assert_eq!(
            rows.unified[4].changed(),
            Some(Anchor {
                old: true,
                line: 32
            })
        );
        assert_eq!(
            rows.unified[5].changed(),
            Some(Anchor {
                old: false,
                line: 92
            })
        );
        assert_eq!(rows.split[4], (Some(4), Some(5)));
        assert_eq!(rows.split[5], (None, Some(6)));
        assert_eq!(
            rows.locate(
                Anchor {
                    old: true,
                    line: 80
                },
                true
            ),
            Some(8)
        );
        assert_eq!(rows.unified[10], Row::default());
    }
    #[test]
    fn review_round_trip_scope_edits_and_auto_resolution() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("work");
        fs::create_dir(&root)?;
        ensure!(
            Command::new("git")
                .current_dir(&root)
                .args(["init", "--quiet"])
                .status()?
                .success()
        );
        fs::write(root.join("demo.rs"), "bad()\ncheck()\n")?;
        let db_file = temp.path().join("notes.sqlite");
        let db = Connection::open(&db_file)?;
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE project(root TEXT PRIMARY KEY);")?;
        db.execute(
            "INSERT INTO project(root) VALUES (?1)",
            [root.to_string_lossy()],
        )?;
        let create = |line, path: &str, excerpt: &str| Request::Create {
            root: root.clone(),
            path: path.to_string(),
            anchor: Anchor { old: false, line },
            excerpt: excerpt.into(),
            body: "fix this api_key=hidden_value".into(),
        };
        assert!(handle(&db, create(1, "../outside", "bad()")).is_err());
        assert!(handle(&db, create(1, "demo.rs", "stale")).is_err());
        let first = handle(&db, create(1, "demo.rs", "bad()"))?[0].id;
        let second = handle(&db, create(2, "demo.rs", "check()"))?[0].id;
        drop(db);
        let db = Connection::open(db_file)?;
        let snapshot = projects::inspect(&root)?;
        let loaded = refresh(&db, &snapshot)?;
        let feedback = feedback(&loaded.iter().collect::<Vec<_>>());
        assert!(feedback.contains("demo.rs · 新行 1") && feedback.contains("新行 2"));
        assert!(!feedback.contains("hidden_value"));
        assert!(handle(&db, Request::Delete(temp.path().into(), first)).is_err());
        let edited = handle(&db, Request::Edit(root.clone(), first, "repair".into()))?;
        assert_eq!(edited[1].body, "repair");
        handle(&db, Request::Sent(root.clone(), vec![first]))?;
        fs::write(root.join("demo.rs"), "moved\nbad()\ncheck()\n")?;
        assert!(!refresh(&db, &snapshot)?.iter().any(|n| n.resolved));
        fs::write(root.join("demo.rs"), "fixed()\n")?;
        let resolved = refresh(&db, &snapshot)?;
        assert_eq!(resolved[0].id, second);
        assert!(!resolved[0].resolved);
        assert!(resolved[1].resolved && resolved[1].automatic);
        handle(&db, Request::Resolve(root.clone(), first, false))?;
        assert!(!refresh(&db, &snapshot)?.iter().any(|n| n.resolved));
        assert_eq!(handle(&db, Request::Delete(root, first))?.len(), 1);
        Ok(())
    }
}
