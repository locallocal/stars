//! Serializable workspace preferences and the resolved grid shared by GPUI,
//! the PTY and Ghostty. Grid pixels are logical, independent of display scale.
use crate::{agents::is_agent, redaction::sensitive};
use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CursorShape {
    #[default]
    Bar,
    Block,
    Underline,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct TerminalSettings {
    pub font_family: String,
    pub font_size: u8,
    pub cursor: CursorShape,
    pub scrollback_mb: u16,
    pub scroll_on_input: bool,
    pub native_logs: bool,
    pub copy_on_select: bool,
    pub agent_args: BTreeMap<String, Vec<String>>,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            font_family: String::new(),
            font_size: 13,
            cursor: CursorShape::Bar,
            scrollback_mb: 10,
            scroll_on_input: true,
            native_logs: true,
            copy_on_select: false,
            agent_args: BTreeMap::new(),
        }
    }
}

impl TerminalSettings {
    pub fn normalize(&mut self) {
        self.font_size = self.font_size.clamp(10, 32);
        self.scrollback_mb = self.scrollback_mb.min(256);
        self.font_family = self.font_family.trim().to_owned();
        if self.font_family.len() > 256 || self.font_family.chars().any(char::is_control) {
            self.font_family.clear();
        }
        // Reject the entire vector: removing one invalid value could change
        // which option consumes the next argument.
        self.agent_args
            .retain(|id, args| is_agent(id) && !args.is_empty() && validate_args(id, args).is_ok());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellSize {
    pub width: u16,
    pub height: u16,
}

impl Default for CellSize {
    fn default() -> Self {
        Self {
            width: 8,
            height: 20,
        }
    }
}

const MAX_ARG_BYTES: usize = 4096;

fn validate_args(id: &str, args: &[String]) -> Result<()> {
    ensure!(
        args.len() <= 32 && args.iter().map(String::len).sum::<usize>() <= MAX_ARG_BYTES,
        "启动参数最多 32 项、共 4096 字节"
    );
    ensure!(
        args.iter()
            .all(|arg| !arg.trim().is_empty() && !arg.chars().any(char::is_control)),
        "参数不能为空或含有控制字符"
    );
    if id == "dsh" {
        ensure!(
            !args.iter().any(|arg| matches!(
                arg.split('=').next(),
                Some("--profile" | "--from-default-profile")
            )),
            "DeepSeek Harness 固定使用 ACP，请移除配置切换或重置参数。"
        );
    }
    // Preferences and process arguments are not secret stores. Check both
    // --key=value and --key value forms without exposing the rejected text.
    ensure!(
        !sensitive(&args.join(" "))
            && !args
                .iter()
                .any(|arg| arg.starts_with('-') && sensitive(&format!("{arg}=x"))),
        "请勿将密钥或访问令牌写入启动参数"
    );
    Ok(())
}

/// The input is argv, never a command line. Keep spaces and quoted values
/// literal and provide a generic diagnostic that cannot echo credentials.
pub(crate) fn parse_args(id: &str, input: &str) -> Result<Vec<String>> {
    if input.trim().is_empty() {
        return Ok(Vec::new());
    }
    ensure!(input.len() <= MAX_ARG_BYTES, "启动参数文本最多 4096 字节");
    let args = serde_json::from_str::<Vec<String>>(input)
        .map_err(|_| anyhow!("请填写 JSON 字符串数组，例如 [\"--model\",\"model-name\"]"))?;
    validate_args(id, &args)?;
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_keeps_its_acp_profile() {
        assert!(parse_args("dsh", r#"["--profile","web"]"#).is_err());
        assert!(parse_args("dsh", r#"["--from-default-profile=web"]"#).is_err());
        assert!(parse_args("dsh", r#"["--patch","config.yml"]"#).is_ok());
        assert!(parse_args("codex", r#"["--profile","work"]"#).is_ok());
    }

    #[test]
    fn argv_is_literal_bounded_and_excludes_secrets() {
        let parse_args = |value: &str| super::parse_args("codex", value);
        assert_eq!(parse_args("  ").unwrap(), Vec::<String>::new());
        assert_eq!(
            parse_args(r#"["--model","a b","$(echo test);*"]"#).unwrap(),
            ["--model", "a b", "$(echo test);*"]
        );
        for invalid in [
            "--model name",
            r#"[""]"#,
            r#"["line\n"]"#,
            r#"["\u0000"]"#,
            r#"["--password", "123"]"#,
            r#"["--api-key=secret"]"#,
            r#"["--token", "123"]"#,
            r#"["sk-longexample"]"#,
        ] {
            assert!(parse_args(invalid).is_err());
        }
        assert!(parse_args(&serde_json::to_string(&vec!["a"; 33]).unwrap()).is_err());
        assert!(parse_args(&format!(r#"["{}"]"#, "a".repeat(4096))).is_err());
    }

    #[test]
    fn loaded_preferences_normalize_atomically_and_preserve_defaults() -> Result<()> {
        let mut prefs: TerminalSettings = serde_json::from_str(
            r#"{
            "font_family":"  My Mono  ", "font_size":1, "scrollback_mb":500,
            "agent_args":{"shell":["-c"], "unknown":["a"], "agy":["--arg",""],
                "codex":["--model","test"]}
        }"#,
        )?;
        prefs.normalize();
        assert_eq!(prefs.font_family, "My Mono");
        assert_eq!(prefs.font_size, 10);
        assert_eq!(prefs.scrollback_mb, 256);
        assert!(prefs.scroll_on_input);
        assert_eq!(prefs.agent_args.len(), 1);
        assert_eq!(prefs.agent_args["codex"], ["--model", "test"]);
        assert_eq!(
            serde_json::from_str::<TerminalSettings>(&serde_json::to_string(&prefs)?)?,
            prefs
        );
        Ok(())
    }
}
