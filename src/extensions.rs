//! Extensions are inert manifests. A package cannot load code, register a
//! callback, supply a command line, read a file or change its own permissions.
pub mod locale;
pub mod themes;
mod tools;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
pub use tools::{Invocation, Tool};

const MAX_MANIFEST: usize = 64 * 1024;
const MAX_PACKAGES: usize = 64;
const MAX_STORE: usize = MAX_PACKAGES * MAX_MANIFEST + 32 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Permission {
    #[serde(rename = "workspace.read")]
    Read,
    #[serde(rename = "status.observe")]
    Observe,
    #[serde(rename = "notifications.send")]
    Notify,
    #[serde(rename = "terminal.execute")]
    Execute,
}
impl Permission {
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "读取工作区",
            Self::Observe => "监听会话状态",
            Self::Notify => "发送桌面通知",
            Self::Execute => "执行终端命令",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Overview,
    Changes,
    FileTypes,
    Notes,
    Sessions,
    Usage,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Content {
    Theme {
        colors: [String; 5],
    },
    Language {
        base: String,
        messages: BTreeMap<String, String>,
    },
    Panel {
        sections: Vec<Section>,
    },
    Adapter {
        tool: Tool,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub permissions: Vec<Permission>,
    pub content: Content,
}
fn printable(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count()<=max && s.chars().all(|c|
        !c.is_control() && !matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}' | '\u{feff}'))
}
impl Package {
    pub fn kind(&self) -> &'static str {
        match self.content {
            Content::Theme { .. } => "主题",
            Content::Language { .. } => "语言包",
            Content::Panel { .. } => "检视面板",
            Content::Adapter { .. } => "工具适配器",
        }
    }
    pub fn digest(&self) -> String {
        format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(self).expect("serializable manifest"))
        )
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            (3..=64).contains(&self.id.len())
                && self.id.split('.').count() >= 2
                && self.id.split('.').all(|p| !p.is_empty()
                    && p.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')),
            "插件 ID 格式无效"
        );
        ensure!(
            printable(&self.name, 42)
                && printable(&self.author, 42)
                && printable(&self.description, 200)
                && printable(&self.version, 24)
                && self
                    .version
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)),
            "插件信息无效"
        );
        ensure!(
            serde_json::to_vec(self)?.len() <= MAX_MANIFEST,
            "插件清单过大"
        );
        let mut required = BTreeSet::new();
        match &self.content {
            Content::Theme { colors } => {
                themes::Palette::imported(colors)?;
            }
            Content::Language { base, messages } => {
                ensure!(
                    locale::index(base).is_some() && !messages.is_empty() && messages.len() <= 256,
                    "语言包需要有效的基础语言和翻译"
                );
                for (key, value) in messages {
                    ensure!(
                        locale::customizable(key) && printable(value, 64),
                        "语言包包含受保护的操作文案或无效字符"
                    );
                }
            }
            Content::Panel { sections } => {
                ensure!(
                    !sections.is_empty()
                        && sections.len() <= 6
                        && sections.iter().collect::<BTreeSet<_>>().len() == sections.len(),
                    "检视面板需要互不重复的组件"
                );
                for s in sections {
                    required.insert(match s {
                        Section::Sessions | Section::Usage => Permission::Observe,
                        _ => Permission::Read,
                    });
                }
            }
            Content::Adapter { tool } => required.extend(tool.permissions()),
        }
        ensure!(
            self.permissions.len() == required.len()
                && self.permissions.iter().copied().collect::<BTreeSet<_>>() == required,
            "插件声明的权限与实际能力不一致"
        );
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    pub package: Package,
    digest: String,
    pub enabled: bool,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub theme: usize,
    #[serde(default)]
    pub follow_system: bool,
    #[serde(default)]
    pub day_theme: Option<usize>,
    #[serde(default)]
    pub night_theme: Option<usize>,
    #[serde(with = "locale::preference")]
    pub language: usize,
    #[serde(default)]
    pub follow_system_language: bool,
    pub custom_theme: Option<String>,
    pub custom_language: Option<String>,
    pub installed: BTreeMap<String, Installed>,
}
impl Settings {
    pub fn choose_language(&mut self, language: Option<usize>) {
        self.custom_language = None;
        self.follow_system_language = language.is_none();
        if let Some(index) = language {
            self.language = index;
        }
    }

