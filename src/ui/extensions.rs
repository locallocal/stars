//! Installation approvals are bound to one manifest, and adapter execution
//! requires a second confirmation independent of installation.
use super::*;
use crate::extensions::{
    self as library, Content, Invocation, Package, Settings, locale::translate,
};

mod inspector;
mod market;
mod preferences;
mod search;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Installed,
    Market,
}

#[derive(Clone)]
pub(super) enum Action {
    Open(Page),
    ClearSearch,
    Permissions(String),
    Import,
    Browse,
    Install(String),
    Disable(String),
    Remove(String),
    Use(String),
    Run(String),
    Confirm,
    Cancel,
    DismissOutput,
    DismissNotice,
}
enum Approval {
    Install(Box<Package>, String, Page),
    Permissions(String),
    Remove(String),
    Run(String, Invocation),
}
pub(super) struct State {
    pub(super) settings: Settings,
    path: Option<PathBuf>,
    pub(super) read_only: bool,
    catalog: Vec<Package>,
    page: Page,
    pub(super) scroll: ScrollHandle,
    query: chat::Editor,
    searching: bool,
    approval: Option<Approval>,
    active_panel: Option<String>,
    working: bool,
    output: Option<String>,
    import_notice: bool,
}
impl Default for State {
    fn default() -> Self {
        #[cfg(test)]
        let path: Option<PathBuf> = None;
        #[cfg(not(test))]
        let path = crate::store::Store::directory()
            .map(|dir| dir.join("extensions.json"))
            .ok();
        Self::from_path(path)
    }
}
impl State {
    pub(super) fn from_path(path: Option<PathBuf>) -> Self {
        let (settings, read_only) = match path.as_deref().map(Settings::load).transpose() {
            Ok(loaded) => (loaded.unwrap_or_default(), false),
            Err(_) => (Settings::default(), true),
        };
        settings.apply();
        Self {
            settings,
            path,
            read_only,
            catalog: library::catalog(),
            page: Page::default(),
            scroll: ScrollHandle::new(),
            query: Default::default(),
            searching: false,
            approval: None,
            active_panel: None,
            working: false,
            output: None,
            import_notice: false,
        }
    }

    pub(super) fn reset_view(&mut self) {
        self.show(Page::Installed);
    }

    fn show(&mut self, page: Page) {
        self.import_notice = false;
        self.page = page;
        self.approval = None;
        self.searching = false;
        self.query = Default::default();
        self.scroll.set_offset(Point::default());
    }

    // Re-enabling a disabled add-on must never install a different manifest
    // from a newly imported catalog, even when the ids are identical.
    fn package(&self, source: Page, id: &str) -> Option<&Package> {
        match source {
            Page::Installed => self.settings.installed.get(id).map(|entry| &entry.package),
            Page::Market => self.catalog.iter().find(|p| p.id == id),
        }
    }
}

impl Workspace {
    pub(super) fn apply_appearance(&mut self, cx: &mut App) {
        let previous = library::locale::active_index();
        self.extensions.settings.apply();
        if previous != library::locale::active_index() {
            self.language_changed(cx);
        }
        cx.refresh_windows();
    }

    pub(super) fn language_changed(&mut self, cx: &App) {
        application::set_menus(cx);
        #[cfg(target_os = "macos")]
        self.send(Cmd::PreviewLanguage(library::locale::active_index()));
    }

