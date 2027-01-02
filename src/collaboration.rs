//! Handoff packages are local, editable text. Never send a prompt merely
//! because a CLI wrote to its event stream or a WebView picked an element.
use crate::{projects::Snapshot, redaction::redact, session::Message, session::Session};
use std::path::PathBuf;

pub fn package(
    source: &Session,
    root: &Snapshot,
    records: &[Message],
    kind: &str,
    notes: &[crate::notes::Note],
) -> String {
    let changes = root
        .changes
        .iter()
        .take(80)
        .map(|c| format!("{} {} (+{} -{})", c.status, c.path, c.added, c.deleted))
        .collect::<Vec<_>>()
        .join("\n");
    let unresolved = notes
        .iter()
        .filter(|n| !n.resolved)
        .take(15)
        .map(|n| format!("{}:{} {}", n.path, n.anchor.line, n.body))
        .collect::<Vec<_>>()
        .join("\n");
    let last = |role: &str| {
        records
            .iter()
            .rev()
            .find(|m| m.role == role)
            .map(|m| m.text.chars().take(3000).collect::<String>())
            .unwrap_or_else(|| "暂无记录".into())
    };
    let goal = last("user");
    let mut prompt = format!(
        "【Stars · 来源 #{} / {} · {}】\n当前任务\n{goal}\n\n工作区变更（{} 项）\n{}\n",
        source.id,
        source.agent,
        root.branch,
        root.changes.len(),
        if changes.is_empty() {
            "未发现未提交变更"
        } else {
            &changes
        }
    );
    if kind == "review" {
        prompt.push_str("\n请独立审查当前目录的改动。只读分析，不修改文件，不提交。检查正确性、并发、权限和回归。请按严重性给出文件与行号、证据、影响和建议修复，最后列出待验证项。");
    } else {
        prompt.push_str(&format!("\n上一阶段结论\n{}\n\n待验证项\n请重新检查上述变更、运行相关测试，并列出尚未验证的假设。\n未决风险与批注\n{}\n",last("assistant"),if unresolved.is_empty(){"无已记录批注，请独立复核。"}else{&unresolved}));
        prompt.push_str(if kind == "fork" {
            "这是独立分叉。请保留已有工作，探索另一种实现方案。"
        } else {
            "请从此处继续处理任务。"
        });
    }
    redact(&prompt).chars().take(16500).collect()
}

#[cfg(unix)]
pub struct Inbox {
    dir: tempfile::TempDir,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
#[cfg(unix)]
impl Inbox {
    pub fn open(
        on_message: impl Fn(Option<i64>, Message) + Send + 'static,
    ) -> anyhow::Result<Self> {
        use std::{
            os::unix::{fs::PermissionsExt, net::UnixDatagram},
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
            },
        };
        let dir = tempfile::Builder::new()
            .prefix("stars-")
            .tempdir_in("/tmp")?;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
        let sock = UnixDatagram::bind(dir.path().join("events"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 32769];
            while let Ok(n) = sock.recv(&mut buf) {
                if signal.load(Ordering::Acquire) {
                    break;
                }
                if n == buf.len() {
                    continue;
                }
                if let Some((turn, m)) = hook(&buf[..n]) {
                    on_message(turn, m)
                }
            }
        });
        Ok(Self { dir, stop })
    }
    pub fn path(&self) -> PathBuf {
        self.dir.path().join("events")
    }
}
#[cfg(unix)]
impl Drop for Inbox {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Ok(s) = std::os::unix::net::UnixDatagram::unbound() {
            let _ = s.set_nonblocking(true);
            let _ = s.send_to(&[0], self.path());
        }
    }
}
#[cfg(windows)]
pub struct Inbox(crate::cli::windows::Listener);
#[cfg(windows)]
impl Inbox {
    pub fn open(
        on_message: impl Fn(Option<i64>, Message) + Send + 'static,
    ) -> anyhow::Result<Self> {
        Ok(Self(crate::cli::windows::inbox(move |bytes| {
            let (turn, event) = hook(bytes).ok_or_else(|| anyhow::anyhow!("不支持的会话事件"))?;
            on_message(turn, event);
            Ok(String::new())
        })?))
    }
    pub fn path(&self) -> PathBuf {
        self.0.path.clone()
    }
}

fn hook(bytes: &[u8]) -> Option<(Option<i64>, Message)> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let role = match v["type"].as_str()? {
        "tool" | "tool_start" | "tool_result" => "tool",
        "approval" => "approval",
        "diff" => "diff",
        "status" | "worker_done" | "heartbeat" | "question" | "waiting_user" => "system",
        _ => return None,
    };
    let clean = |s: &str| {
        redact(s)
            .chars()
            .filter(|&c| !c.is_control() || c == '\n')
            .take(8192)
            .collect::<String>()
    };
    let msg = Message {
        role: role.into(),
        title: clean(match v["type"].as_str()? {
            k @ ("heartbeat" | "question" | "worker_done" | "waiting_user" | "approval") => k,
            _ => v["title"]
                .as_str()
                .filter(|t| {
                    !matches!(
                        *t,
                        "worker_done" | "heartbeat" | "question" | "waiting_user" | "approval"
                    )
                })
                .unwrap_or("Hook"),
        })
        .chars()
        .take(100)
        .collect(),
        text: clean(v["text"].as_str()?),
        elapsed_ms: v["elapsed_ms"].as_u64(),
        failed: crate::transcript::failed(&v),
        ..Default::default()
    };
    Some((v["turn"].as_i64(), msg))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn private_events_are_redacted_and_never_accept_commands() -> anyhow::Result<()> {
        assert!(hook(br#"{"type":"input","text":"run"}"#).is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        let inbox = Inbox::open(move |_, e| {
            let _ = tx.send(e);
        })?;
        let socket = std::os::unix::net::UnixDatagram::unbound()?;
        let path = inbox.path();
        socket.send_to(
            br#"{"type":"tool","title":"read","text":"token=abcdefghijk"}"#,
            &path,
        )?;
        let msg = rx.recv_timeout(std::time::Duration::from_secs(1))?;
        assert!(!msg.text.contains("abcdefghijk"));
        drop(inbox);
        assert!(!path.exists());
        Ok(())
    }
}
