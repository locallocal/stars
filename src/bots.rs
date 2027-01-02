//! Resident bot actor. One channel owns the scheduler and all bot mutations.
//! Configuration and bounded, explicit work reports are durable. No PTY output,
//! native transcripts, webhooks or implicit model text are copied into SQLite.
mod automation;
mod cli;
mod delegate;
pub(crate) use delegate::{assistant_id, route};
mod dispatch;
mod management;
mod memory;
mod planner;
mod queue;
pub mod schedule;
mod skills;
mod storage;
#[cfg(test)]
mod tests;
pub(crate) mod tools;

use crate::{
    engine::{Sender, Update},
    jobs,
    redaction::{redact, sensitive},
};
use anyhow::{Context, Result, ensure};
use chrono::Local;
pub(crate) use management::validate_name;
pub use memory::Document;
use rusqlite::Connection;
use serde::Serialize;
use std::{collections::HashSet, path::PathBuf, sync::mpsc, thread, time::Duration};

#[derive(Clone, Debug, Serialize)]
pub struct Bot {
    pub id: i64,
    pub name: String,
    /// Only project coordinators have a permanent working directory.
    pub root: PathBuf,
    pub workspace: i64,
    pub host: Option<i64>,
    pub agent: String,
    pub profile: i64,
    pub enabled: bool,
    pub home: PathBuf,
    // Local suggestions for the desktop form, never sent to the CLI or a worker.
    #[serde(skip)]
    pub template: String,
    #[serde(skip)]
    pub goal: String,
}

impl Bot {
    pub fn is_project(&self) -> bool {
        !self.root.as_os_str().is_empty()
    }

