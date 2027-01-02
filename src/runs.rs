//! Persistent DAG scheduler. All mutations and owner callbacks go through one
//! blocking worker. No Git or SQLite operation runs on the GPUI thread.
mod cli;
mod plan;
mod review;
mod scheduler;
mod state;
mod storage;
use crate::{
    engine::{Sender, Update},
    jobs,
    redaction::redact,
    store::Store,
};
use anyhow::Result;
use chrono::Local;
pub use review::Mark;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::mpsc};

const PLAN: &str = "coordinator";

#[derive(Debug)]
pub enum Request {
    Job(i64, jobs::Event),
    Cli(jobs::Cli),
    Dispatch(Dispatch),
    Control(i64, Control),
    Review(i64, String),
    Annotate(Mark, String),
    Refresh,
}

#[derive(Debug, Clone)]
pub struct Dispatch {
    pub root: PathBuf,
    pub goal: String,
    pub agent: String,
    pub profile: i64,
    pub parallel: usize,
    pub plan: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Control {
    Pause,
    Resume,
    Cancel,
    Retry(String),
    Complete(String, String),
    Decision(String, Decision, String),
    Plan(String),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Decision {
    Approve,
    Reject,
    Revise,
}

#[derive(Debug, Clone)]
pub enum Event {
    Snapshot(Vec<Run>),
    Created(i64),
    Review(Review),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct Review {
    pub run: i64,
    pub task: String,
    pub summary: String,
    pub lines: Vec<String>,
    pub marks: Vec<Option<Mark>>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Live,
    Paused,
    Recovery,
    Completed,
    Cancelled,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Queued,
    Starting,
    Running,
    Gate,
    Question,
    Rejected,
    Failed,
    Interrupted,
    Done,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    #[serde(alias = "key")]
    pub id: String,
    #[serde(default)]
    pub agent: String,
    pub prompt: String,
    #[serde(default, alias = "depends_on", alias = "deps")]
    pub after: Vec<String>,
    #[serde(default)]
    pub gate: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Task {
    pub spec: Spec,
    pub stage: Stage,
    pub job: Option<i64>,
    pub session: Option<i64>,
    pub tree: Option<PathBuf>,
    pub branch: String,
    pub percent: u8,
    pub note: String,
    pub updated: i64,
    approved: bool,
    pub instructions: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Signal {
    pub time: i64,
    pub task: String,
    pub kind: String,
    pub body: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Run {
    pub id: i64,
    pub root: PathBuf,
    pub base: String,
    pub profile: i64,
    pub goal: String,
    pub agent: String,
    pub parallel: usize,
    pub created: i64,
    pub updated: i64,
    pub mode: Mode,
    pub tasks: Vec<Task>,
    pub inbox: Vec<Signal>,
}

fn now() -> i64 {
    Local::now().timestamp()
}
fn safe(s: &str, max: usize) -> String {
    redact(s)
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control() || *c == '\n')
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}
struct Scheduler {
    db: Store,
    tx: Sender,
}

impl Scheduler {
    fn receive(&self, request: Request, ui: &async_channel::Sender<Update>) -> Result<()> {
        let mut created = None;
        let run = match request {
            Request::Job(_, jobs::Event::Message(m))
                if m.role != "system"
                    || !matches!(
                        m.title.as_str(),
                        "worker_done" | "heartbeat" | "question" | "bot_answered"
                    ) =>
            {
                return Ok(());
            }
            Request::Job(owner, e) => {
                let Some(id) = self.event(owner, e)? else {
                    return Ok(());
                };
                Some(id)
            }
            Request::Cli(cli) => {
                let Some(id) = self.reply_cli(cli) else {
                    return Ok(());
                };
                Some(id)
            }
            Request::Dispatch(d) => {
                let id = self.create(d)?;
                created = Some(id);
                Some(id)
            }
            Request::Control(id, c) => {
                self.act(id, c)?;
                Some(id)
            }
            Request::Review(id, key) => {
                let review = self.get(id)?.review(&key)?;
                let _ = ui.send_blocking(Update::Runs(Event::Review(review)));
                return Ok(());
            }
            Request::Annotate(mark, body) => return self.annotate(&mark, &body),
            Request::Refresh => None,
        };
        if let Some(id) = run {
            self.pump(id)?;
        }
        let _ = ui.send_blocking(Update::Runs(Event::Snapshot(self.list(false)?)));
        if let Some(id) = created {
            let _ = ui.send_blocking(Update::Runs(Event::Created(id)));
        }
        Ok(())
    }
}

pub fn start(tx: Sender, ui: async_channel::Sender<Update>) -> mpsc::Sender<Request> {
    let (send, recv) = mpsc::channel();
    std::thread::spawn(move || {
        let scheduler = match Store::open().and_then(|db| Scheduler::open(db, tx)) {
            Ok(s) => s,
            Err(e) => {
                let _ = ui.send_blocking(Update::Runs(Event::Error(safe(&e.to_string(), 1024))));
                return;
            }
        };
        for request in std::iter::once(Request::Refresh).chain(recv) {
            if ui.is_closed() {
                break;
            }
            if let Err(e) = scheduler.receive(request, &ui) {
                let _ = ui.send_blocking(Update::Runs(Event::Error(safe(&e.to_string(), 1024))));
            }
        }
    });
    send
}

#[cfg(test)]
mod tests;
