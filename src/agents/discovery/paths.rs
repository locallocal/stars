//! Ordered CLI search roots. Only tool managers' version directories are enumerated.
use super::{NATIVE, Platform, SearchPath};
use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
};

fn absolute_env(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn push_dir(dirs: &mut Vec<PathBuf>, dir: PathBuf) {
    if dir.is_absolute() && !dirs.contains(&dir) && dir.is_dir() && env::join_paths([&dir]).is_ok()
    {
        dirs.push(dir);
    }
}

// Inspect only version directories, never a project or arbitrary descendants.
// The inherited PATH (and thus any active version) always wins.
fn node_versions(root: &Path, bin: &str, dirs: &mut Vec<PathBuf>) {
    let Ok(entries) = root.read_dir() else { return };
    let mut versions: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let mut parts = name.strip_prefix('v').unwrap_or(name).split('.');
            let version: [u32; 3] = [
                parts.next()?.parse().ok()?,
                parts.next()?.parse().ok()?,
                parts.next()?.parse().ok()?,
            ];
            parts
                .next()
                .is_none()
                .then(|| (version, entry.path().join(bin)))
        })
        .collect();
    versions.sort_unstable();
    for (_, path) in versions.into_iter().rev() {
        push_dir(dirs, path);
    }
}

impl SearchPath {
    pub fn new() -> Self {
        let path = env::var_os("PATH").unwrap_or_default();
        Self::build(
            NATIVE,
            env::home_dir().as_deref(),
            env::split_paths(&path),
            absolute_env,
        )
    }

