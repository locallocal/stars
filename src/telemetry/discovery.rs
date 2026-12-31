//! Match a process to its own native log. Files outside the profile and
//! journals belonging to a different working directory are never candidates.
use super::reader::{Transcript, session_id};
use chrono::{DateTime, Local, Utc};
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

type Candidate = (SystemTime, PathBuf, u64);
pub(super) enum Source {
    Dated(PathBuf),
    Folder(PathBuf),
    Kimi { home: PathBuf, offset: u64 },
}

// Kimi's wire log omits the working directory. Follow only new entries in
// the CLI's top-level index and never trust an arbitrary path from a row.
fn kimi_session(
    home: &Path,
    offset: &mut u64,
    cwd: &Path,
    expected: Option<&str>,
) -> Option<Transcript> {
    let mut index = Transcript::open(&home.join("session_index.jsonl"))?;
    let len = index.metadata().ok()?.len();
    if len <= *offset {
        *offset = len;
        return None;
    }
    index.seek(SeekFrom::Start(*offset)).ok()?;
    let mut reader = BufReader::new(index.take(64 * 1024));
    let mut buf = Vec::new();
    while reader.read_until(b'\n', &mut buf).ok()? > 0 {
        if !buf.ends_with(b"\n") {
            break;
        }
        let start = *offset;
        *offset += buf.len() as u64;
        let row = serde_json::from_slice::<Value>(&buf);
        buf.clear();
        let Ok(row) = row else {
            continue;
        };
        let (Some(id), Some(dir), Some(work)) = (
            row["sessionId"].as_str(),
            row["sessionDir"].as_str(),
            row["workDir"].as_str(),
        ) else {
            continue;
        };
        if Path::new(work) != cwd
            || row["deleted"] == true
            || id.is_empty()
            || id.len() > 256
            || expected.is_some_and(|wanted| wanted != id)
        {
            continue;
        }
        let base = home.join("sessions");
        let dir = home.join(dir);
        let Some(bucket) = dir.parent() else {
            continue;
        };
        let label = bucket
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if bucket.parent() != Some(base.as_path())
            || dir.file_name().and_then(|s| s.to_str()) != Some(id)
            || !(label.starts_with("wd_") || label.starts_with("wm_"))
        {
            continue;
        }
        let wire = dir.join("agents/main/wire.jsonl");
        let relative = wire.strip_prefix(home).ok()?;
        let mut check = home.to_path_buf();
        if relative.components().any(|part| {
            check.push(part);
            check.is_symlink()
        }) {
            continue;
        }
        if !wire.exists() {
            *offset = start;
            return None;
        }
        let Some(file) = Transcript::open(&wire) else {
            continue;
        };
        if let Some(log) = Transcript::claim(&wire, id, file) {
            *offset = start;
            return Some(log);
        }
    }
    None
}

fn confined(root: &Path, path: &Path) -> bool {
    let Ok(tail) = path.strip_prefix(root) else {
        return false;
    };
    let mut current = root.to_path_buf();
    root.is_absolute()
        && !root.is_symlink()
        && tail.components().all(|part| {
            current.push(part);
            matches!(part, std::path::Component::Normal(_)) && !current.is_symlink()
        })
}

fn source(agent: &str, cwd: &Path, profile: Option<&Path>) -> Option<Source> {
    let base = |key: &str, fallback: &str| {
        if let Some(root) = profile {
            let dir = root.join(fallback);
            return confined(root, &dir).then_some(dir);
        }
        env::var_os(key)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|root| root.join(fallback)))
    };
    let path = cwd.to_string_lossy();
    let agent = agent.to_ascii_lowercase();
    let override_var = format!(
        "STARS_{}_LOG_DIR",
        agent.to_ascii_uppercase().replace('-', "_")
    );
    if profile.is_none()
        && let Some(dir) = env::var_os(override_var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    {
        return Some(Source::Folder(dir));
    }
    match agent.as_str() {
        "codex" => Some(Source::Dated(
            base("CODEX_HOME", ".codex")?.join("sessions"),
        )),
        "kimi" => {
            let home = base("KIMI_CODE_HOME", ".kimi-code")?;
            let offset = fs::symlink_metadata(home.join("session_index.jsonl"))
                .map(|meta| meta.len())
                .unwrap_or_default();
            Some(Source::Kimi { home, offset })
        }
        "claude" | "claude-code" => {
            let encoded = path.replace(|ch: char| !ch.is_ascii_alphanumeric(), "-");
            Some(Source::Folder(
                base("CLAUDE_CONFIG_DIR", ".claude")?
                    .join("projects")
                    .join(encoded),
            ))
        }
        "pi" => {
            let encoded = path
                .trim_start_matches(['/', '\\'])
                .replace(['/', '\\', ':'], "-");
            Some(Source::Folder(
                base("PI_CODING_AGENT_DIR", ".pi/agent")?
                    .join("sessions")
                    .join(format!("--{encoded}--")),
            ))
        }
        _ => None,
    }
}

pub(super) struct Discovery {
    pub(super) source: Option<Source>,
    profile: Option<PathBuf>,
    cwd: PathBuf,
    pub(super) started: SystemTime,
    pub(super) expected: Option<String>,
    bound_path: Option<PathBuf>,
    dir_times: HashMap<PathBuf, SystemTime>,
    inspected: HashMap<PathBuf, u64>,
}

