//! Session-scoped installs go through the bot actor. Tool invocations stay
//! inside the agent's own subprocess and never run in the desktop engine.
use super::{GUIDANCE, check_home, client, config::Config, skills};
use crate::bots::Bot;
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use std::{
    io::{IsTerminal, Read},
    path::PathBuf,
};

pub(crate) const REQUIRED: &str = "请在对应的助手会话中管理 Skill 与 MCP";

fn stdin(limit: usize) -> Result<String> {
    let mut content = String::new();
    let input = std::io::stdin();
    if !input.is_terminal() {
        input.take(limit as u64 + 1).read_to_string(&mut content)?;
    }
    ensure!(content.len() <= limit, "输入内容过长");
    Ok(content)
}

pub(crate) fn request(
    mut args: Vec<String>,
    send: impl FnOnce(Vec<String>) -> Result<String>,
) -> Result<String> {
    let proof = std::env::var("STARS_BOT_ACCESS").context(REQUIRED)?;
    ensure!(
        std::env::var_os("STARS_SESSION_ID").is_some()
            && std::env::var_os("STARS_CONTROL_SOCKET").is_some(),
        REQUIRED
    );
    let mut invoke = None;
    match args[1..]
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["skill", "install", _] => args.push(stdin(skills::MAX_SKILL_BYTES)?),
        ["mcp", "tools", name] => invoke = Some((name.to_string(), None)),
        ["mcp", "call", name, tool] => invoke = Some((name.to_string(), Some(tool.to_string()))),
        ["skill" | "mcp", "list"] | ["mcp", "add", ..] | ["mcp", "remove", _] => (),
        _ => bail!("{GUIDANCE}"),
    }
    // The per-launch proof is passed over the private socket, never in argv.
    args.insert(2, proof);
    let reply = send(args)?;
    let Some((name, tool)) = invoke else {
        return Ok(reply);
    };
    let (home, agent): (PathBuf, String) = serde_json::from_str(&reply)?;
    let entry = Config::load(&home, &agent)?.server(&name)?;
    let raw = if tool.is_some() {
        stdin(128 * 1024)?
    } else {
        String::new()
    };
    let input = if raw.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&raw).context("MCP 工具参数无效")?
    };
    client::invoke(&entry, tool.as_deref(), input)
}

pub(crate) fn execute(bot: &Bot, args: &[String]) -> Result<String> {
    check_home(&bot.home)?;
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["bot", "skill", "list"] => Ok(serde_json::to_string(&skills::names(&bot.home)?)?),
        ["bot", "skill", "install", name, content] => {
            skills::install(&bot.home, name, content)?;
            Ok(format!("Skill · {name}"))
        }
        ["bot", "mcp", "list"] => Ok(serde_json::to_string(
            &Config::load(&bot.home, &bot.agent)?.names(),
        )?),
        ["bot", "mcp", "add", name, options @ ..] => {
            Config::load(&bot.home, &bot.agent)?.change(name, Some(options))?;
            Ok(format!("MCP + {name}"))
        }
        ["bot", "mcp", "remove", name] => {
            Config::load(&bot.home, &bot.agent)?.change(name, None)?;
            Ok(format!("MCP − {name}"))
        }
        ["bot", "mcp", "tools", _] | ["bot", "mcp", "call", _, _] => {
            Ok(serde_json::to_string(&(&bot.home, &bot.agent))?)
        }
        _ => bail!("助手工具命令无效"),
    }
}
