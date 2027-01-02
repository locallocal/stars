use super::{config::Config, *};
use crate::bots::Bot;
use serde_json::json;
use std::fs;

#[test]
fn transports_round_trip_for_every_agent_and_preserve_unrelated_settings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for preset in crate::agents::AGENTS {
        let agent = preset.id;
        let home = dir.path().canonicalize()?.join(agent);
        fs::create_dir(&home)?;
        let load = || Config::load(&home, agent);
        let file = load()?.file;
        let original = if agent == "codex" {
            "# keep my notes\nmodel = \"test\"\n"
        } else {
            r#"{"model":"test"}"#
        };
        fs::write(&file, original)?;
        let url = "https://docs.example.com/mcp";
        load()?.change("docs.read", Some(&["--url", url]))?;
        load()?.change("build", Some(&["--", "exe with space", "-p", "two words"]))?;
        let cfg = load()?;
        assert_eq!(cfg.names(), ["build", "docs.read"]);
        assert_eq!(cfg.server("docs.read")?["url"], url, "{agent}");
        let service = cfg.server("build")?;
        assert_eq!(service["command"], "exe with space", "{agent}");
        assert_eq!(service["args"], json!(["-p", "two words"]), "{agent}");
        let before = fs::read(&file)?;
        assert!(cfg.change("build", Some(&["--", "other"])).is_err());
        assert_eq!(before, fs::read(&file)?);
        load()?.change("build", None)?;
        assert_eq!(load()?.names(), ["docs.read"]);
        assert!(load()?.server("build").is_err());
        let text = fs::read_to_string(file)?;
        if agent == "codex" {
            assert!(text.starts_with(original));
        } else {
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&text)?["model"],
                "test"
            );
        }
    }
    Ok(())
}

#[test]
fn identical_names_belong_to_the_bot_not_the_project_or_profile() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let bot = |id| Bot {
        id,
        avatar: Default::default(),
        agent: "codex".into(),
        name: format!("bot{id}"),
        profile: 7,
        workspace: 1,
        host: None,
        enabled: true,
        template: String::new(),
        goal: String::new(),
        root: root.join("project"),
        home: root.join(format!("bot-{id}")),
    };
    let run = |bot: &Bot, args: &[&str]| {
        execute(
            bot,
            &args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>(),
        )
    };
    for b in [bot(10), bot(20)] {
        fs::create_dir(&b.home)?;
        assert_eq!(run(&b, &["bot", "skill", "list"])?, "[]");
        assert_eq!(run(&b, &["bot", "mcp", "list"])?, "[]");
        run(&b, &["bot", "skill", "install", "review", &b.name])?;
        run(&b, &["bot", "mcp", "add", "ci", "--", "build", &b.name])?;
    }
    for b in [bot(10), bot(20)] {
        assert_eq!(
            fs::read_to_string(b.home.join("skills/review/SKILL.md"))?,
            b.name
        );
        let items = inventory(&b.home, &b.agent)?;
        assert_eq!(items.skills, ["review"]);
        assert_eq!(items.servers, ["ci"]);
        assert_eq!(
            Config::load(&b.home, &b.agent)?.server("ci")?["args"],
            json!([b.name])
        );
        assert!(run(&b, &["bot", "mcp", "remove", "ci", "--bot", "20"]).is_err());
        run(&b, &["bot", "mcp", "remove", "ci"])?;
    }
    assert!(!root.join("project").exists());
    Ok(())
}

#[test]
fn invalid_commands_and_concurrent_changes_never_overwrite_configuration() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path().canonicalize()?;
    let load = || Config::load(&home, "codex");
    let config = load()?;
    let file = config.file.clone();
    for args in [
        ["--url", "https://alice:pass@example.org/mcp"],
        ["--url", "http://example.org/mcp"],
        ["--url", "file:///tmp/x"],
        ["--url", "https://example.org/?api_key=123"],
        ["--url", "https://example.org/?%74oken=123"],
        ["--", "\n"],
    ] {
        assert!(load()?.change("build", Some(&args)).is_err(), "{args:?}");
    }
    assert!(load()?.change("../other", Some(&["--", "echo"])).is_err());
    assert!(
        load()?
            .change("ci", Some(&["--", "build", "--api-key", "sample"]))
            .is_err()
    );
    assert!(!file.exists());
    let original = "[mcp_servers.example]\nenabled = false\ncommand = 'echo'\n";
    fs::write(&file, original)?;
    assert!(config.change("ci", Some(&["--", "echo"])).is_err());
    assert_eq!(fs::read_to_string(&file)?, original);
    assert!(load()?.server("example").is_err());
    fs::write(&file, "invalid = | secret-marker")?;
    assert!(!load().err().unwrap().to_string().contains("secret-marker"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn no_writes_through_redirected_configs_or_skill_roots() -> Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("bot");
    let other = root.join("other");
    fs::create_dir(&home)?;
    fs::create_dir(&other)?;
    symlink(&other, home.join(".config"))?;
    assert!(Config::load(&home, "opencode").is_err());
    assert!(!other.join("opencode").exists());
    fs::create_dir(home.join(".agents"))?;
    symlink(&other, home.join(".agents/skills"))?;
    assert!(links::skills(&home, "codex").is_err());
    let file = Config::load(&home, "codex")?.file;
    let private = other.join("config.toml");
    fs::write(&private, "model = 'private'")?;
    fs::hard_link(&private, &file)?;
    assert!(Config::load(&home, "codex").is_err());
    fs::remove_file(&file)?;
    symlink(&private, &file)?;
    assert!(Config::load(&home, "codex").is_err());
    assert_eq!(fs::read_to_string(private)?, "model = 'private'");
    Ok(())
}

#[cfg(unix)]
#[test]
fn native_aliases_follow_data_moves_and_only_reuse_the_login_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("old/bots/bot-9");
    let account = root.join("old/profiles/1/codex");
    fs::create_dir_all(&home)?;
    fs::create_dir_all(account.join(".codex"))?;
    fs::write(account.join(".codex/auth.json"), "{}")?;
    fs::write(
        account.join(".codex/config.toml"),
        "model = 'do-not-import'",
    )?;
    skills::install(&home, "deploy", "deploy")?;
    for _ in 0..2 {
        links::skills(&home, "codex")?;
        links::login(&home, "codex", Some(&account))?;
    }
    fs::rename(root.join("old"), root.join("new"))?;
    let moved = root.join("new/bots/bot-9");
    for folder in [".agents", ".codex"] {
        assert_eq!(
            fs::canonicalize(moved.join(folder).join("skills"))?,
            moved.join("skills")
        );
    }
    assert_eq!(
        fs::canonicalize(moved.join(".codex/auth.json"))?,
        root.join("new/profiles/1/codex/.codex/auth.json")
    );
    assert!(!moved.join(".codex/config.toml").exists());
    Ok(())
}
