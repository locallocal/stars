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
    ];
    for (_, relative) in cases {
        fixture(home, relative);
    }
    fixture(home, "AppData/Local/Programs/Grok Build/Grok Build.exe");
    fixture(home, "AppData/Roaming/npm/grok.ps1");
    let search = isolated(home, Platform::Windows, &[]);
    for (id, relative) in cases {
        assert_eq!(search.find(agent(id)), Some(home.join(relative)));
    }
    assert!(search.has_desktop("grok"));
    assert_eq!(search.find(agent("grok")), None);
    assert!(windows_launcher(Path::new("KIMI.CMD")));
    assert!(!windows_launcher(Path::new("untrusted&name.cmd")));
    assert!(!windows_launcher(Path::new("kimi")));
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