    pub fn language_packs(&self) -> impl Iterator<Item = &Package> {
        self.installed.values().filter_map(|p| {
            (p.enabled && matches!(p.package.content, Content::Language { .. }))
                .then_some(&p.package)
        })
    }

    pub fn palette_index(&self, light: bool) -> usize {
        let remembered = if light {
            self.day_theme
        } else {
            self.night_theme
        };
        remembered.unwrap_or_else(|| {
            if themes::THEMES[self.theme].1.light == light {
                self.theme
            } else if light {
                8
            } else {
                0
            }
        })
    }
    pub fn effective_theme(&self) -> usize {
        if self.follow_system {
            self.palette_index(themes::system_light())
        } else {
            self.theme
        }
    }
    pub fn remember_theme(&mut self, index: usize) {
        if themes::THEMES[index].1.light {
            self.day_theme = Some(index)
        } else {
            self.night_theme = Some(index)
        }
    }
    pub fn choose_theme(&mut self, index: usize) {
        if !self.follow_system {
            self.remember_theme(self.theme);
        }
        self.remember_theme(index);
        self.custom_theme = None;
        self.theme = index;
        self.follow_system = false;
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.theme < themes::THEMES.len()
                && self.language < locale::LANGUAGES.len()
                && self
                    .day_theme
                    .is_none_or(|i| themes::THEMES.get(i).is_some_and(|t| t.1.light))
                && self
                    .night_theme
                    .is_none_or(|i| themes::THEMES.get(i).is_some_and(|t| !t.1.light))
                && self.installed.len() <= MAX_PACKAGES,
            "扩展设置超出限制"
        );
        for (key, item) in &self.installed {
            item.package.validate()?;
            ensure!(
                *key == item.package.id && item.package.digest() == item.digest,
                "已安装的插件清单已变化，请重新授权"
            );
        }
        if let Some(id) = &self.custom_theme {
            ensure!(
                matches!(
                    self.enabled(id).map(|p| &p.content),
                    Some(Content::Theme { .. })
                ),
                "主题不可用"
            );
        }
        if let Some(id) = &self.custom_language {
            ensure!(
                matches!(
                    self.enabled(id).map(|p| &p.content),
                    Some(Content::Language { .. })
                ),
                "语言包不可用"
            );
        }
        Ok(())
    }
    pub fn enabled(&self, id: &str) -> Option<&Package> {
        self.installed
            .get(id)
            .filter(|p| p.enabled)
            .map(|p| &p.package)
    }
    pub fn install(&mut self, pkg: Package, granted: &str) -> Result<()> {
        pkg.validate()?;
        ensure!(pkg.digest() == granted, "插件内容已变化，请重新确认");
        let id = pkg.id.clone();
        ensure!(
            self.installed.contains_key(&id) || self.installed.len() < MAX_PACKAGES,
            "最多安装 64 个插件"
        );
        self.disable(&id);
        self.installed.insert(
            id.clone(),
            Installed {
                package: pkg,
                digest: granted.into(),
                enabled: true,
            },
        );
        self.select(&id)?;
        Ok(())
    }
    pub fn select(&mut self, id: &str) -> Result<()> {
        let pkg = self.enabled(id).context("插件未启用")?;
        match &pkg.content {
            Content::Theme { .. } => {
                self.follow_system = false;
                self.custom_theme = Some(id.into());
            }
            Content::Language { .. } => self.custom_language = Some(id.into()),
            _ => {}
        }
        Ok(())
    }
    pub fn disable(&mut self, id: &str) {
        if let Some(entry) = self.installed.get_mut(id) {
            entry.enabled = false;
        }
        if self.custom_theme.as_deref() == Some(id) {
            self.custom_theme = None;
        }
        if self.custom_language.as_deref() == Some(id) {
            self.custom_language = None;
        }
    }
    pub fn remove(&mut self, id: &str) {
        self.disable(id);
        self.installed.remove(id);
    }
    pub fn apply(&self) {
        let palette = self
            .custom_theme
            .as_deref()
            .and_then(|id| self.enabled(id))
            .and_then(|p| match &p.content {
                Content::Theme { colors } => themes::Palette::imported(colors).ok(),
                _ => None,
            });
        themes::activate(palette.unwrap_or(themes::THEMES[self.effective_theme()].1));
        if let Some(Content::Language { base, messages }) = self
            .custom_language
            .as_deref()
            .and_then(|id| self.enabled(id))
            .map(|p| &p.content)
        {
            locale::activate(locale::index(base).unwrap_or_default(), messages.clone());
        } else {
            let language = if self.follow_system_language {
                locale::system_language()
            } else {
                self.language
            };
            locale::activate(language, BTreeMap::new());
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let settings: Self =
            serde_json::from_slice(&read(path, MAX_STORE)?).context("无法解析扩展设置")?;
        settings.validate()?;
        Ok(settings)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let mut file = tempfile::NamedTempFile::new_in(path.parent().context("扩展目录不可用")?)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= limit as u64,
        "只允许读取限额内的普通文件"
    );
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts.open(path)?;
    ensure!(file.metadata()?.is_file(), "插件文件无效");
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "插件清单过大");
    Ok(bytes)
}

