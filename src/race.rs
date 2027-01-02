//! A race owns its worktrees, never the PTYs. The engine handles the latter.
//! Keep user prompts, terminal output, test logs and patches out of SQLite.
mod adoption;
mod review;
mod storage;
#[cfg(test)]
mod tests;
mod verification;
mod worktree;

use crate::{
    engine::{Command, Sender, Update},
    jobs,
    redaction::redact,
    store::Store,
};
use adoption::{adopt, github};
use anyhow::{Result, ensure};
use review::inspect;
use rusqlite::Connection;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc,
    thread,
};
use storage::{entries, get, job, schema};
use verification::verify_tests;
use worktree::{cleanup, create};

pub enum Request {
    New {
        root: PathBuf,
        agents: Vec<String>,
        prompt: String,
        profile: i64,
        parent: Option<i64>,
    },
    Select(Option<i64>),
    Refresh,
    Job(i64, jobs::Event),
    Check(i64, String),
    Checked(i64, i64, String, Score),
    Adopt(Approval),
    Clean(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Merge,
    Squash,
    Pr,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Self::Merge => "Merge",
            Self::Squash => "Squash",
            Self::Pr => "PR",
        }
    }
}

#[derive(Clone)]
pub struct Approval {
    pub race: i64,
    pub entry: i64,
    pub method: Method,
    pub revision: String,
    pub repo: Option<String>,
}

pub enum Event {
    Board(Vec<Summary>, Option<Box<Board>>),
    Notice(String),
    Error(String),
}
#[derive(Debug, Clone)]
pub struct Summary {
    pub id: i64,
    pub root: PathBuf,
    pub branch: String,
    pub base: String,
    pub winner: Option<i64>,
    pub outcome: String,
}

pub struct Board {
    pub summary: Summary,
    pub cards: Vec<Card>,
    pub repo: Option<String>,
    pub checking: bool,
}

pub struct Card {
    pub entry: Entry,
    pub review: Review,
    pub score: Option<Score>,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: i64,
    pub agent: String,
    pub path: PathBuf,
    pub branch: String,
    pub session: Option<i64>,
    pub state: String,
    pub active: bool,
    pub removed: bool,
}

#[derive(Default)]
pub struct Review {
    pub lines: Vec<String>,
    pub widest: Option<usize>,
    pub revision: String,
    pub added: usize,
    pub deleted: usize,
    pub files: usize,
    pub problem: String,
}
#[derive(Debug, Clone)]
pub struct Score {
    pub passed: usize,
    pub total: usize,
    pub ok: bool,
    pub detail: String,
}

impl Entry {
    fn has_worktree(&self) -> bool {
        !self.removed && !self.path.as_os_str().is_empty()
    }
}

struct Manager {
    db: Connection,
    tx: Sender,
    ui: async_channel::Sender<Update>,
    selected: Option<i64>,
    testing: HashMap<i64, HashSet<i64>>,
    details: HashMap<i64, String>,
}
impl Manager {
    fn emit(&self, event: Event) {
        let _ = self.ui.send_blocking(Update::Race(event));
    }
    fn board(&self, id: i64) -> Result<Board> {
        let summary = get(&self.db, id)?;
        let repo = github(&summary.root);
        let mut cards = vec![];
        for entry in entries(&self.db, id)? {
            let review = if !entry.has_worktree() {
                Review::default()
            } else {
                inspect(&summary, &entry)
                    .map(|p| p.review)
                    .unwrap_or_else(|e| Review {
                        problem: redact(&format!("{e:#}")),
                        ..Default::default()
                    })
            };
            let score = storage::score_for(
                &self.db,
                entry.id,
                &review.revision,
                self.details.get(&entry.id),
            )?;
            cards.push(Card {
                entry,
                review,
                score,
            });
        }
        Ok(Board {
            summary,
            cards,
            repo,
            checking: self.testing.contains_key(&id),
        })
    }
    fn render(&self) -> Result<()> {
        let rows = storage::recent(&self.db)?;
        let board = self
            .selected
            .map(|id| self.board(id).map(Box::new))
            .transpose()?;
        self.emit(Event::Board(rows, board));
        Ok(())
    }
    fn check(&mut self, id: i64, cmd: String) -> Result<()> {
        ensure!(!self.testing.contains_key(&id), "正在测试");
        ensure!(
            !cmd.trim().is_empty() && cmd.len() <= 2048 && !cmd.chars().any(char::is_control),
            "请使用单行命令"
        );
        let s = get(&self.db, id)?;
        let mut tasks = vec![];
        for entry in entries(&self.db, id)? {
            if !entry.has_worktree() {
                continue;
            }
            let p = inspect(&s, &entry)?;
            tasks.push((entry, p.review.revision));
        }
        ensure!(!tasks.is_empty(), "没有可测试的工作树");
        self.testing
            .insert(id, tasks.iter().map(|(e, _)| e.id).collect());
        for (entry, revision) in tasks {
            let tx = self.tx.clone();
            let cmd = cmd.clone();
            thread::spawn(move || {
                let result = verify_tests(&entry.path, &cmd).unwrap_or_else(|e| Score {
                    passed: 0,
                    total: 0,
                    ok: false,
                    detail: redact(&format!("{e:#}")),
                });
                let _ = tx.send(Command::Race(Request::Checked(
                    id, entry.id, revision, result,
                )));
            });
        }
        Ok(())
    }

