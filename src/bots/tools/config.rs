//! Edit only the selected bot's MCP table. Config files also used directly by
//! a CLI keep their unrelated keys, including Codex's TOML comments.
use super::{check_home, memory};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, Item, Table, TableLike};

const LIMIT: usize = 1024 * 1024;
const INVALID: &str = "助手 MCP 配置无效，请检查配置文件";
const UNSAFE: &str = "助手配置目录或文件不安全";
const MISSING: &str = "当前助手没有该 MCP 服务";

pub(super) fn folder(home: &Path, relative: &str) -> Result<PathBuf> {
    let mut path = home.to_owned();
    for component in relative.split('/') {
        ensure!(
            !component.is_empty() && component != ".." && component != ".",
            UNSAFE
        );
        path.push(component);
        memory::private_dir(&path)?;
        ensure!(path.canonicalize()? == path, UNSAFE);
    }
    Ok(path)
}

pub(super) fn config_file(home: &Path, agent: &str) -> Result<PathBuf> {
    check_home(home)?;
    let (dir, name) = match agent {
        "codex" => (".codex", "config.toml"),
        "kimi" => (".kimi", "mcp.json"),
        "cursor-agent" => (".cursor", "mcp.json"),
        "qwen" => (".qwen", "settings.json"),
        "opencode" => (".config/opencode", "opencode.json"),
        _ => ("mcp", "servers.json"),
    };
    let file = folder(home, dir)?.join(name);
    match file.symlink_metadata() {
        Ok(meta) => {
            ensure!(meta.is_file(), UNSAFE);
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                ensure!(meta.nlink() == 1, UNSAFE);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(file)
}

fn read(file: &Path) -> Result<Option<String>> {
    if !file.try_exists()? {
        return Ok(None);
    }
    let mut raw = String::new();
    memory::open_document(file)?
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut raw)
        .context(INVALID)?;
    ensure!(raw.len() <= LIMIT, INVALID);
    Ok(Some(raw))
}

enum Data {
    Codex(DocumentMut),
    Json(Value),
}
pub(super) struct Config {
    pub file: PathBuf,
    agent: String,
    original: Option<String>,
    data: Data,
}

fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && name != "."
        && name != ".."
        && !crate::redaction::sensitive(name)
}

impl Config {
    pub fn load(home: &Path, agent: &str) -> Result<Self> {
        let file = config_file(home, agent)?;
        let original = read(&file)?;
        let data = if agent == "codex" {
            let mut doc = original
                .as_deref()
                .unwrap_or("")
                .parse::<DocumentMut>()
                .map_err(|_| anyhow::anyhow!(INVALID))?;
            doc.entry("mcp_servers")
                .or_insert(Item::Table(Table::new()))
                .as_table_like()
                .context(INVALID)?;
            Data::Codex(doc)
        } else {
            let mut doc: Value = serde_json::from_str(original.as_deref().unwrap_or("{}"))
                .map_err(|_| anyhow::anyhow!(INVALID))?;
            let key = if agent == "opencode" {
                "mcp"
            } else {
                "mcpServers"
            };
            doc.as_object_mut()
                .context(INVALID)?
                .entry(key)
                .or_insert_with(|| json!({}))
                .as_object()
                .context(INVALID)?;
            Data::Json(doc)
        };
        Ok(Self {
            file,
            agent: agent.to_owned(),
            original,
            data,
        })
    }