pub fn catalog() -> Vec<Package> {
    let bundled: Vec<Package> =
        serde_json::from_str(include_str!("../assets/extensions/catalog.json"))
            .expect("bundled extensions");
    debug_assert!(bundled.iter().all(|p| p.validate().is_ok()));
    bundled
}

/// Accept one explicitly chosen local JSON manifest, a JSON catalog array or
/// a directory of manifests. Never recurse, fetch URLs, or follow file links.
pub fn import(path: &Path) -> Result<Vec<Package>> {
    ensure!(path.is_absolute(), "请输入插件目录或清单的绝对路径");
    let meta = path.symlink_metadata()?;
    let mut files: Vec<PathBuf> = Vec::new();
    if meta.is_dir() {
        for (index, entry) in fs::read_dir(path)?.enumerate() {
            ensure!(index < 1024, "请使用仅包含插件清单的小型目录");
            let candidate = entry?.path();
            if candidate.extension().is_some_and(|s| s == "json") {
                ensure!(files.len() < MAX_PACKAGES, "目录最多允许 64 份插件清单");
                files.push(candidate);
            }
        }
        files.sort();
    } else if meta.is_file() && path.extension().is_some_and(|s| s == "json") {
        files.push(path.into());
    } else {
        bail!("请选择普通 JSON 文件或目录");
    }
    let mut items = Vec::new();
    let mut ids = BTreeSet::new();
    for path in files {
        let bytes = read(&path, MAX_MANIFEST)?;
        let data: Vec<Package> = if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[') {
            serde_json::from_slice(&bytes)?
        } else {
            vec![serde_json::from_slice(&bytes)?]
        };
        for pkg in data {
            ensure!(
                items.len() < MAX_PACKAGES
                    && !pkg.id.starts_with("stars.")
                    && ids.insert(pkg.id.clone()),
                "插件 ID 重复、保留或条目过多"
            );
            pkg.validate()?;
            items.push(pkg);
        }
    }
    ensure!(!items.is_empty(), "未找到插件清单");
    Ok(items)
}

#[cfg(test)]
mod tests;
