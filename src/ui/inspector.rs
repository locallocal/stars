//! File navigation state and responses from the project worker.
mod context;
mod editor;
mod pointer;
mod preview;
mod refresh;
mod selection;
pub(super) mod syntax;
mod tree;
use super::*;
pub(super) use context::popup_point;
pub(super) use editor::FileAction;
use std::cell::OnceCell;

#[derive(Default)]
pub(super) struct State {
    drafts: HashMap<(PathBuf, String), (Preview, UniformListScrollHandle)>,
    pub(super) pinned: HashMap<i64, (Preview, UniformListScrollHandle)>,
    pub(super) notes: Vec<crate::notes::Note>,
    pub(super) note_ui: notes::NoteUi,
    pub(super) address: String,
    pub(super) picked: Option<String>,
    pub(super) expanded: HashSet<String>,
    pub(super) tree: Vec<Entry>,
    pub(super) file_scroll: UniformListScrollHandle,
    pub(super) preview: Option<Preview>,
    pub(super) preview_scroll: UniformListScrollHandle,
    pub(super) pending: Option<(String, bool)>,
    refreshing: bool,
    pub(super) tab: InspectorTab,
    // Prompts, browser and extensions can temporarily cover the same tree.
    tree_tab: InspectorTab,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InspectorTab {
    #[default]
    Files,
    Diff,
    Prompts,
    Browser,
    Extension,
}

pub(super) struct Preview {
    pub(super) path: String,
    pub(super) diff: bool,
    pub(super) lines: Arc<Vec<String>>,
    pub(super) diff_rows: Option<Arc<crate::notes::DiffRows>>,
    pub(super) widest: usize,
    syntax: Rc<OnceCell<syntax::Syntax>>,
    selection: selection::Selection,
    pointer: pointer::Pointer,
    editor: Option<Box<selection::Document>>,
    opening: Option<Rc<()>>,
}

impl Preview {
    // The parser only sees the already redacted preview. A refresh creates a
    // new cache even when the path stays the same. Pinned panes keep theirs.
    pub(super) fn highlight(&self, cx: &mut Cx) {
        let path = self.path.clone();
        let lines = self.lines.clone();
        let rows = self.diff_rows.clone();
        let cache = Rc::downgrade(&self.syntax);
        let parse = cx
            .background_spawn(async move { syntax::Syntax::parse(&path, &lines, rows.as_deref()) });
        cx.spawn(async move |this, cx| {
            let syntax = parse.await;
            if let Some(cache) = cache.upgrade() {
                let _ = cache.set(syntax);
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }
}

impl State {
    fn is_diff(&self) -> bool {
        self.tree_tab == InspectorTab::Diff
    }

    pub(super) fn close_extension(&mut self) {
        if self.tab == InspectorTab::Extension {
            self.tab = self.tree_tab;
        }
    }

    pub(super) fn reset_project(&mut self) {
        self.notes.clear();
        self.note_ui = Default::default();
        self.picked = None;
        self.address.clear();
        self.expanded.clear();
        self.tree.clear();
        self.file_scroll = UniformListScrollHandle::new();
        self.pending = None;
        self.park_preview();
    }

    /// An older worker response must not replace the current file or mode.
    pub(super) fn accept_preview(&mut self, path: String, diff: bool, contents: &str) -> bool {
        if !self
            .pending
            .as_ref()
            .is_some_and(|(file, mode)| file == &path && *mode == diff)
        {
            return false;
        }
        self.pending = None;
        self.park_preview();
        self.preview = Some(PreviewContents::parse(contents, diff).into_preview(path));
        self.preview_scroll = UniformListScrollHandle::new();
        true
    }
}

// Line measurement and diff parsing can run off-thread. Only the view owns GPUI state.
struct PreviewContents {
    lines: Arc<Vec<String>>,
    widest: usize,
    diff_rows: Option<Arc<crate::notes::DiffRows>>,
    selection: selection::Selection,
}

impl PreviewContents {
    fn parse(contents: &str, diff: bool) -> Self {
        let lines = Arc::new(contents.lines().map(str::to_owned).collect::<Vec<_>>());
        let widest = lines
            .iter()
            .enumerate()
            .max_by_key(|(_, line)| preview::display_width(line))
            .map_or(0, |(i, _)| i);
        Self {
            diff_rows: diff.then(|| Arc::new(crate::notes::DiffRows::parse(&lines))),
            selection: selection::Selection::new(contents),
            lines,
            widest,
        }
    }

    fn into_preview(self, path: String) -> Preview {
        Preview {
            path,
            diff: self.diff_rows.is_some(),
            diff_rows: self.diff_rows,
            selection: self.selection,
            lines: self.lines,
            widest: self.widest,
            syntax: Default::default(),
            pointer: Default::default(),
            editor: None,
            opening: None,
        }
    }
}

impl Workspace {
    pub(super) fn open_tab(&mut self, tab: InspectorTab) {
        self.layout.drawer = Some(true);
        self.inspector.tab = tab;
        if matches!(tab, InspectorTab::Files | InspectorTab::Diff) {
            self.inspector.tree_tab = tab;
            self.inspector.file_scroll = UniformListScrollHandle::new();
            self.rebuild_tree();
        }
    }
}

#[derive(Clone)]
pub(super) struct Entry {
    path: String,
    depth: usize,
    dir: bool,
    change: Option<usize>,
}
impl Workspace {
    pub(super) fn rebuild_tree(&mut self) {
        self.inspector.tree.clear();
        let Some(project) = &self.project else { return };
        if self.inspector.is_diff() {
            self.inspector
                .tree
                .extend(project.changes.iter().enumerate().map(|(i, c)| Entry {
                    path: c.path.clone(),
                    depth: 0,
                    dir: false,
                    change: Some(i),
                }));
            return;
        }
        let mut seen = HashSet::new();
        let changes: std::collections::HashMap<_, _> = project
            .changes
            .iter()
            .enumerate()
            .map(|(i, c)| (c.path.as_str(), i))
            .collect();
        'files: for path in &project.files {
            let mut depth = 0;
            for (end, _) in path.match_indices('/') {
                let parent = &path[..end];
                if seen.insert(parent) {
                    self.inspector.tree.push(Entry {
                        path: parent.to_owned(),
                        depth,
                        dir: true,
                        change: None,
                    });
                }
                if !self.inspector.expanded.contains(parent) {
                    continue 'files;
                }
                depth += 1;
            }
            self.inspector.tree.push(Entry {
                path: path.clone(),
                depth,
                dir: false,
                change: changes.get(path.as_str()).copied(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn preview_requires_the_pending_path_and_mode_and_is_consumed_once() {
        let mut state = State {
            pending: Some(("src/lib.rs".into(), true)),
            ..State::default()
        };
        assert!(!state.accept_preview("src/main.rs".into(), true, "stale"));
        assert!(!state.accept_preview("src/lib.rs".into(), false, "stale"));
        assert!(state.preview.is_none());
        assert!(state.accept_preview("src/lib.rs".into(), true, "abcdef\n+\t世界\nlast"));
        assert!(!state.accept_preview("src/lib.rs".into(), true, "duplicate"));
        let preview = state.preview.as_ref().unwrap();
        assert!(preview.diff_rows.is_some());
        assert_eq!(preview.widest, 1);
        assert_eq!(preview.lines[1], "+\t世界");
        assert_eq!(preview.copy_text(), "abcdef\n+\t世界\nlast");

        state.pending = Some(("other".into(), false));
        state.reset_project();
        assert!(!state.accept_preview("other".into(), false, "stale"));
        assert!(state.preview.is_none());
    }
}
