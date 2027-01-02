//! Capabilities are scoped to a persistent bot, not to its account or a job.
use super::{memory, skills};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

mod client;
mod commands;
mod config;
#[cfg(unix)]
mod links;
#[cfg(test)]
mod tests;
pub(crate) use commands::{REQUIRED, execute, request};

pub(crate) const GUIDANCE: &str = r#"Skill 和 MCP 仅供当前助手的各次会话使用。只在用户明确要求时添加，不修改项目、账号或其他助手的配置，不在对话或命令行填写凭据。
使用 "$STARS_CLI" bot mcp list 查看专属服务。添加 HTTP 服务用 "$STARS_CLI" bot mcp add 名称 --url 地址；添加本地服务用 "$STARS_CLI" bot mcp add 名称 -- 程序 参数。移除用 "$STARS_CLI" bot mcp remove 名称。
支持原生加载的 Agent 会在新会话读取配置。在当前会话可用 "$STARS_CLI" bot mcp tools 名称 查看工具，再将参数 JSON 通过标准输入传给 "$STARS_CLI" bot mcp call 名称 工具名。调用前核对权限。"#;

// Provide only names, never the commands, URLs or authentication options.
// The full list remains available to the bot via the scoped CLI.
pub(super) fn guidance(home: &Path, agent: &str) -> Result<String> {
    let names = config::Config::load(home, agent)?.names();
    let mut text = GUIDANCE.to_owned();
    if !names.is_empty() {
        text.push_str("\n本助手已配置的 MCP 服务（最多显示 32 项）\n");
        text.push_str(&names[..names.len().min(32)].join(", "));
    }
    Ok(text)
}

pub(crate) struct Runtime {
    pub home: PathBuf,
    pub access: String,
    pub mcp: Option<PathBuf>,
    pub coordinator: bool,
}

pub(crate) struct Inventory {
    pub skills: Vec<String>,
    pub servers: Vec<String>,
    pub skills_dir: PathBuf,
    pub mcp_dir: PathBuf,
}

fn check_home(home: &Path) -> Result<()> {
    ensure!(
        home.is_absolute() && home.is_dir() && home.canonicalize()? == home,
        "助手目录不可用"
    );
    Ok(())
}

pub(crate) fn inventory(home: &Path, agent: &str) -> Result<Inventory> {
    check_home(home)?;
    let skills_dir = skills::ensure_directory(home)?;
    let config = config::Config::load(home, agent)?;
    let mcp_dir = config.file.parent().context("助手目录不可用")?.to_owned();
    Ok(Inventory {
        skills: skills::names(home)?,
        servers: config.names(),
        skills_dir,
        mcp_dir,
    })
}

impl Runtime {
    pub(crate) fn prepare(
        db: &crate::store::Store,
        id: i64,
        agent: &str,
        profile: i64,
        profile_home: Option<&Path>,
    ) -> Result<Self> {
        ensure!(
            id > 0 && crate::agents::is_agent(agent) && (profile == 0) == profile_home.is_none(),
            "助手账号不可用"
        );
        let (workspace,project)=db.0.query_row(
            "SELECT b.workspace,p.id FROM bot_config b LEFT JOIN project p ON p.root=b.root WHERE b.id=?1 AND b.archived=0",
            [id],|row| Ok((row.get(0)?,row.get(1)?))
        )?;
        let base = memory::scope(
            &crate::store::Store::directory()?.join("workspaces"),
            workspace,
            project,
        );
        let home = memory::directory(&base, id);
        check_home(&home)?;
        skills::ensure_directory(&home)?;
        let file = config::config_file(&home, agent)?;
        let mcp = file.try_exists()?.then_some(file);
        #[cfg(unix)]
        {
            links::skills(&home, agent)?;
            links::login(&home, agent, profile_home)?;
        }
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("系统随机源不可用"))?;
        let access = format!("{:032x}", u128::from_be_bytes(bytes));
        Ok(Self {
            home,
            access,
            mcp,
            coordinator: project.is_some(),
        })
    }
}

// ACP expects lists of name/value pairs instead of environment/header maps.
impl Runtime {
    pub(crate) fn acp_servers(&self) -> Result<Vec<serde_json::Value>> {
        use serde_json::{Value, json};
        let config = config::Config::load(&self.home, "dsh")?;
        let pairs = |v: &Value| {
            v.as_object()
                .into_iter()
                .flatten()
                .filter(|(_, v)| v.is_string())
                .map(|(k, v)| json!({"name":k, "value":v}))
                .collect::<Vec<_>>()
        };
        let mut servers = Vec::new();
        for name in config.names() {
            let Ok(s) = config.server(&name) else {
                continue;
            };
            if let Some(url) = s["url"].as_str() {
                servers.push(
                    json!({"type":"http","name":name,"url":url,"headers":pairs(&s["headers"])}),
                );
            } else if let Some(command) = s["command"].as_str() {
                let args = s["args"].as_array().map(Vec::as_slice).unwrap_or_default();
                servers.push(
                    json!({"name":name,"command":command,"args":args,"env":pairs(&s["env"])}),
                );
            }
        }
        Ok(servers)
    }
}
