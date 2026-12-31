//! Private, per-user desktop preferences. Session records and extension grants
//! remain in their existing stores and are never erased by a page reset.
use super::*;
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Layout {
    sidebar_mode: Option<layout::SidebarMode>,
    drawer: Option<bool>,
    sidebar_width: f32,
    drawer_width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::ui) struct Preferences {
    pub ui_font: String,
    pub ui_size: u8,
    pub background: background::Options,
    pub terminal: crate::terminal_settings::TerminalSettings,
    pub default_agent: String,
    pub notifications: notifications::Notifications,
    pub shortcuts: shortcuts::Shortcuts,
    pub restore: bool,
    pub confirm_quit: bool,
    layout: Layout,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            ui_font: String::new(),
            ui_size: typography::DEFAULT_SIZE,
            background: Default::default(),
            terminal: Default::default(),
            default_agent: "codex".into(),
            notifications: Default::default(),
            shortcuts: Default::default(),
            restore: true,
            confirm_quit: true,
            layout: Layout::default(),
        }
    }
}

const MAX_BYTES: u64 = 256 * 1024;
impl Preferences {
    fn normalize(&mut self) {
        self.ui_size = self
            .ui_size
            .clamp(typography::MIN_SIZE, typography::MAX_SIZE);
        if self.ui_font.len() > 256 || self.ui_font.chars().any(char::is_control) {
            self.ui_font.clear();
        }
        if !crate::agents::is_agent(&self.default_agent) {
            self.default_agent = Self::default().default_agent;
        }
        self.background.intensity = self.background.intensity.min(100);
        self.terminal.normalize();
        self.layout.sidebar_width = layout::Panel::Sidebar.normalize(self.layout.sidebar_width);
        self.layout.drawer_width = layout::Panel::Drawer.normalize(self.layout.drawer_width);
        if !self.restore {
            self.layout = Layout::default();
        }
    }

    pub(super) fn load(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let metadata = path.symlink_metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= MAX_BYTES,
            "设置文件无效".ui_text()
        );
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let mut bytes = Vec::new();
        options
            .open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_BYTES, "设置文件过大".ui_text());
        let mut next: Self = serde_json::from_slice(&bytes).context("无法读取设置".ui_text())?;
        next.normalize();
        Ok(next)
    }
    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().context("设置目录不可用".ui_text())?)?;
        let bytes = serde_json::to_vec_pretty(self)?;
        ensure!(bytes.len() as u64 <= MAX_BYTES, "设置文件过大".ui_text());
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

pub(super) fn path() -> Result<PathBuf> {
    Ok(crate::store::Store::directory()?.join("preferences.json"))
}

pub(in crate::ui) fn restore_recent() -> bool {
    path()
        .and_then(|p| Preferences::load(&p))
        .is_ok_and(|p| p.restore)
}

impl Workspace {
    pub(in crate::ui) fn init_settings(&mut self, cx: &mut Cx) {
        let p = &mut self.settings.prefs;
        if !self.settings.fonts.contains(&p.ui_font) {
            p.ui_font.clear();
        }
        if !self.settings.fonts.contains(&p.terminal.font_family) {
            p.terminal.font_family.clear();
        }
        if p.restore {
            self.layout.sidebar_mode = p.layout.sidebar_mode;
            self.layout.drawer = p.layout.drawer;
            self.layout.sidebar_width = p.layout.sidebar_width;
            self.layout.drawer_width = p.layout.drawer_width;
        }
        typography::activate(p.ui_size, &p.ui_font, &self.settings.fonts);
        self.sync_terminal_style(cx);
    }

    pub(in crate::ui) fn remember_layout(&mut self) {
        if !self.settings.prefs.restore
            || self.settings.failure.is_some()
            || self.settings.read_only
            || self.panes.parent.is_some()
        {
            return;
        }
        let layout = Layout {
            sidebar_mode: self.layout.sidebar_mode,
            drawer: self.layout.drawer,
            sidebar_width: self.layout.sidebar_width,
            drawer_width: self.layout.drawer_width,
        };
        if layout != self.settings.prefs.layout {
            let mut next = self.settings.prefs.clone();
            next.layout = layout;
            match self.settings.persist(&next) {
                Ok(()) => self.settings.prefs = next,
                Err(err) => self.error = Some(crate::redaction::redact(&format!("{err:#}"))),
            }
        }
    }

    pub(in crate::ui) fn change_prefs(
        &mut self,
        cx: &mut Cx,
        change: impl FnOnce(&mut Preferences),
    ) {
        let mut next = self.settings.prefs.clone();
        change(&mut next);
        next.normalize();
        if let Err(error) = self.settings.persist(&next) {
            self.settings.failure = Some(crate::redaction::redact(&format!("{error:#}")));
            self.error = self.settings.failure.clone();
            cx.notify();
            return;
        }
        self.settings.failure = None;
        let terminal_changed = next.terminal != self.settings.prefs.terminal;
        if next.ui_size != self.settings.prefs.ui_size
            || next.ui_font != self.settings.prefs.ui_font
        {
            typography::activate(next.ui_size, &next.ui_font, &self.settings.fonts);
        }
        self.settings.prefs = next;
        if terminal_changed {
            self.apply_terminal_settings(cx);
        }
        for window in self.panes.windows.values() {
            let _ = window.update(cx, |w, _, cx| {
                w.settings.prefs = self.settings.prefs.clone();
                if terminal_changed {
                    w.sync_terminal_style(cx);
                }
                cx.notify();
            });
        }
        cx.refresh_windows();
    }
}
impl State {
    pub(super) fn persist(&self, prefs: &Preferences) -> Result<()> {
        ensure!(
            !self.read_only,
            "无法读取 preferences.json。请修复文件并重启 Stars。".ui_text()
        );
        if let Some(path) = &self.path {
            prefs.save(path)?;
        } else if !cfg!(test) {
            anyhow::bail!("应用数据目录不可用".ui_text());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::MAX_BYTES;
    use super::Preferences;
    #[test]
    fn atomic_roundtrip_and_bounded_input() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("preferences.json");
        let mut prefs = Preferences::load(&file).unwrap();
        prefs.default_agent = "claude".into();
        prefs.terminal.font_size = 17;
        prefs.layout.drawer = Some(false);
        prefs.save(&file).unwrap();
        assert_eq!(Preferences::load(&file).unwrap(), prefs);
        std::fs::write(
            &file,
            br#"{"ui_size":255,"background":{"intensity":255},"default_agent":"../invalid","terminal":{"font_size":0}}"#,
        )
        .unwrap();
        let p = Preferences::load(&file).unwrap();
        assert_eq!(p.background.intensity, 100);
        assert_eq!(
            (p.ui_size, p.default_agent.as_str(), p.terminal.font_size),
            (19, "codex", 10)
        );
        std::fs::write(&file, b"{").unwrap();
        assert!(Preferences::load(&file).is_err());
        std::fs::write(&file, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(Preferences::load(&file).is_err());
    }
}
