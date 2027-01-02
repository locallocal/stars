//! Session snapshots shared by the engine, persistence and desktop.
//! A restored snapshot never owns a running process.
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Session {
    pub id: i64,
    pub link: Link,
    /// Immutable owner from session_bot, independent of the current job snapshot.
    pub bot_id: Option<i64>,
    pub root: PathBuf,
    pub agent: String,
    pub metrics: Metrics,
    pub pid: Option<u32>,
    pub exit: Option<u32>,
}

impl Session {
    /// Managed terminals remain available to their job, outside user session navigation.
    pub fn bot_managed(&self) -> bool {
        self.bot_id.is_some() || self.link.kind == "bot"
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub profile: i64,
    pub parent: Option<i64>,
    pub kind: String,
    pub chat: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub status: String,
    pub exit_code: Option<i32>,
    pub model: String,
    pub effort: String,
    pub five_hour: Option<Quota>,
    pub seven_day: Option<Quota>,
    pub response_ms: Option<u64>,
    /// Exclusive counts: cached and newly cached tokens have their own slots.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub tokens: u64,
    pub tps: Option<f64>,
    pub cost_usd: Option<f64>,
    pub context_pct: Option<f64>,
    pub transcript: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quota {
    pub used_pct: f64,
    pub resets_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Progress,
    Final,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub role: String,
    pub text: String,
    pub title: String,
    pub elapsed_ms: Option<u64>,
    /// Byte offset after the separator of a paired command and its visible output.
    pub output_start: Option<usize>,
    pub phase: Option<Phase>,
    pub failed: bool,
    /// Native turn boundary when the log does not include the user's prompt.
    pub turn_start: bool,
}
