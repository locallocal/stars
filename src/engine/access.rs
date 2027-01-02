//! Keep control decisions serialized with PTY lifecycle changes.
use super::Core;
use crate::{
    agents::is_agent,
    jobs::{self, Owner},
    redaction::redact,
    remote::{self, Info, Mobile, Mutation},
    session::Message,
};
#[cfg(unix)]
use crate::{session::Link, vt::Frame};
use anyhow::{Context, Result, ensure};

impl Core {
    pub(super) fn companion(&mut self, req: Mobile) {
        match req {
            Mobile::Snapshot(tx) => {
                let roots = self.db.roots().unwrap_or_default();
                let rows = self
                    .live
                    .iter()
                    .filter(|(_, l)| !l.remote && roots.contains(&l.root))
                    .map(|(&id, l)| {
                        let metrics = l.stats.snapshot();
                        let summary = if !l.worker.summary.is_empty() {
                            l.worker.summary.clone()
                        } else {
                            l.messages
                                .iter()
                                .rev()
                                .find(|m| m.role == "assistant")
                                .map(|m| remote::summary(&m.text))
                                .unwrap_or_default()
                        };
                        Info {
                            id,
                            run: l.run,
                            status: if l.worker.done() {
                                "空闲".into()
                            } else {
                                metrics.status.clone()
                            },
                            approval: l.worker.approval() && l.approval().is_none(),
                            waiting: l.worker.waiting() || metrics.status == "等待输入",
                            summary,
                        }
                    })
                    .collect();
                let _ = tx.send(rows);
            }
            Mobile::Action(req, tx) => {
                let result = self.mobile_action(req);
                let _ = tx.send(result.map_err(|e| redact(&format!("{e:#}"))));
            }
        }
    }
    fn mobile_action(&mut self, req: Mutation) -> Result<()> {
        let (id, text, decision) = match req {
            Mutation::Profile(n) => {
                self.db.select_profile(n)?;
                return self.profiles();
            }
            Mutation::Reply(n, s) => (n, s, false),
            Mutation::Decision(job, yes, body) => {
                let (&id, l) = self
                    .live
                    .iter()
                    .find(|(_, l)| l.owner == Some(Owner::Bot(job)))
                    .context("该任务已结束")?;
                ensure!(l.worker.approval(), "请在原生终端完成安全确认");
                let decision = if yes {
                    "已批准本次请求。"
                } else {
                    "已拒绝本次请求，请停止此操作。"
                };
                (id, format!("{decision}{body}"), true)
            }
        };
        let live = self.live.get(&id).context("会话已结束")?;
        ensure!(
            self.db.contains_project(&live.root)?,
            "会话不属于当前工作区"
        );
        ensure!(!live.remote && is_agent(&live.agent), "仅可回复本机 Agent");
        ensure!(live.approval().is_none(), "请在原生终端核对安全提示");
        if !decision {
            ensure!(
                !live.worker.approval()
                    && !(live.worker.waiting() && matches!(live.owner, Some(Owner::Bot(_)))),
                "请使用待办请求卡片回复"
            );
            ensure!(
                !matches!(live.owner, Some(Owner::Run(_))),
                "请在对应的审批卡片中回复"
            );
        }
        let owner = live.owner;
        self.deliver(id, text, None)?;
        if decision && let Some(owner) = owner {
            self.services.event(
                owner,
                jobs::Event::Message(Message {
                    role: "system".into(),
                    title: "approval_resolved".into(),
                    ..Default::default()
                }),
            );
        }
        Ok(())
    }
}

#[cfg(unix)]
use crate::cli::attach::{Connection, Request, Target};
#[cfg(unix)]
impl Core {
    pub(super) fn attach(&mut self, r: Request) {
        let result = match r {
            Request::Join(target, tx) => {
                let _ = tx.send(self.join(target).map_err(|e| redact(&format!("{e:#}"))));
                Ok(())
            }
            Request::Size(id, g, c, r) if self.live.get(&id).is_some_and(|l| l.generation == g) => {
                self.resize(id, c.clamp(10, 600), r.clamp(2, 300))
            }
            Request::Input(id, g, b) => self
                .live
                .get(&id)
                .filter(|l| l.generation == g && l.initial.is_none())
                .map_or(Ok(()), |l| l.pty.write(&b)),
            _ => Ok(()),
        };
        if let Err(e) = result {
            self.error(e.to_string());
        }
    }
    fn join(&mut self, target: Target) -> Result<Connection> {
        ensure!(self.mobile.mode.headless(), "请连接运行 starsd 的数据目录");
        let id = match target {
            Target::Id(n) => n,
            Target::New { root, agent, alias } => {
                if let Some((&id, l)) = self
                    .live
                    .iter()
                    .find(|(_, l)| alias.is_some() && l.alias == alias)
                {
                    ensure!(
                        l.root == root && l.agent == agent,
                        "同名会话已绑定其他项目或 Agent"
                    );
                    id
                } else {
                    let id = self.launch_plain(
                        root,
                        agent,
                        Link {
                            profile: self.db.selected_profile(),
                            ..Default::default()
                        },
                    )?;
                    self.live.get_mut(&id).context("会话已结束")?.alias = alias;
                    id
                }
            }
        };
        let l = self
            .live
            .get_mut(&id)
            .context("找不到活动会话，请运行 stars status")?;
        ensure!(!l.remote, "不能嵌套接管另一台宿主机");
        l.clients.retain(|c| !c.is_closed());
        ensure!(l.clients.len() < 8, "会话的连接已满");
        let (tx, stream) = async_channel::bounded(64);
        let frame = l.vt.frame()?;
        let screen = paint(frame);
        l.clients.push(tx);
        Ok(Connection {
            id,
            generation: l.generation,
            screen,
            stream,
        })
    }
}
#[cfg(unix)]
fn paint(frame: Frame) -> Vec<u8> {
    use std::fmt::Write;
    let mut out = String::new();
    if frame.alternate {
        out.push_str("\x1b[?1049h")
    }
    if frame.mouse {
        out.push_str("\x1b[?1000h\x1b[?1006h")
    }
    out.push_str("\x1b[0m\x1b[2J\x1b[H");
    for (n, row) in frame.rows.into_iter().enumerate() {
        for s in row.spans {
            let (f, b) = (s.fg, s.bg);
            let _ = write!(
                out,
                "\x1b[{};{}H\x1b[0;38;2;{};{};{};48;2;{};{};{}m",
                n + 1,
                s.x + 1,
                f >> 16,
                (f >> 8) & 255,
                f & 255,
                b >> 16,
                (b >> 8) & 255,
                b & 255
            );
            if s.bold {
                out.push_str("\x1b[1m")
            }
            if s.italic {
                out.push_str("\x1b[3m")
            }
            if s.underline {
                out.push_str("\x1b[4m")
            }
            out.push_str(&s.text);
        }
    }
    out.push_str("\x1b[0m");
    if let Some((x, y)) = frame.cursor {
        let _ = write!(out, "\x1b[?25h\x1b[{};{}H", y + 1, x + 1);
    } else {
        out.push_str("\x1b[?25l")
    }
    out.into_bytes()
}