    pub(super) fn build(
        platform: Platform,
        home: Option<&Path>,
        inherited: impl Iterator<Item = PathBuf>,
        get: impl Fn(&str) -> Option<PathBuf>,
    ) -> Self {
        let mut dirs = Vec::new();
        let mut apps = Vec::new();
        let mut private: HashMap<_, Vec<PathBuf>> = HashMap::new();
        let windows = platform == Platform::Windows;
        for dir in inherited {
            push_dir(&mut dirs, dir);
        }
        for (key, suffix) in [
            ("PNPM_HOME", ""),
            ("UV_TOOL_BIN_DIR", ""),
            ("VOLTA_HOME", "bin"),
            ("BUN_INSTALL", "bin"),
            ("CARGO_HOME", "bin"),
            ("ASDF_DATA_DIR", "shims"),
            ("MISE_DATA_DIR", "shims"),
            ("NPM_CONFIG_PREFIX", if windows { "" } else { "bin" }),
        ] {
            if let Some(dir) = get(key) {
                push_dir(&mut dirs, dir.join(suffix));
            }
        }
        for (id, key, suffix) in [
            ("kimi", "KIMI_CODE_HOME", "bin"),
            (
                "kimi",
                "UV_TOOL_DIR",
                if windows {
                    "kimi-cli/Scripts"
                } else {
                    "kimi-cli/bin"
                },
            ),
            ("grok", "GROK_HOME", "bin"),
            ("mcode", "MCODE_INSTALL_DIR", "bin"),
            ("zcode", "ZCODE_DIST_BIN_DIR", ""),
            ("codex", "CODEX_HOME", "packages/standalone/current/bin"),
            ("qwen", "QWEN_INSTALL_BIN_DIR", ""),
            ("qwen", "QWEN_INSTALL_ROOT", "bin"),
        ] {
            if let Some(dir) = get(key) {
                push_dir(private.entry(id).or_default(), dir.join(suffix));
            }
        }
        if let Some(home) = home.filter(|p| p.is_absolute()) {
            for dir in [
                ".local/bin",
                "bin",
                ".bun/bin",
                ".cargo/bin",
                ".volta/bin",
                ".npm-global/bin",
                ".npm/bin",
                ".local/share/pnpm",
                ".asdf/shims",
                ".local/share/mise/shims",
            ] {
                push_dir(&mut dirs, home.join(dir));
            }
            for (id, dir) in [
                ("agy", ".agy/bin"),
                ("agy", ".antigravity/bin"),
                ("codex", ".codex/packages/standalone/current/bin"),
                ("claude", ".claude/local"),
                ("claude", ".claude/bin"),
                ("kimi", ".kimi-code/bin"),
                ("kimi", ".kimi/bin"),
                ("grok", ".grok/bin"),
                ("mcode", ".minimax-code/bin"),
                ("zcode", ".zcode/bin"),
                ("qoder", ".qoder/bin"),
                ("qodercn", ".qoder-cn/bin"),
                ("traecli", ".trae/bin"),
                ("pi", ".pi/bin"),
                ("opencode", ".opencode/bin"),
            ] {
                push_dir(private.entry(id).or_default(), home.join(dir));
            }
            if platform == Platform::Mac {
                push_dir(&mut dirs, home.join("Library/pnpm"));
                apps.push(home.join("Applications"));
            }
            if windows {
                push_dir(
                    private.entry("mcode").or_default(),
                    home.join(".minimax-code"),
                );
            } else {
                let nvm = get("NVM_DIR").unwrap_or_else(|| home.join(".nvm"));
                node_versions(&nvm.join("versions/node"), "bin", &mut dirs);
                let data = get("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
                push_dir(
                    private.entry("kimi").or_default(),
                    data.join("uv/tools/kimi-cli/bin"),
                );
                push_dir(&mut dirs, data.join("pnpm"));
                push_dir(&mut dirs, data.join("mise/shims"));
                let fnm = get("FNM_DIR").unwrap_or_else(|| data.join("fnm"));
                node_versions(&fnm.join("node-versions"), "installation/bin", &mut dirs);
                if platform == Platform::Mac {
                    node_versions(
                        &home.join("Library/Application Support/fnm/node-versions"),
                        "installation/bin",
                        &mut dirs,
                    );
                }
                if platform == Platform::Linux {
                    apps.push(data.join("applications"));
                }
            }
        }
        match platform {
            Platform::Windows => {
                if let Some(root) = get("APPDATA") {
                    push_dir(&mut dirs, root.join("npm"));
                    push_dir(
                        private.entry("kimi").or_default(),
                        root.join("uv/tools/kimi-cli/Scripts"),
                    );
                }
                if let Some(root) = get("LOCALAPPDATA") {
                    for dir in [
                        "pnpm",
                        "Volta/bin",
                        "Microsoft/WinGet/Links",
                        "Programs/nodejs",
                    ] {
                        push_dir(&mut dirs, root.join(dir));
                    }
                    push_dir(private.entry("agy").or_default(), root.join("agy/bin"));
                    push_dir(
                        private.entry("qwen").or_default(),
                        root.join("qwen-code/bin"),
                    );
                    push_dir(
                        private.entry("cursor-agent").or_default(),
                        root.join("cursor-agent"),
                    );
                    apps.push(root.join("Programs"));
                }
                if let Some(root) = get("ProgramFiles") {
                    push_dir(&mut dirs, root.join("nodejs"));
                    apps.push(root);
                }
                for root in &apps {
                    push_dir(
                        private.entry("dsh").or_default(),
                        root.join("DeepSeek Harness/resources/runtime/cli/bin"),
                    );
                }
                if let Some(dir) = get("NVM_SYMLINK") {
                    push_dir(&mut dirs, dir);
                }
                if let Some(dir) = get("NVM_HOME").or_else(|| get("APPDATA").map(|d| d.join("nvm")))
                {
                    node_versions(&dir, "", &mut dirs);
                }
                if let Some(dir) = get("FNM_DIR").or_else(|| get("APPDATA").map(|d| d.join("fnm")))
                {
                    node_versions(&dir.join("node-versions"), "installation", &mut dirs);
                }
            }
            Platform::Mac | Platform::Linux => {
                if platform == Platform::Mac {
                    apps.push(PathBuf::from("/Applications"));
                    for dir in [
                        "/opt/homebrew/bin",
                        "/opt/homebrew/opt/node/bin",
                        "/opt/local/bin",
                    ] {
                        push_dir(&mut dirs, dir.into());
                    }
                } else {
                    apps.extend(
                        ["/usr/local/share/applications", "/usr/share/applications"]
                            .map(PathBuf::from),
                    );
                    for dir in ["/home/linuxbrew/.linuxbrew/bin", "/snap/bin"] {
                        push_dir(&mut dirs, dir.into());
                    }
                }
                for dir in ["/usr/local/bin", "/usr/bin", "/bin"] {
                    push_dir(&mut dirs, dir.into());
                }
            }
        }
        Self {
            dirs,
            private,
            apps,
            platform,
        }
    }
}
