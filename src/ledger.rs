//! Account and usage snapshots shared by persistence, engine and reporting.
use crate::session::Quota;

pub const MAX_TOKEN_BUDGET: u64 = 1_000_000_000_000;

#[derive(Clone, Debug)]
pub struct Profile {
    pub id: i64,
    pub label: String,
    pub short: u64,
    pub long: u64,
}
#[derive(Default, Debug, Clone)]
pub struct Limits {
    pub profile: i64,
    pub agent: String,
    pub five: Option<Quota>,
    pub week: Option<Quota>,
    pub local: [bool; 2],
    pub spent: [u64; 2],
}
#[derive(Clone, Debug, Default)]
pub struct Bucket {
    pub run: i64,
    pub day: String,
    pub profile: i64,
    pub root: String,
    pub bot: Option<i64>,
    pub agent: String,
    pub model: String,
    pub start: i64,
    pub stop: i64,
    pub exit: Option<i64>,
    pub response: Option<u64>,
    pub input: u64,
    pub output: u64,
    pub read: u64,
    pub write: u64,
    pub cost: Option<f64>,
}
impl Bucket {
    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.read + self.write
    }
}
