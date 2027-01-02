//! Shared filtering for previews, diagnostics and metadata.
use regex::Regex;
use std::sync::LazyLock;

// Credentials owned by Stars must not be inherited by agents, Git or extensions.
pub const PRIVATE: [&str; 11] = [
    "STARS_GITHUB_TOKEN",
    "STARS_LINEAR_KEY",
    "STARS_JIRA_TOKEN",
    "STARS_JIRA_EMAIL",
    "STARS_WEBHOOK_TOKEN",
    "STARS_SLACK_BOT_TOKEN",
    "STARS_SLACK_APP_TOKEN",
    "STARS_FEISHU_APP_SECRET",
    "STARS_WECOM_SECRET",
    "STARS_BRIDGE_TOKEN",
    "STARS_BRIDGE_CODE",
];
pub fn scrub(cmd: &mut std::process::Command) {
    for key in PRIVATE {
        cmd.env_remove(key);
    }
}

static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        (
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)",
            "[REDACTED]",
        ),
        (
            r#"(?i)([a-z][a-z0-9+.-]*://|\b(?:https?|all|no)_proxy\s*=\s*)[^\s/"']+@"#,
            "${1}[REDACTED]@",
        ),
        (
            r#"(?i)\b(bearer[ \t]+)[^\s"',;]+|\b(basic[ \t]+)[a-z0-9+/_-]{8,}={0,2}"#,
            "${1}${2}[REDACTED]",
        ),
        (
            concat!(
                r"(?i)((?-u:\b)[a-z0-9_.-]*?(?:api[_-]?key|access[_-]?key[_-]?id|private[_-]?key|",
                r#"token|secret|passw(?:or)?d|pwd|x-auth|authorization|cookie)\b["']?[ \t]*[:=][ \t]*)"#,
                r#"(?:"(?:\\.|[^"\\])*"|'[^']*'|[^\s,;&"']+)"#,
            ),
            "${1}[REDACTED]",
        ),
        (
            r"(?i)\b(?:(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AIza|AKIA|ASIA)[\w-]{8,}|eyJ[\w-]+\.[\w-]+\.[\w-]+)",
            "[REDACTED]",
        ),
    ]
    .into_iter()
    .map(|(s, replacement)| (Regex::new(s).unwrap(), replacement))
    .collect()
});

/// Terminal rendering only needs a yes/no answer to mask a visual row.
pub fn sensitive(input: &str) -> bool {
    if !input.bytes().any(|b| {
        matches!(
            b,
            b':' | b'=' | b'@' | b'-' | b'_' | b'.' | b'A' | b'a' | b'B' | b'b'
        )
    }) {
        return false;
    }
    RULES.iter().any(|(pattern, _)| pattern.is_match(input))
}

/// For diagnostic strings and metadata, never mutate bytes going to a CLI.
pub fn redact(input: &str) -> String {
    let mut result = input.to_owned();
    for (pattern, replacement) in RULES.iter() {
        if let std::borrow::Cow::Owned(masked) = pattern.replace_all(&result, *replacement) {
            result = masked;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protects_credentials_and_keeps_normal_diagnostics() {
        assert!(sensitive("sk-opaque-example"));
        assert!(sensitive("API_KEY=xyz"));
        assert!(sensitive("Bearer abc.de.f"));
        assert!(!sensitive("cargo test --lib"));
        let line = redact(
            r#"OPENAI_API_KEY=xyz Authorization: Bearer aaa.bbb.ccc
            HTTPS_PROXY=http://user:p4ss@localhost:9000
            {"access_token":"abc def", "password":"hunter2"} github_pat_sample9999
            sk-ant-example1234
            -----BEGIN RSA PRIVATE KEY-----
            superprivate
            -----END RSA PRIVATE KEY-----
            exit code 42"#,
        );
        for secret in [
            "xyz",
            "aaa.bbb",
            "user:p4ss",
            "abc def",
            "hunter2",
            "sample9999",
            "example1234",
            "superprivate",
        ] {
            assert!(!line.contains(secret), "{secret}");
        }
        assert!(line.contains("[REDACTED]@localhost:9000"));
        assert!(line.contains("exit code 42"));
        assert_eq!(redact("cargo test --lib"), "cargo test --lib");
    }
}
