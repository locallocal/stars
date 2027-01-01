//! L1 observes PTY output in place. L2 tails a native log on the background
//! worker. Snapshots contain counters and metadata only, never message bodies.
mod discovery;
mod osc;
mod reader;
#[cfg(test)]
mod tests;
mod usage;

use crate::session::{Message, Metrics};
use discovery::Discovery;
use osc::Osc;
use reader::Transcript;
use std::path::Path;
use usage::Ledger;

pub struct Telemetry {
    osc: Osc,
    metrics: Metrics,
    discovery: Discovery,
    log: Option<Transcript>,
    ledger: Ledger,
}

impl Telemetry {
    /// Construct before spawning the PTY so stale sessions aren't candidates.
    pub fn new(agent: &str, cwd: &Path) -> Self {
        Self::for_profile(agent, cwd, None)
    }

    pub fn for_profile(agent: &str, cwd: &Path, home: Option<&Path>) -> Self {
        Self::with_source(Some(agent), cwd, home)
    }

    /// Skip discovery entirely, including environment overrides and profile indexes.
    pub fn terminal_only(cwd: &Path) -> Self {
        Self::with_source(None, cwd, None)
    }

    fn with_source(agent: Option<&str>, cwd: &Path, home: Option<&Path>) -> Self {
        Self {
            osc: Osc::default(),
            metrics: Metrics::default(),
            discovery: Discovery::new(agent, cwd, home),
            log: None,
            ledger: Ledger::default(),
        }
    }

    /// Only a native CLI session identifier qualifies, never a Stars row id.
    #[cfg(test)]
    pub fn with_session_id(mut self, id: &str) -> Self {
        self.discovery.expected = Some(id.to_owned());
        self
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.osc.feed(bytes, &mut self.metrics);
    }

    /// ACP events share the bounded, redacted chat projection with file-backed CLIs.
    pub fn record(&mut self, row: &serde_json::Value) {
        self.ledger.apply(row, &mut self.metrics);
    }

    pub fn messages(&self) -> Vec<Message> {
        self.ledger.messages()
    }

    pub fn snapshot(&self) -> Metrics {
        self.ledger.snapshot(&self.metrics)
    }

    /// Background worker only. No discovery or reads for unsupported CLIs.
    pub fn poll(&mut self) {
        if self.log.is_none() {
            let Some(log) = self.discovery.discover() else {
                return;
            };
            self.metrics.transcript = Some(log.path.clone());
            self.discovery.bind();
            self.log = Some(log);
        }
        if let Some(log) = &mut self.log
            && log.read(&mut self.ledger, &mut self.metrics).is_err()
        {
            self.discovery.retry(log);
            self.log = None;
            self.ledger = Ledger::default();
            self.metrics = Metrics::default();
        }
    }
}
