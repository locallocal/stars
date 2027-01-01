use super::*;
use std::fs;

fn fixture(home: &Path, relative: &str) -> PathBuf {
    let file = home.join(relative);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, b"#!/bin/sh\nexit 77\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    file
}

fn agent(id: &str) -> &'static Preset {
    programs().find(|p| p.id == id).unwrap()
}

fn isolated(home: &Path, platform: Platform, paths: &[&str]) -> SearchPath {
    let mut search = SearchPath::build(
        platform,
        Some(home),
        paths.iter().map(|dir| home.join(dir)),
        |key| match key {
            "LOCALAPPDATA" => Some(home.join("AppData/Local")),
            "APPDATA" => Some(home.join("AppData/Roaming")),
            _ => None,
        },
    );
    search.dirs.retain(|dir| dir.starts_with(home));
    search.apps.retain(|dir| dir.starts_with(home));
    search
}

#[cfg(unix)]
#[test]
fn mac_helpers_are_specific_to_the_agent_and_desktop_apps_are_not_clis() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let agy = fixture(home, "Applications/Gemini.app/Contents/Helpers/agy");
    fixture(home, "Applications/Kimi Code.app/Contents/Info.plist");
    fixture(home, "Applications/Kimi Code.app/Contents/MacOS/Kimi Code");
    fixture(home, ".kimi-code/oauth/kimi-code");
    fixture(home, "Applications/Gemini.app/Contents/Helpers/claude");
    let search = isolated(home, Platform::Mac, &[]);
    assert_eq!(search.find(agent("agy")), Some(agy));
    assert!(search.has_desktop("kimi"));
    assert_eq!(search.find(agent("kimi")), None);
    assert_eq!(search.find(agent("claude")), None);
    let kimi = fixture(home, ".kimi-code/bin/kimi-code");
    let search = isolated(home, Platform::Mac, &[]);
    assert_eq!(search.find(agent("kimi")), Some(kimi));
    assert!(search.into_dirs().is_empty());
}

#[cfg(unix)]
#[test]
fn removed_cli_is_ignored_on_path_and_in_saved_launchers() {
    let tmp = tempfile::tempdir().unwrap();
    let path = fixture(tmp.path(), "bin/gemini");
    let search = isolated(tmp.path(), Platform::Linux, &["bin"]);
    assert!(search.resolve("gemini", None).is_none());
    assert!(search.resolve("gemini", Some(&path)).is_none());
    let found = search.detect(&[("gemini".to_owned(), path)].into());
    assert!(!found.resolved.contains_key("gemini"));
}

#[cfg(unix)]
#[test]
fn additional_cli_installers_are_detected_without_exporting_private_bins() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let opencode = fixture(home, ".opencode/bin/opencode");
    let cursor = fixture(home, ".nvm/versions/node/v22.12.1/bin/cursor-agent");
    let qwen = fixture(home, ".local/bin/qwen");
    fixture(home, ".opencode/bin/qwen");
    let search = isolated(home, Platform::Linux, &[]);
    assert_eq!(search.find(agent("cursor-agent")), Some(cursor));
    assert_eq!(search.find(agent("opencode")), Some(opencode));
    assert_eq!(search.find(agent("qwen")), Some(qwen));
    assert!(!search.into_dirs().contains(&home.join(".opencode/bin")));

    let custom = fixture(home, "custom-qwen/cli/qwen");
    let fallback = fixture(home, "custom-qwen/bin/qwen");
    let mut search =
        SearchPath::build(Platform::Linux, None, std::iter::empty(), |key| match key {
            "QWEN_INSTALL_BIN_DIR" => Some(home.join("custom-qwen/cli")),
            "QWEN_INSTALL_ROOT" => Some(home.join("custom-qwen")),
            _ => None,
        });
    search.dirs.clear();
    assert_eq!(search.find(agent("qwen")), Some(custom.clone()));
    fs::remove_file(custom).unwrap();
    assert_eq!(search.find(agent("qwen")), Some(fallback));
}

#[cfg(unix)]
#[test]
fn cursor_alias_requires_the_cli_and_ignores_editor_dispatchers() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    fixture(home, "Applications/Cursor.app/Contents/Info.plist");
    let editor = fixture(
        home,
        "Applications/Cursor.app/Contents/Resources/app/bin/cursor",
    );
    let unrelated = fixture(home, "first/agent");
    let shim = home.join("first/cursor-agent");
    symlink(editor, &shim).unwrap();
    let alias = home.join(".local/bin/agent");
    fs::create_dir_all(alias.parent().unwrap()).unwrap();
    let search = isolated(home, Platform::Mac, &["first"]);
    assert!(search.has_desktop("cursor-agent"));
    assert_eq!(search.find(agent("cursor-agent")), None);
    assert_eq!(
        search.resolve("cursor-agent", Some(&unrelated)),
        Some(unrelated)
    );
    let cli = fixture(home, ".local/share/cursor-agent/versions/v1/cursor-agent");
    symlink(&cli, &alias).unwrap();
    assert_eq!(search.find(agent("cursor-agent")), Some(alias.clone()));
    let canonical = alias.with_file_name("cursor-agent");
    symlink(&cli, &canonical).unwrap();
    assert_eq!(search.find(agent("cursor-agent")), Some(canonical));
    assert_eq!(bin_var("cursor-agent"), "STARS_BIN_CURSOR_AGENT");
}