    fn key(&self) -> &'static str {
        if self.agent == "opencode" {
            "mcp"
        } else {
            "mcpServers"
        }
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = match &self.data {
            Data::Codex(d) => d["mcp_servers"]
                .as_table_like()
                .into_iter()
                .flat_map(|t| t.iter())
                .filter(|(k, v)| valid_name(k) && v.is_table_like())
                .map(|(k, _)| k.to_owned())
                .collect(),
            Data::Json(d) => d[self.key()]
                .as_object()
                .into_iter()
                .flat_map(|m| m.iter())
                .filter(|(k, v)| valid_name(k) && v.is_object())
                .map(|(k, _)| k.to_owned())
                .collect(),
        };
        names.sort_unstable();
        names
    }

    // Resolve an entry for the calling CLI or the bot's native ACP handshake.
    // Never send transport parameters or credentials to the UI or jobs table.
    pub fn server(&self, name: &str) -> Result<Value> {
        ensure!(valid_name(name), MISSING);
        let mut server = match &self.data {
            Data::Codex(d) => {
                let entry = d["mcp_servers"]
                    .get(name)
                    .and_then(Item::as_table_like)
                    .context(MISSING)?;
                ensure!(
                    entry.get("enabled").and_then(Item::as_bool) != Some(false),
                    MISSING
                );
                codex_server(entry)?
            }
            Data::Json(d) => d[self.key()]
                .get(name)
                .filter(|v| v.is_object())
                .context(MISSING)?
                .clone(),
        };
        ensure!(
            server["enabled"] != false && server["disabled"] != true,
            MISSING
        );
        if self.agent == "qwen" && server["httpUrl"].is_string() {
            server["url"] = server["httpUrl"].take();
        }
        if self.agent == "opencode" && server["command"].is_array() {
            let args = server["command"].take();
            let (bin, args) = args
                .as_array()
                .and_then(|a| a.split_first())
                .context(INVALID)?;
            server["command"] = bin.clone();
            server["args"] = json!(args);
            if server["environment"].is_object() {
                server["env"] = server["environment"].take();
            }
        }
        Ok(server)
    }

    pub fn change(mut self, name: &str, add: Option<&[&str]>) -> Result<()> {
        ensure!(valid_name(name), "MCP 服务名称无效");
        let service = add.map(parse).transpose()?;
        let key = self.key();
        let duplicate = "当前助手已有同名 MCP 服务";
        let bytes = match &mut self.data {
            Data::Codex(d) => {
                let table = d["mcp_servers"].as_table_like_mut().context(INVALID)?;
                if let Some(entry) = service {
                    ensure!(!table.contains_key(name), duplicate);
                    let mut server = Table::new();
                    if let Some(url) = entry["url"].as_str() {
                        server["url"] = toml_edit::value(url);
                    } else {
                        server["command"] =
                            toml_edit::value(entry["command"].as_str().context(INVALID)?);
                        let args: toml_edit::Array = entry["args"]
                            .as_array()
                            .context(INVALID)?
                            .iter()
                            .filter_map(Value::as_str)
                            .collect();
                        server["args"] = toml_edit::value(args);
                    }
                    table.insert(name, Item::Table(server));
                } else {
                    table.remove(name).context(MISSING)?;
                }
                d.to_string().into_bytes()
            }
            Data::Json(d) => {
                let table = d[key].as_object_mut().context(INVALID)?;
                if let Some(mut entry) = service {
                    ensure!(!table.contains_key(name), duplicate);
                    match self.agent.as_str() {
                        "opencode" if entry["url"].is_string() => entry["type"] = json!("remote"),
                        "opencode" => {
                            let mut command = vec![entry["command"].clone()];
                            command
                                .extend(entry["args"].as_array().context(INVALID)?.iter().cloned());
                            entry = json!({"type":"local","command":command});
                        }
                        "qwen" if entry["url"].is_string() => {
                            entry = json!({"httpUrl":entry["url"]})
                        }
                        "claude" => {
                            entry["type"] = json!(if entry["url"].is_string() {
                                "http"
                            } else {
                                "stdio"
                            })
                        }
                        _ => (),
                    }
                    table.insert(name.to_string(), entry);
                } else {
                    table.remove(name).context(MISSING)?;
                }
                serde_json::to_vec_pretty(d)?
            }
        };
        ensure!(bytes.len() <= LIMIT, INVALID);
        let mut tmp = tempfile::NamedTempFile::new_in(self.file.parent().context(UNSAFE)?)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        ensure!(
            read(&self.file)? == self.original,
            "助手 MCP 配置已变更，请刷新后重试"
        );
        if self.original.is_some() {
            tmp.persist(&self.file)?;
        } else {
            tmp.persist_noclobber(&self.file)?;
        }
        Ok(())
    }
}

fn codex_server(entry: &dyn TableLike) -> Result<Value> {
    let mut out = json!({});
    for k in ["command", "url"] {
        if let Some(v) = entry.get(k) {
            out[k] = json!(v.as_str().context(INVALID)?);
        }
    }
    if let Some(values) = entry.get("args") {
        let args = values
            .as_array()
            .context(INVALID)?
            .iter()
            .map(|a| a.as_str().context(INVALID))
            .collect::<Result<Vec<_>>>()?;
        out["args"] = json!(args);
    }
    for k in ["env", "http_headers"] {
        if let Some(values) = entry.get(k) {
            let mut map = json!({});
            for (name, v) in values.as_table_like().context(INVALID)?.iter() {
                map[name] = json!(v.as_str().context(INVALID)?);
            }
            out[k] = map;
        }
    }
    Ok(out)
}

pub(super) fn endpoint(raw: &str) -> Result<url::Url> {
    const INVALID_URL: &str = "MCP 需要 HTTPS 或本机 HTTP 地址";
    let url = url::Url::parse(raw).map_err(|_| anyhow::anyhow!(INVALID_URL))?;
    let local = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(host)) => host == "localhost",
        _ => false,
    };
    ensure!(
        (url.scheme() == "https" || (url.scheme() == "http" && local))
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && !url
                .query_pairs()
                .any(|(name, _)| crate::redaction::sensitive(&format!("{name}=value"))),
        INVALID_URL
    );
    Ok(url)
}

fn parse(args: &[&str]) -> Result<Value> {
    ensure!(
        args.len() <= 128
            && args
                .iter()
                .all(|v| v.len() <= 8192 && !v.contains(char::is_control))
            && !crate::redaction::sensitive(&args.join(" "))
            && !args
                .iter()
                .any(|arg| arg.starts_with("--")
                    && crate::redaction::sensitive(&format!("{arg}=value"))),
        "MCP 参数无效或包含凭据"
    );
    match args {
        [flag, raw] if *flag == "--url" => {
            endpoint(raw)?;
            Ok(json!({"url":raw}))
        }
        [flag, command, args @ ..] if *flag == "--" && !command.trim().is_empty() => {
            Ok(json!({"command":command,"args":args}))
        }
        _ => bail!("stars bot mcp add NAME --url URL | -- COMMAND [ARG...]"),
    }
}
