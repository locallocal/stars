use super::{Control, Decision, Dispatch, Scheduler, Stage};
use crate::jobs;
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeSet;

fn require<'a>(cli: &'a jobs::Cli, flag: &str) -> Result<&'a str> {
    cli.flag(flag)
        .filter(|v| !v.is_empty())
        .with_context(|| format!("缺少 {flag}"))
}

// Reject typos before accepting any request, e.g. a missing --json value
// must not fall back to launching an automatic coordinator.
fn check_args(cmd: &str, args: &[String]) -> Result<()> {
    let flags: &[&str] = match cmd {
        "dispatch" => &[
            "--root",
            "--prompt",
            "--name",
            "--agent",
            "--profile",
            "--parallel",
            "--json",
        ],
        "status" | "pause" | "resume" | "cancel" => &["--run"],
        "gate" => &["--run", "--task", "--decision", "--message"],
        "retry" => &["--run", "--task"],
        "plan" => &["--run", "--json"],
        _ => bail!("未知的 run 子命令"),
    };
    let mut seen = BTreeSet::new();
    let positional = cmd != "dispatch" && args.first().is_some_and(|s| !s.starts_with('-'));
    if positional {
        seen.insert("--run");
    }
    for pair in args[usize::from(positional)..].chunks(2) {
        let flag = pair[0].as_str();
        ensure!(flags.contains(&flag), "不支持的参数 {flag}");
        ensure!(seen.insert(flag), "重复参数 {flag}");
        ensure!(
            pair.get(1)
                .is_some_and(|s| !s.is_empty() && !flags.contains(&s.as_str())),
            "缺少 {flag} 的值"
        );
    }
    ensure!(
        !(seen.contains("--name") && seen.contains("--prompt")),
        "请只用一个目标参数"
    );
    Ok(())
}

impl Scheduler {
    pub(super) fn cli(&self, c: &jobs::Cli) -> Result<(Option<i64>, String)> {
        let cmd = c
            .args
            .get(1)
            .context(
                "用法：stars run dispatch | plan | status | gate | retry | pause | resume | cancel",
            )?
            .as_str();
        check_args(cmd, &c.args[2..])?;
        let session = c.session;
        if session.is_some() {
            ensure!(
                matches!(cmd, "plan" | "status"),
                "Agent 仅可查询当前编排或提交规划 Agent 的任务计划，人工审批须在桌面端或独立 CLI 中操作"
            );
        }
        let id = c
            .flag("--run")
            .or_else(|| {
                c.args
                    .get(2)
                    .filter(|v| !v.starts_with('-'))
                    .map(String::as_str)
            })
            .map(str::parse::<i64>)
            .transpose()
            .context("编排编号须为整数")?;
        if cmd == "status" && id.is_none() && session.is_none() {
            let summary:Vec<_>=self.list(false)?.iter().map(|r|serde_json::json!({
                "id":r.id,"goal":r.goal,"mode":r.mode,"blocked":r.blocked(),"tasks":r.tasks.len(),
                "complete":r.tasks.iter().filter(|t|t.stage==Stage::Done).count()
            })).collect();
            return Ok((None, serde_json::to_string_pretty(&summary)?));
        }
        if cmd == "dispatch" {
            let id = self.dispatch_cli(c)?;
            return Ok((Some(id), serde_json::json!({"run":id}).to_string()));
        }
        let id = id.context("缺少 --run ID")?;
        let run = self.get(id)?;
        if let Some(sid) = session {
            let t = run
                .tasks
                .iter()
                .find(|t| t.session == Some(sid))
                .context("无权访问其他编排")?;
            ensure!(
                cmd == "status" || (t.coordinator() && t.stage == Stage::Running),
                "仅当前编排中正在运行的规划 Agent 可提交任务计划"
            );
        }
        if cmd == "status" {
            return Ok((None, serde_json::to_string_pretty(&run)?));
        }
        let command = parse_control(cmd, c)?;
        self.act(id, command)?;
        Ok((
            Some(id),
            serde_json::json!({"run":id,"accepted":cmd}).to_string(),
        ))
    }

    fn dispatch_cli(&self, c: &jobs::Cli) -> Result<i64> {
        let agent = c.flag("--agent").unwrap_or("codex");
        let plan = c.flag("--json").map(String::from);
        let goal = c
            .flag("--prompt")
            .or_else(|| c.flag("--name"))
            .or_else(|| plan.as_ref().map(|_| "任务图"))
            .context("缺少 --prompt 或 --json")?;
        self.create(Dispatch {
            root: c
                .flag("--root")
                .map_or_else(|| c.cwd.clone(), |p| c.cwd.join(p)),
            profile: c
                .flag("--profile")
                .map(str::parse)
                .transpose()?
                .unwrap_or_else(|| self.db.selected_profile()),
            agent: agent.to_owned(),
            goal: goal.to_owned(),
            plan,
            parallel: c
                .flag("--parallel")
                .unwrap_or("3")
                .parse()
                .context("并发数须为 1–5")?,
        })
    }

    pub(super) fn reply_cli(&self, c: jobs::Cli) -> Option<i64> {
        match self.cli(&c) {
            Ok((id, body)) => {
                let _ = c.reply.send(Ok(body));
                id
            }
            Err(err) => {
                let _ = c.reply.send(Err(super::safe(&err.to_string(), 1024)));
                None
            }
        }
    }
}

fn parse_control(cmd: &str, c: &jobs::Cli) -> Result<Control> {
    let msg = c.flag("--message").unwrap_or_default().to_owned();
    let command = match cmd {
        "plan" => Control::Plan(require(c, "--json")?.into()),
        "gate" => {
            let choice = match require(c, "--decision")? {
                "approve" => Decision::Approve,
                "reject" => Decision::Reject,
                "revise" => Decision::Revise,
                _ => bail!("--decision 可用 approve、reject 或 revise"),
            };
            Control::Decision(require(c, "--task")?.into(), choice, msg)
        }
        "retry" => Control::Retry(require(c, "--task")?.into()),
        "pause" => Control::Pause,
        "resume" => Control::Resume,
        "cancel" => Control::Cancel,
        _ => bail!("未知的 run 子命令"),
    };
    Ok(command)
}