#[cfg(unix)]
#[test]
fn deepseek_uses_its_own_launcher_even_with_an_earlier_distributed_shell() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let other = fixture(home, "system/bin/dsh");
    fs::write(&other, b"\x7fELF\0@deepseek-ai/dsh").unwrap();
    let npm = fixture(home, "lib/node_modules/@deepseek-ai/dsh/lib/bin.js");
    let bin = home.join("bin/dsh");
    fs::create_dir_all(home.join("bin")).unwrap();
    let search = isolated(home, Platform::Linux, &["system/bin"]);
    assert_eq!(search.find(agent("dsh")), None);
    assert_eq!(search.resolve("dsh", Some(&other)), Some(other));
    symlink(npm, &bin).unwrap();
    assert_eq!(search.find(agent("dsh")), Some(bin.clone()));
    fs::remove_file(&bin).unwrap();
    let desktop = fixture(
        home,
        "Applications/DeepSeek Harness.app/Contents/Resources/runtime/cli/bin/dsh",
    );
    assert_eq!(
        isolated(home, Platform::Mac, &[]).find(agent("dsh")),
        Some(desktop.clone())
    );
    symlink(desktop, &bin).unwrap();
    assert_eq!(search.find(agent("dsh")), Some(bin));
}

#[cfg(unix)]
#[test]
fn bundled_zcode_script_needs_node_in_the_launch_environment() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let zcode = fixture(
        home,
        "Applications/ZCode.app/Contents/Resources/glm/zcode.cjs",
    );
    assert_eq!(
        isolated(home, Platform::Mac, &[]).find(agent("zcode")),
        None
    );
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(&zcode, bin.join("zcode")).unwrap();
    assert_eq!(
        isolated(home, Platform::Mac, &[]).find(agent("zcode")),
        None
    );
    fixture(home, ".local/bin/node");
    assert_eq!(
        isolated(home, Platform::Mac, &[]).find(agent("zcode")),
        Some(bin.join("zcode"))
    );
}

#[cfg(unix)]
#[test]
fn path_order_wins_then_prefer_the_canonical_command_and_respect_explicit_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let alias = fixture(home, "first/kimi-code");
    let manual = fixture(home, "second/kimi");
    let search = isolated(home, Platform::Linux, &["first", "second"]);
    assert_eq!(search.find(agent("kimi")), Some(alias));
    let canonical = fixture(home, "first/kimi");
    assert_eq!(search.find(agent("kimi")), Some(canonical));
    assert_eq!(search.resolve("kimi", Some(&manual)), Some(manual));
    assert_eq!(search.resolve("kimi", Some(&home.join("missing"))), None);
    assert_eq!(search.resolve("kimi", Some(home)), None);
    assert_eq!(search.resolve("kimi-code", Some(home)), None);
}

#[cfg(unix)]
#[test]
fn linux_private_bins_are_scoped_and_broken_links_and_non_executables_are_skipped() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let grok = fixture(home, ".grok/bin/grok");
    let mcode = fixture(home, ".minimax-code/bin/mcode");
    let kimi = fixture(home, ".kimi-code/bin/kimi");
    fixture(home, ".grok/bin/claude");
    fixture(home, ".local/share/applications/kimi-code.desktop");
    let placeholder = fixture(home, ".local/bin/grok");
    fs::set_permissions(placeholder, fs::Permissions::from_mode(0o600)).unwrap();
    symlink("missing", home.join(".local/bin/mcode")).unwrap();
    let search = isolated(home, Platform::Linux, &[]);
    assert!(search.has_desktop("kimi"));
    assert_eq!(search.find(agent("grok")), Some(grok));
    assert_eq!(search.find(agent("mcode")), Some(mcode));
    assert_eq!(search.find(agent("kimi")), Some(kimi));
    assert_eq!(search.find(agent("claude")), None);
    assert_eq!(search.into_dirs(), [home.join(".local/bin")]);
}

