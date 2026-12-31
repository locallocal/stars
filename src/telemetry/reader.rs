//! Exclusive ownership and bounded, incremental reads of a native JSONL file.
use super::usage::Ledger;
use crate::session::Metrics;
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

// Active readers may share a working directory. Never bill a transcript to
// two sessions, even when their first poll happens on different threads.
static CLAIMS: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

pub(super) struct Transcript {
    pub(super) path: PathBuf,
    pub(super) id: String,
    file: File,
    partial: Vec<u8>,
    skipping: bool,
    pub(super) offset: u64,
}

impl Drop for Transcript {
    fn drop(&mut self) {
        CLAIMS.lock().unwrap().remove(&self.path);
    }
}

pub(super) const MAX_LINE: usize = 2 * 1024 * 1024;

pub(super) fn session_id(row: &Value) -> Option<&str> {
    row["sessionId"]
        .as_str()
        .or_else(|| row["session_id"].as_str())
        .or_else(|| match row["type"].as_str()? {
            "session_meta" => row["payload"]["id"].as_str(),
            "session" => row["id"].as_str(),
            _ => None,
        })
}

impl Transcript {
    pub(super) fn open(path: &Path) -> Option<File> {
        if !fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path).ok()?;
        file.metadata().ok()?.is_file().then_some(file)
    }

    pub(super) fn claim(path: &Path, id: &str, file: File) -> Option<Self> {
        let realpath = path.canonicalize().ok()?;
        if !CLAIMS.lock().unwrap().insert(realpath.clone()) {
            return None;
        }
        Some(Self {
            path: realpath,
            id: id.to_owned(),
            file,
            partial: Vec::new(),
            skipping: false,
            offset: 0,
        })
    }

    pub(super) fn read(
        &mut self,
        ledger: &mut Ledger,
        metrics: &mut Metrics,
    ) -> std::io::Result<()> {
        let metadata = self.file.metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let current = fs::symlink_metadata(&self.path)?;
            if current.dev() != metadata.dev() || current.ino() != metadata.ino() {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
        }
        let len = metadata.len();
        if len == self.offset {
            return Ok(());
        }
        if len < self.offset {
            // A compacted or truncated log must pass identity checks again.
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        self.file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::new((&self.file).take((MAX_LINE * 2) as u64));
        loop {
            let buf = reader.fill_buf()?;
            if buf.is_empty() {
                break;
            }
            let part = buf.split_inclusive(|&ch| ch == b'\n').next().unwrap();
            let consumed = part.len();
            let complete = part.ends_with(b"\n");
            self.skipping |= self.partial.len() + consumed > MAX_LINE;
            if !self.skipping {
                self.partial.extend_from_slice(part);
            }
            if complete {
                if !self.skipping
                    && let Ok(row) = serde_json::from_slice::<Value>(&self.partial)
                    && row["isSidechain"] != true
                    && session_id(&row).is_none_or(|id| id == self.id)
                {
                    ledger.apply(&row, metrics);
                }
                self.partial.clear();
                self.skipping = false;
            }
            self.offset += consumed as u64;
            reader.consume(consumed);
        }
        Ok(())
    }
}