    // Only the final callback for the selected race needs a full diff refresh.
    fn checked(&mut self, id: i64, entry: i64, revision: &str, score: Score) -> Result<bool> {
        let Some(tasks) = self.testing.get_mut(&id) else {
            return Ok(false);
        };
        if !tasks.remove(&entry) {
            return Ok(false);
        }
        let last = tasks.is_empty();
        if last {
            self.testing.remove(&id);
        }
        storage::save_score(&self.db, entry, revision, &score)?;
        self.details.insert(entry, score.detail);
        Ok(last && self.selected == Some(id))
    }

    fn handle(&mut self, r: Request) -> Result<()> {
        match r {
            Request::Select(id) => self.selected = id,
            Request::Refresh => (),
            Request::New {
                root,
                agents,
                prompt,
                profile,
                parent,
            } => {
                let result = create(&self.db, &self.tx, root, agents, prompt, profile, parent);
                // Launch commands precede this notification even when only a
                // subset of worktrees were prepared successfully.
                self.tx.send(Command::RacePrepared(profile))?;
                self.selected = Some(result?);
            }
            Request::Job(id, event) => {
                if job(&self.db, id, event)? != self.selected || self.selected.is_none() {
                    return Ok(());
                }
            }
            Request::Check(id, cmd) => self.check(id, cmd)?,
            Request::Checked(id, entry, revision, score) => {
                if !self.checked(id, entry, &revision, score)? {
                    return Ok(());
                }
                self.emit(Event::Notice(
                    "测试完成。仅展示与当前差异一致的结果。".into(),
                ));
            }
            Request::Adopt(approval) => {
                ensure!(!self.testing.contains_key(&approval.race), "请等待测试结束");
                let result = adopt(&self.db, &approval)?;
                let clean = cleanup(&self.db, approval.race)
                    .unwrap_or_else(|e| format!("需手动清理 · {e}"));
                self.emit(Event::Notice(format!("已采纳 · {result} · {clean}")));
            }
            Request::Clean(id) => {
                ensure!(!self.testing.contains_key(&id), "请等待测试结束");
                self.emit(Event::Notice(cleanup(&self.db, id)?));
            }
        }
        self.render()
    }
}

pub fn start(tx: Sender, ui: async_channel::Sender<Update>) -> mpsc::Sender<Request> {
    let (send, recv) = mpsc::channel();
    thread::spawn(move || {
        let result: Result<()> = (|| {
            let db = Store::open()?.0;
            schema(&db)?;
            let mut manager = Manager {
                db,
                tx,
                ui: ui.clone(),
                selected: None,
                testing: HashMap::new(),
                details: HashMap::new(),
            };
            manager.render()?;
            for r in recv {
                if let Err(err) = manager.handle(r) {
                    manager.emit(Event::Error(redact(&format!("{err:#}"))));
                }
            }
            Ok(())
        })();
        if let Err(err) = result {
            let _ = ui.send_blocking(Update::Race(Event::Error(redact(&format!("{err:#}")))));
        }
    });
    send
}