#[cfg(unix)]
#[test]
fn node_version_managers_prefer_latest_numeric_version_unless_path_selects_another() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let older = fixture(home, ".nvm/versions/node/v22.9.0/bin/codex");
    let newer = fixture(home, ".nvm/versions/node/v22.10.1/bin/codex");
    fixture(home, ".nvm/versions/node/current-backup/bin/claude");
    let fnm = fixture(
        home,
        ".local/share/fnm/node-versions/v24.0.1/installation/bin/qodercli",
    );
    let search = isolated(home, Platform::Linux, &[]);
    assert_eq!(search.find(agent("codex")), Some(newer));
    assert_eq!(search.find(agent("qoder")), Some(fnm));
    assert_eq!(search.find(agent("claude")), None);
    let active = isolated(home, Platform::Linux, &[".nvm/versions/node/v22.9.0/bin"]);
    assert_eq!(active.find(agent("codex")), Some(older));
}

#[test]
fn windows_finds_standalone_and_package_manager_launchers() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let cases = [
        ("agy", "AppData/Local/agy/bin/agy.exe"),
        ("kimi", "AppData/Roaming/npm/kimi-code.cmd"),
        ("claude", ".local/bin/claude.exe"),
        ("traecli", "AppData/Local/pnpm/traecli.bat"),
        ("mcode", ".minimax-code/mcode.cmd"),
        ("qoder", "AppData/Local/Microsoft/WinGet/Links/qodercli.exe"),
        ("qwen", "AppData/Local/qwen-code/bin/qwen.cmd"),
        ("cursor-agent", "AppData/Local/cursor-agent/agent.cmd"),
        ("opencode", ".opencode/bin/opencode.exe"),
    ];
    for (_, relative) in cases {
        fixture(home, relative);
    }
    let cn = fixture(home, "AppData/Roaming/npm/qodercn.cmd");
    fixture(home, "AppData/Local/pnpm/agent.cmd");
    fixture(home, "AppData/Local/pnpm/dsh.exe");
    let dsh = fixture(home, "AppData/Roaming/npm/dsh.cmd");
    fs::write(
        &dsh,
        r#"node "%dp0%\node_modules\@deepseek-ai\dsh\lib\bin.js" %*"#,
    )
    .unwrap();
    fixture(home, "AppData/Local/Programs/Grok Build/Grok Build.exe");
    fixture(home, "AppData/Roaming/npm/grok.ps1");
    let search = isolated(home, Platform::Windows, &[]);
    assert_eq!(search.find(agent("dsh")), Some(dsh.clone()));
    fs::remove_file(dsh).unwrap();
    let desktop = fixture(
        home,
        "AppData/Local/Programs/DeepSeek Harness/resources/runtime/cli/bin/dsh.cmd",
    );
    let desktop_search = isolated(home, Platform::Windows, &[]);
    assert_eq!(desktop_search.find(agent("dsh")), Some(desktop));
    for (id, relative) in cases {
        assert_eq!(search.find(agent(id)), Some(home.join(relative)));
    }
    let editions = search.qoder_editions();
    assert_eq!(editions.cn, Some(cn));
    assert_eq!(editions.preferred(), editions.global.as_ref());
    assert!(search.has_desktop("grok"));
    assert_eq!(search.find(agent("grok")), None);
    assert!(windows_launcher(Path::new("KIMI.CMD")));
    assert!(!windows_launcher(Path::new("untrusted&name.cmd")));
    assert!(!windows_launcher(Path::new("kimi")));
}

#[cfg(unix)]
#[test]
fn qoder_scans_both_editions_and_switches_under_one_id() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    fixture(home, "Applications/Qoder CN.app/Contents/Info.plist");
    fixture(home, ".qoder-cn/entry/qodercn");
    fixture(home, ".qoder/entry/qoder");
    let search = isolated(home, Platform::Mac, &[".qoder/entry", ".qoder-cn/entry"]);
    let apps = search.qoder_editions();
    assert!(apps.cn_desktop && !apps.global_desktop);
    assert!(apps.preferred().is_none());

    fixture(home, "Applications/Qoder.app/Contents/Info.plist");
    let cn = fixture(home, ".qoder-cn/bin/qoderclicn/qoderclicn-1.2.9");
    let link = home.join(".local/bin/qoderclicn");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(&cn, &link).unwrap();
    let target = ".qoder/bin/qodercli/qodercli-1.2.9";
    let global_link = link.with_file_name("qodercli");
    symlink(home.join(target), &global_link).unwrap();
    let search = isolated(home, Platform::Mac, &[".qoder/entry", ".qoder-cn/entry"]);
    let detected = search.qoder_editions();
    assert_eq!(search.find(agent("qoder")).as_ref(), Some(&link));
    assert!(detected.global_desktop && detected.cn_desktop);
    assert!(detected.global.is_none());
    assert_eq!(detected.preferred(), Some(&link));
    let binary = fixture(home, target);
    let detected = search.qoder_editions();
    assert_eq!(detected.global.as_ref(), Some(&global_link));
    assert_eq!(detected.cn.as_ref(), Some(&link));
    assert_eq!(detected.preferred(), Some(&global_link));
    fs::remove_file(binary).unwrap();
    assert_eq!(search.qoder_editions().preferred(), Some(&link));
    assert_eq!(search.resolve("qoder", Some(&home.join("missing"))), None);
    assert_eq!(search.resolve("qoder", Some(&link)), Some(link));
    assert!(programs().all(|preset| preset.id != "qodercn"));
}

