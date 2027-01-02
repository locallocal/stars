//! A CLI request has one reply channel. A service or screenshot callback
//! may own the eventual reply.
use super::{Command, Core, Update};
use crate::{bots, jobs::Cli, redaction::redact, remote};
use anyhow::{Context, Result, bail, ensure};

impl Core {
    pub(super) fn dispatch_cli(&mut self, c: Cli) {
        let reply = c.reply.clone();
        if let Err(e) = self.cli(c) {
            let _ = reply.send(Err(redact(&format!("{e:#}"))));
        }
    }

    fn cli(&mut self, mut c: Cli) -> Result<()> {
        let action = c.args.get(1).map(String::as_str);
        if let Some(id) = c.session {
            ensure!(self.live.contains_key(&id), "来源会话不可用");
        }
        match c.args.first().map(String::as_str) {
            Some("remote" | "pair" | "devices" | "revoke" | "daemon") => {
                let result = self.remote_cli(&c)?;
                let _ = c.reply.send(Ok(result));
            }
            Some("bot") if matches!(action, Some("skill" | "mcp")) => {
                use bots::tools::REQUIRED;
                use subtle::ConstantTimeEq;
                let id = c.session.context(REQUIRED)?;
                let access = self.live[&id].bot_access.as_ref().context(REQUIRED)?;
                let proof = c.args.get(2).context(REQUIRED)?;
                ensure!(
                    bool::from(proof.as_bytes().ct_eq(access.as_bytes())),
                    REQUIRED
                );
                c.args.remove(2);
                let bot = self.db.session_bot_id(id)?;
                self.services
                    .bots
                    .send(bots::Request::Tools(bot, c))
                    .map_err(|_| anyhow::anyhow!("助手服务不可用"))?;
            }
            Some("bot" | "schedule") => {
                ensure!(c.session.is_none(), "请在工作台或独立终端管理自动化");
                self.services
                    .bots
                    .send(bots::Request::Cli(c))
                    .map_err(|_| anyhow::anyhow!("助手服务不可用"))?;
            }
            Some("trigger") => {
                ensure!(c.session.is_none(), "请在独立终端触发");
                let kind = action.context("需要触发器名称")?;
                ensure!(
                    bots::schedule::TRIGGERS
                        .iter()
                        .any(|(name, _)| *name == kind),
                    "未知触发器"
                );
                self.services
                    .bots
                    .send(bots::Request::Trigger(
                        kind.into(),
                        bots::clean(&c.args[2..].join(" "), 2048),
                    ))
                    .map_err(|_| anyhow::anyhow!("助手服务不可用"))?;
                let _ = c.reply.send(Ok("事件已入队".into()));
            }
            Some("preview") if action == Some("open") => self.preview_cli(c)?,
            Some("status") => {
                let _ = c.reply.send(Ok(self.status()));
            }
            _ => bail!("未知命令，请执行 stars --help"),
        }
        Ok(())
    }

    fn remote_cli(&mut self, c: &Cli) -> Result<String> {
        ensure!(c.session.is_none(), "请在独立终端管理远程访问服务");
        if c.args.first().is_some_and(|s| s == "daemon")
            && c.args.get(1).is_some_and(|s| s == "stop")
        {
            ensure!(self.mobile.mode.headless(), "当前实例为桌面端");
            ensure!(
                self.live.is_empty() || c.flag("--confirm") == Some("stop"),
                "仍有运行中的会话，确认结束全部进程请加 --confirm stop"
            );
            self.tx
                .try_send(Command::Close(None))
                .map_err(|_| anyhow::anyhow!("引擎繁忙"))?;
            return Ok("starsd 正在退出".into());
        }
        self.mobile.run(remote::Request::parse(&c.args)?, &self.db)
    }

    fn preview_cli(&mut self, c: Cli) -> Result<()> {
        ensure!(!self.mobile.mode.headless(), "无头服务未启用桌面预览");
        let target = c.args.get(2).context("缺少预览地址")?;
        let shot = c.args.iter().any(|s| s == "--screenshot");
        ensure!(
            c.session.is_none_or(|id| self.live[&id].root == c.cwd),
            "请选择当前项目目录"
        );
        let ui = self.ui.clone();
        let path = c.cwd.clone();
        self.host.open_for_cli(
            &c.cwd,
            target,
            move |draft| {
                let _ = ui.send_blocking(Update::Picked(path.clone(), draft));
            },
            shot.then(|| c.reply.clone()),
        )?;
        self.host_root = Some(c.cwd.clone());
        if !shot {
            let _ = c.reply.send(Ok("预览已打开".into()));
        }
        Ok(())
    }

    fn status(&self) -> String {
        let mut rows = self
            .live
            .iter()
            .map(|(id, l)| {
                format!(
                    "#{id}  {}  PID {}  {}",
                    l.agent,
                    l.pty.pid(),
                    l.root.display()
                )
            })
            .collect::<Vec<_>>();
        rows.sort();
        format!(
            "Stars {} · {} running\n{}",
            env!("CARGO_PKG_VERSION"),
            rows.len(),
            rows.join("\n")
        )
    }
}
