//! Shared dispatch and event contracts for managed PTY sessions.
use std::{path::PathBuf, sync::mpsc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Run(i64),
    Race(i64),
    Bot(i64),
}

#[derive(Debug)]
pub struct Launch {
    pub owner: Owner,
    pub root: PathBuf,
    pub agent: String,
    pub prompt: String,
    pub profile: i64,
    pub parent: Option<i64>,
}

/// A human answer is valid only for the original task and its live PTY.
/// Keep the question for retry if the engine rejects it before writing.
#[derive(Debug)]
pub struct Reply {
    pub owner: Owner,
    pub session: i64,
    pub question: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub enum Event {
    ReplyRejected(String),
    Started(i64),                     // session id
    Failed(String),                   // launch / delivery failed
    Message(crate::session::Message), // hook title worker_done, heartbeat, question, plan etc; text = payload
    Exited(u32),
}

#[derive(Debug)]
pub struct Cli {
    pub args: Vec<String>, // includes domain, e.g. ["run","dispatch",...]
    pub cwd: PathBuf,
    pub session: Option<i64>, // from STARS_SESSION_ID
    pub reply: mpsc::Sender<Result<String, String>>,
}
impl Cli {
    pub fn flag(&self, k: &str) -> Option<&str> {
        self.args
            .windows(2)
            .find(|a| a[0] == k)
            .map(|a| a[1].as_str())
    }
}