#[cfg(unix)]
#[test]
fn international_outside_path_beats_cn_on_path() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let cn = fixture(home, "first/qodercn");
    let global = fixture(home, ".qoder/bin/qodercli");
    let search = isolated(home, Platform::Linux, &["first"]);
    let detected = search.qoder_editions();
    assert_eq!(detected.cn.as_ref(), Some(&cn));
    assert_eq!(detected.preferred(), Some(&global));
    assert_eq!(search.find(agent("qoder")).as_ref(), Some(&global));
    let configured = HashMap::from([("qoder".to_owned(), cn.clone())]);
    let result = search.detect(&configured);
    assert_eq!(result.resolved.get("qoder"), Some(&cn));
    assert!(result.qoder.custom);
    assert_eq!(result.qoder.global, Some(global));
    assert_eq!(result.qoder.cn, Some(cn));
}

#[test]
fn qoder_uses_only_the_active_version_in_its_own_install_directory() {
    for (platform, ext) in [(Platform::Linux, ""), (Platform::Windows, ".exe")] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        for (dir, name) in [(".qoder", "qodercli"), (".qoder-cn", "qoderclicn")] {
            let prefix = format!("{dir}/bin/{name}/{name}");
            let active = fixture(home, &format!("{prefix}-1.2.9{ext}"));
            fixture(home, &format!("{prefix}-2.0.0{ext}"));
            let marker = active.with_file_name("version.txt");
            let search = isolated(home, platform, &[]);
            assert!(search.qoder_editions().preferred().is_none());
            fs::write(&marker, "1.2.9\r\n").unwrap();
            assert_eq!(search.qoder_editions().preferred(), Some(&active));
            fs::write(&marker, "../../2.0.0").unwrap();
            assert!(search.qoder_editions().preferred().is_none());
            assert!(search.into_dirs().is_empty());
        }
    }
}

#[cfg(unix)]
#[test]
fn qoder_does_not_follow_editor_or_opposite_edition_links() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let bin = home.join("bin");
    fs::create_dir(&bin).unwrap();
    for (command, target) in [
        (
            "qodercn",
            "Applications/Qoder CN.app/Contents/Resources/app/bin/qodercn",
        ),
        ("qoderclicn", ".qoder/bin/qodercli/qodercli-1.2.9"),
        ("qoder", ".qoder-cn/bin/qoderclicn/qoderclicn-1.2.9"),
    ] {
        symlink(fixture(home, target), bin.join(command)).unwrap();
    }
    let search = isolated(home, Platform::Mac, &[]);
    assert!(search.qoder_editions().preferred().is_none());
}

#[cfg(unix)]
#[test]
fn editor_links_are_not_terminal_agents() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let editor = fixture(
        home,
        "Applications/Qoder.app/Contents/Resources/app/bin/qoder",
    );
    let cli = fixture(home, "bin/qodercli");
    std::os::unix::fs::symlink(editor, home.join("bin/qoder")).unwrap();
    let gui = fixture(home, "Applications/Kimi Code.app/Contents/MacOS/Kimi Code");
    std::os::unix::fs::symlink(gui, home.join("bin/kimi-code")).unwrap();
    let search = isolated(home, Platform::Mac, &[]);
    assert_eq!(search.find(agent("qoder")), Some(cli));
    assert_eq!(search.find(agent("kimi")), None);
}

#[test]
fn windows_finds_versioned_tools_and_uv_script_dirs() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let kimi = fixture(home, "AppData/Roaming/uv/tools/kimi-cli/Scripts/kimi.exe");
    let claude = fixture(home, "custom-nvm/v24.1.2/claude.cmd");
    let pi = fixture(home, "custom-fnm/node-versions/v23.4.0/installation/pi.cmd");
    let search =
        SearchPath::build(
            Platform::Windows,
            Some(home),
            std::iter::empty(),
            |key| match key {
                "APPDATA" => Some(home.join("AppData/Roaming")),
                "NVM_HOME" => Some(home.join("custom-nvm")),
                "FNM_DIR" => Some(home.join("custom-fnm")),
                _ => None,
            },
        );
    assert_eq!(search.find(agent("kimi")), Some(kimi));
    assert_eq!(search.find(agent("claude")), Some(claude));
    assert_eq!(search.find(agent("pi")), Some(pi));
}