    fn base(&self) -> Result<&std::path::Path> {
        self.home.parent().context("助手目录不可用")
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Crew {
    pub id: i64,
    pub name: String,
    pub members: Vec<i64>,
}

impl Crew {
    /// Shared between preview and dispatch so both resolve the same recipients.
    pub fn targets<'a>(&self, bots: &[Bot], text: &'a str) -> Result<(Vec<Bot>, &'a str)> {
        let members: Vec<_> = bots
            .iter()
            .filter(|b| self.members.contains(&b.id))
            .collect();
        ensure!(
            members.len() == self.members.len(),
            "群组成员已改变，请刷新"
        );
        let mut rest = text.trim();
        let mut ids = HashSet::new();
        while let Some(after) = rest.strip_prefix('@') {
            let (name, remaining) = after
                .split_once(char::is_whitespace)
                .context("请在 @成员 后写明任务")?;
            if name.eq_ignore_ascii_case("everyone") {
                ids.extend(self.members.iter().copied());
            } else {
                ids.insert(
                    members
                        .iter()
                        .find(|b| b.name.eq_ignore_ascii_case(name))
                        .context("@ 的助手不在本组")?
                        .id,
                );
            }
            rest = remaining.trim_start();
        }
        ensure!(
            !ids.is_empty() && !rest.is_empty(),
            "请使用 @everyone 或 @成员 开头，随后写明任务"
        );
        let targets = members
            .into_iter()
            .filter(|b| ids.contains(&b.id))
            .cloned()
            .collect();
        Ok((targets, rest))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub root: PathBuf,
    pub id: i64,
    pub bot: i64,
    pub rule: String,
    pub goal: String,
    pub filter: String,
    pub enabled: bool,
    pub next: Option<i64>,
    pub last: Option<i64>,
    pub note: String,
    pub(crate) anchor: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Record {
    pub root: PathBuf,
    pub position: usize,
    pub dependencies: Vec<i64>,
    pub parent: Option<i64>,
    pub id: i64,
    pub bot: i64,
    pub name: String,
    pub session: Option<i64>,
    pub state: String,
    pub source: String,
    pub goal: String,
    pub detail: String,
    pub started: i64,
    pub batch: Option<i64>,
}
impl Record {
    pub fn active(&self) -> bool {
        Self::pending_state(&self.state)
    }
    fn pending_state(state: &str) -> bool {
        Self::active_state(state)
            || matches!(state, "queued" | "blocked" | "unassigned" | "planning")
    }
    pub fn executing(&self) -> bool {
        Self::active_state(&self.state)
    }
    fn active_state(state: &str) -> bool {
        matches!(state, "launching" | "running" | "waiting" | "approval")
    }
    pub fn waiting(&self) -> bool {
        matches!(self.state.as_str(), "waiting" | "approval")
    }
    pub fn label(&self) -> &'static str {
        if self.state == "blocked" && self.source == "任务编排" {
            return "已暂停";
        }
        Self::state_label(&self.state)
    }
    fn state_label(state: &str) -> &'static str {
        match state {
            "queued" => "排队中",
            "blocked" => "等待依赖",
            "unassigned" => "待分配",
            "planning" => "等待子任务",
            "cancelled" => "已取消",
            "launching" => "启动中",
            "running" => "执行中",
            "waiting" => "待回复",
            "approval" => "待确认",
            "done" => "已完成",
            "failed" => "失败",
            "interrupted" => "已中断",
            "closed" => "已退出",
            _ => "未知",
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Batch {
    pub id: i64,
    pub crew: i64,
    pub goal: String,
    pub started: i64,
    pub summary: String,
    pub pending: bool,
}

#[derive(Default, Debug, Serialize)]
pub struct Data {
    pub bots: Vec<Bot>,
    pub crews: Vec<Crew>,
    pub plans: Vec<Plan>,
    pub jobs: Vec<Record>,
    pub batches: Vec<Batch>,
}
impl Data {
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    pub fn project(&self, root: &std::path::Path) -> Option<&Bot> {
        self.bots.iter().find(|b| b.is_project() && b.root == root)
    }
    pub fn bot(&self, id: i64) -> Option<&Bot> {
        self.bots.iter().find(|b| b.id == id)
    }
}

#[derive(Debug)]
pub enum RunControl {
    Pause,
    Resume,
    Cancel,
    Complete(String),
}

#[derive(Debug)]
pub enum Request {
    Refresh,
    Prepared(i64, Result<PathBuf, String>),
    Delegate(PathBuf, i64, jobs::Launch),
    DelegateAnswer(jobs::Reply),
    RunControl(Vec<i64>, RunControl),
    Project {
        id: i64,
        agent: String,
        profile: i64,
        host: Option<i64>,
    },
    Cli(jobs::Cli),
    Tools(i64, jobs::Cli),
    Trigger(String, String),
    Job(i64, jobs::Event),
    Read(i64, Document),
    Change(Change),
}

#[derive(Debug, Clone)]
pub enum Change {
    Create {
        name: String,
        host: Option<i64>,
        agent: String,
        profile: i64,
        template: String,
        soul: Option<String>,
        goal: String,
    },
    Toggle(i64, bool),
    Archive(i64),
    Save {
        bot: i64,
        doc: Document,
        original: String,
        text: String,
    },
    Configure {
        bot: i64,
        agent: String,
        profile: i64,
        host: Option<i64>,
    },
    Run(i64, String, PathBuf),
    #[cfg(feature = "desktop")]
    External(String, PathBuf),
    Cancel(i64),
    Retry(i64),
    Assign(i64, i64),
    Prioritize(i64),
    Reply(i64, String),
    Crew(String, Vec<i64>),
    Disband(i64),
    Group(i64, String, PathBuf),
    Schedule {
        root: PathBuf,
        bot: i64,
        rule: String,
        goal: String,
        filter: String,
    },
    Enable(i64, bool),
    Remove(i64),
    Fire(i64),
}

#[derive(Debug)]
pub enum Event {
    Snapshot(Box<Data>),
    Created(Result<Bot, String>),
    Document(i64, Document, String),
    Saved(i64, Document, String),
    Notice(String),
    Error(String),
    Stopped(String),
}

enum Receipt {
    Created(Bot),
    Saved(i64, Document, String),
    Notice(String),
}

fn now() -> i64 {
    Local::now().timestamp()
}

fn clean(text: &str, limit: usize) -> String {
    redact(text)
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(limit)
        .collect()
}
fn prompt(text: &str) -> Result<String> {
    let text = text.trim();
    ensure!(
        !text.is_empty() && text.len() <= 16_384,
        "请填写任务或回复，最长 16 KiB"
    );
    ensure!(
        !sensitive(text) && !text.chars().any(|c| c.is_control() && c != '\n'),
        "文本含敏感凭据或控制字符，请清理后重试"
    );
    Ok(text.to_owned())
}
type Ui = async_channel::Sender<Update>;

struct Desk {
    events: std::cell::RefCell<std::collections::HashMap<i64, String>>,
    db: Connection,
    base: PathBuf,
    tx: Sender,
}

impl Desk {
    fn handle(&self, req: Request, ui: &Ui) -> Result<bool> {
        match req {
            Request::Tools(id, cli) => {
                let result = self
                    .worker(id)
                    .and_then(|bot| tools::execute(&bot, &cli.args))
                    .map_err(|e| redact(&e.to_string()));
                let _ = cli.reply.send(result);
                Ok(false)
            }
            Request::Cli(cli) => {
                let result = self.cli(&cli).map_err(|e| redact(&format!("{e:#}")));
                let _ = cli.reply.send(result);
                Ok(true)
            }
            Request::Delegate(root, id, launch) => {
                let owner = launch.owner;
                if let Err(error) = self.delegate(&root, id, launch) {
                    self.relay(
                        owner,
                        jobs::Event::Failed(clean(&format!("{error:#}"), 500)),
                    )?;
                    return Err(error);
                }
                Ok(true)
            }
            Request::DelegateAnswer(reply) => {
                self.delegate_answer(reply)?;
                Ok(true)
            }
            Request::RunControl(attempts, control) => {
                self.run_control(&attempts, control)?;
                Ok(true)
            }
            Request::Prepared(job, result) => {
                self.prepared(job, result)?;
                Ok(true)
            }
            Request::Refresh => {
                self.ensure_projects()?;
                self.pump()?;
                Ok(true)
            }
            Request::Project {
                id,
                agent,
                profile,
                host,
            } => {
                self.project(id, Some((agent, profile, host)))?;
                Ok(true)
            }
            Request::Change(change) => {
                let creating = matches!(change, Change::Create { .. });
                let event = match self.apply(change) {
                    Ok(Receipt::Created(bot)) => Event::Created(Ok(bot)),
                    Ok(Receipt::Saved(id, doc, notice)) => Event::Saved(id, doc, notice),
                    Ok(Receipt::Notice(notice)) => Event::Notice(notice),
                    Err(error) if creating => {
                        Event::Created(Err(clean(&format!("{error:#}"), 500)))
                    }
                    Err(error) => return Err(error),
                };
                send(ui, event);
                Ok(true)
            }
            Request::Read(id, doc) => {
                let bot = self.bot(id)?;
                send(
                    ui,
                    Event::Document(id, doc, memory::read(bot.base()?, id, doc)?),
                );
                Ok(false)
            }
            Request::Job(id, event) => self.job_event(id, event),
            Request::Trigger(kind, data) => self.trigger(&kind, &data, now()),
        }
    }

    fn serve(&self, rx: mpsc::Receiver<Request>, ui: &Ui) -> Result<()> {
        let mut refresh = true;
        loop {
            if refresh {
                send(ui, Event::Snapshot(Box::new(self.snapshot()?)));
            }
            if ui.is_closed() {
                break;
            }
            // No periodic work without a clock-based trigger. Recheck the wall
            // clock after wake / time corrections while a timer is armed.
            let req = match self.deadline()? {
                None => match rx.recv() {
                    Ok(r) => Some(r),
                    Err(_) => break,
                },
                Some(next) => {
                    let wait = Duration::from_secs((next - now()).clamp(0, 60) as u64);
                    match rx.recv_timeout(wait) {
                        Ok(r) => Some(r),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            };
            refresh = self.advance(now(), false)?;
            if let Some(req) = req {
                match self.handle(req, ui) {
                    Ok(changed) => refresh |= changed,
                    Err(error) => {
                        send(ui, Event::Error(clean(&format!("{error:#}"), 500)));
                        refresh = true;
                    }
                }
            }
        }
        Ok(())
    }
}

fn send(ui: &Ui, event: Event) {
    let _ = ui.send_blocking(Update::Bots(event));
}

pub fn start(tx: Sender, ui: Ui) -> mpsc::Sender<Request> {
    let (send_req, rx) = mpsc::channel();
    thread::spawn(move || {
        let task = (|| -> Result<()> {
            let (desk, _lock) = Desk::open(tx)?;
            desk.serve(rx, &ui)
        })();
        if let Err(err) = task {
            let reason = if matches!(
                err.downcast_ref::<std::fs::TryLockError>(),
                Some(std::fs::TryLockError::WouldBlock)
            ) {
                "另一个 Stars 实例正在管理任务助手。请在该实例中操作，或退出后重新打开 Stars。"
                    .to_owned()
            } else {
                clean(&format!("助手服务已停止: {err:#}"), 400)
            };
            send(&ui, Event::Stopped(reason));
        }
    });
    send_req
}