impl Discovery {
    pub(super) fn new(agent: Option<&str>, cwd: &Path, home: Option<&Path>) -> Self {
        Self {
            source: agent.and_then(|id| source(id, cwd, home)),
            profile: home.map(Path::to_path_buf),
            cwd: cwd.to_owned(),
            started: SystemTime::now(),
            expected: None,
            bound_path: None,
            dir_times: HashMap::new(),
            inspected: HashMap::new(),
        }
    }

    pub(super) fn bind(&mut self) {
        self.inspected.clear();
    }

    pub(super) fn retry(&mut self, log: &Transcript) {
        self.expected = Some(log.id.clone());
        self.bound_path = Some(log.path.clone());
        self.dir_times.clear();
    }

    pub(super) fn discover(&mut self) -> Option<Transcript> {
        let mut folders = match self.source.as_mut()? {
            Source::Kimi { home, offset } => {
                if self
                    .profile
                    .as_deref()
                    .is_some_and(|root| !confined(root, home))
                {
                    return None;
                }
                return kimi_session(home, offset, &self.cwd, self.expected.as_deref());
            }
            Source::Folder(dir) => vec![dir.clone()],
            Source::Dated(dir) => {
                let mut dates = Vec::new();
                for stamp in [self.started, SystemTime::now()] {
                    let utc = DateTime::<Utc>::from(stamp);
                    dates.push(dir.join(utc.format("%Y/%m/%d").to_string()));
                    dates.push(dir.join(utc.with_timezone(&Local).format("%Y/%m/%d").to_string()));
                }
                dates
            }
        };
        folders.sort();
        folders.dedup();
        let candidates = self.candidates(folders);
        self.claim_candidate(candidates)
    }

    fn candidates(&mut self, folders: Vec<PathBuf>) -> Vec<Candidate> {
        let mut candidates = Vec::new();
        for dir in folders {
            if dir.is_symlink()
                || self
                    .profile
                    .as_deref()
                    .is_some_and(|root| !confined(root, &dir))
            {
                continue;
            }
            // Most polls before the first prompt only need to stat a known
            // project/day directory. Retry incomplete headers on file growth.
            if let Ok(time) = fs::metadata(&dir).and_then(|meta| meta.modified())
                && self.dir_times.insert(dir.clone(), time) == Some(time)
                && !self
                    .inspected
                    .iter()
                    .any(|(path, n)| path.parent() == Some(dir.as_path()) && *n != u64::MAX)
            {
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "jsonl") {
                    continue;
                }
                if let Some(bound) = &self.bound_path
                    && path.file_name() != bound.file_name()
                {
                    continue;
                }
                if matches!(&self.source, Some(Source::Dated(_)))
                    && !entry.file_name().to_string_lossy().starts_with("rollout-")
                {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let Ok(created) = meta.created().or_else(|_| meta.modified()) else {
                    continue;
                };
                if self.expected.is_none() && created < self.started {
                    continue;
                }
                if meta.len() == 0 {
                    self.inspected.insert(path, 0);
                    continue;
                }
                if self
                    .inspected
                    .get(&path)
                    .is_some_and(|n| *n == meta.len() || *n == u64::MAX)
                {
                    continue;
                }
                candidates.push((created, path, meta.len()));
            }
        }
        candidates.sort_unstable();
        candidates
    }

    fn claim_candidate(&mut self, candidates: Vec<Candidate>) -> Option<Transcript> {
        // No recursion or historical replay. Limit each discovery attempt to
        // 8 * 512 KiB even when malformed files share the same directory.
        const HEADER: u64 = 512 * 1024;
        if candidates.len() > 8 {
            self.dir_times.clear();
        }
        for (_, path, size) in candidates.into_iter().take(8) {
            self.inspected
                .insert(path.clone(), if size < HEADER { size } else { u64::MAX });
            let Some(file) = Transcript::open(&path) else {
                continue;
            };
            let mut reader = BufReader::new((&file).take(HEADER));
            let mut buf = Vec::new();
            while reader.read_until(b'\n', &mut buf).unwrap_or_default() > 0 {
                if !buf.ends_with(b"\n") {
                    break;
                }
                let row = serde_json::from_slice::<Value>(&buf);
                buf.clear();
                let Ok(row) = row else { continue };
                let Some(id) = session_id(&row) else { continue };
                let Some(cwd) = row["cwd"]
                    .as_str()
                    .or_else(|| row["payload"]["cwd"].as_str())
                else {
                    continue;
                };
                self.inspected.insert(path.clone(), u64::MAX);
                if id.is_empty()
                    || id.len() > 256
                    || self
                        .expected
                        .as_ref()
                        .is_some_and(|matching| id != matching)
                    || row["isSidechain"] == true
                    || row["payload"]["source"].get("subagent").is_some()
                    || Path::new(cwd) != self.cwd
                {
                    break;
                }
                drop(reader);
                if let Some(log) = Transcript::claim(&path, id, file) {
                    return Some(log);
                } else {
                    // The other process may still be creating this session's
                    // file within the same filesystem clock tick.
                    self.dir_times.clear();
                    break;
                }
            }
        }
        None
    }
}