    pub(super) fn save_extensions(&mut self, next: Settings, cx: &mut App) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.extensions.read_only,
            "无法读取 extensions.json。请修复文件并重启 Stars。".ui_text()
        );
        if let Some(path) = &self.extensions.path {
            next.save(path)?;
        } else if !cfg!(test) {
            anyhow::bail!("应用数据目录不可用".ui_text());
        }
        self.extensions.settings = next;
        self.apply_appearance(cx);
        Ok(())
    }

    pub(super) fn extensions_field(&mut self, a: Action, value: String, cx: &mut Cx) {
        self.dialog.active = None;
        if matches!(a, Action::Import) {
            self.load_extensions(PathBuf::from(value.trim()), cx);
        }
        cx.notify();
    }

    fn load_extensions(&mut self, path: PathBuf, cx: &mut Cx) {
        if self.extensions.working {
            self.error = Some("请等待当前操作完成".ui_text().to_string());
            return;
        }
        self.extensions.working = true;
        let read = cx.background_spawn(async move { library::import(&path) });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |w, cx| {
                let state = &mut w.extensions;
                state.working = false;
                match result {
                    Ok(packages) => {
                        state.catalog = packages;
                        state.catalog.extend(library::catalog());
                        if state.approval.is_none() {
                            state.show(Page::Market);
                            state.import_notice = true;
                        }
                    }
                    Err(e) => w.error = Some(crate::redaction::redact(&format!("{e:#}"))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn extensions_action(&mut self, a: Action, cx: &mut Cx) {
        if let Err(err) = self.extension_change(a, cx) {
            self.error = Some(crate::redaction::redact(&format!("{err:#}")));
        }
        cx.notify();
    }
    fn extension_change(&mut self, action: Action, cx: &mut Cx) -> anyhow::Result<()> {
        use self::Action::*;
        use anyhow::{Context as _, ensure};
        self.settings.searching = false;
        self.extensions.blur_search();
        self.marked.clear();
        if !matches!(action, Confirm) {
            self.extensions.approval = None;
        }
        match action {
            Open(page) => {
                if !self.showing_extensions() {
                    self.open_settings_page(settings::Page::Extensions);
                }
                self.extensions.show(page);
            }
            ClearSearch => {
                self.extensions.query = Default::default();
                self.extensions.searching = true;
                self.extensions.scroll.set_offset(Point::default());
            }
            Permissions(id) => {
                ensure!(
                    self.extensions.settings.installed.contains_key(&id),
                    "插件不可用".ui_text()
                );
                self.extensions.approval = Some(Approval::Permissions(id));
            }
            Cancel => (),
            DismissOutput => self.extensions.output = None,
            DismissNotice => self.extensions.import_notice = false,
            Import => self.field(
                &"社区插件目录或 JSON 路径".ui_text(),
                "",
                Field::Extensions(Import),
            ),
            Browse => {
                let choice = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: true,
                    multiple: false,
                    prompt: Some("导入社区目录".ui_text()),
                });
                cx.spawn(async move |this, cx| {
                    let choice = choice.await;
                    let _ = this.update(cx, |w, cx| {
                        match choice {
                            Ok(Ok(Some(paths))) => {
                                if let Some(p) = paths.first() {
                                    w.load_extensions(p.clone(), cx);
                                }
                            }
                            Ok(Err(err)) => w.error = Some(err.to_string()),
                            _ => (),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Install(id) => {
                let source = self.extensions.page;
                let p = self
                    .extensions
                    .package(source, &id)
                    .context("插件不可用".ui_text())?
                    .clone();
                let digest = p.digest();
                self.extensions.approval = Some(Approval::Install(Box::new(p), digest, source));
            }
            Disable(id) => {
                let mut next = self.extensions.settings.clone();
                next.disable(&id);
                self.save_extensions(next, cx)?;
                self.extensions.output = None;
                self.validate_extension_panel();
            }
            Remove(id) => {
                self.extensions.approval = Some(Approval::Remove(id));
            }
            Use(id) => {
                let package = self
                    .extensions
                    .settings
                    .enabled(&id)
                    .context("插件未启用".ui_text())?;
                match package.content {
                    Content::Panel { .. } => {
                        self.extensions.active_panel = Some(id);
                        if self.deck != Some(Deck::ProjectHome) {
                            self.route_deck(None);
                        }
                        self.dialog.active = None;
                        self.open_tab(InspectorTab::Extension);
                    }
                    Content::Adapter { .. } => return self.extension_change(Run(id), cx),
                    _ => {
                        let mut next = self.extensions.settings.clone();
                        next.select(&id)?;
                        self.save_extensions(next, cx)?;
                    }
                }
            }
            Run(id) => {
                if !self.showing_extensions() {
                    self.open_settings_page(settings::Page::Extensions);
                }
                ensure!(!self.extensions.working, "请等待当前操作完成".ui_text());
                let Some(Content::Adapter { tool }) =
                    self.extensions.settings.enabled(&id).map(|p| &p.content)
                else {
                    anyhow::bail!("适配器未授权".ui_text())
                };
                let invocation = tool.plan(self.project.as_ref().map(|p| p.root.as_path()))?;
                self.extensions.approval = Some(Approval::Run(id, invocation));
            }
            Confirm => {
                let Some(approval) = self.extensions.approval.take() else {
                    return Ok(());
                };
                match approval {
                    Approval::Permissions(_) => (),
                    Approval::Install(pkg, digest, source) => {
                        ensure!(
                            self.extensions.package(source, &pkg.id) == Some(&pkg),
                            "插件已变化，请重新授权".ui_text()
                        );
                        let mut next = self.extensions.settings.clone();
                        next.install(*pkg, &digest)?;
                        self.save_extensions(next, cx)?;
                        if source == Page::Market {
                            self.extensions.show(Page::Installed);
                        }
                        self.validate_extension_panel();
                    }
                    Approval::Remove(id) => {
                        let mut next = self.extensions.settings.clone();
                        next.remove(&id);
                        self.save_extensions(next, cx)?;
                        self.extensions.output = None;
                        self.validate_extension_panel();
                    }
                    Approval::Run(id, invocation) => {
                        ensure!(!self.extensions.working, "请等待当前操作完成".ui_text());
                        let Some(Content::Adapter { tool }) =
                            self.extensions.settings.enabled(&id).map(|p| &p.content)
                        else {
                            anyhow::bail!("适配器未授权".ui_text())
                        };
                        ensure!(
                            tool.plan(self.project.as_ref().map(|p| p.root.as_path()))?
                                == invocation,
                            "目标已变化，请重新确认".ui_text()
                        );
                        self.extensions.working = true;
                        self.extensions.output = None;
                        self.extensions.scroll.set_offset(Point::default());
                        let task = cx.background_spawn(async move { invocation.execute() });
                        cx.spawn(async move |this, cx| {
                            let result = task.await;
                            let _ = this.update(cx, |w, cx| {
                                w.extensions.working = false;
                                if w.extensions.settings.enabled(&id).is_some() {
                                    match result {
                                        Ok(s) => w.extensions.output = Some(s),
                                        Err(e) => {
                                            w.error =
                                                Some(crate::redaction::redact(&format!("{e:#}")))
                                        }
                                    }
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
