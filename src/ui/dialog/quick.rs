//! Quick launcher selection stays in preset coordinates as the search narrows.
use super::*;

#[cfg(test)]
mod tests;

// Left to right on each arc. Only the first arc owns number shortcuts.
pub(super) const PAGE_SIZE: usize = 10;
pub(super) const PAGE_COUNT: usize = AGENTS.len().div_ceil(PAGE_SIZE);
const ORDER: [usize; AGENTS.len()] = [7, 6, 2, 1, 0, 3, 4, 5, 8, 9, 10, 11, 12, 13];

fn arc(page: usize) -> &'static [usize] {
    let start = page * PAGE_SIZE;
    &ORDER[start..(start + PAGE_SIZE).min(ORDER.len())]
}

pub(super) struct Selection {
    query: String,
    index: usize,
    search: bool,
}

impl Workspace {
    // Program and worktree dialogs share the workspace input buffer.
    // Keep the search and selected node until their own forms are finished.
    pub(super) fn save_launcher(&mut self, next: &Dialog) {
        match (&self.dialog.active, next) {
            (Some(Dialog::Quick), Dialog::Trees | Dialog::Programs) => {
                self.dialog.origin = Some(Selection {
                    query: std::mem::take(&mut self.dialog.query),
                    index: self.dialog.index,
                    search: self.dialog.quick_search,
                });
            }
            (Some(Dialog::Trees), Dialog::Create) => {}
            _ => self.dialog.origin = None,
        }
    }

    pub(in crate::ui) fn dismiss_dialog(&mut self) {
        self.marked.clear();
        let current = self.dialog.active.take();
        if let Some(saved) = self.dialog.origin.take()
            && matches!(
                current,
                Some(Dialog::Trees | Dialog::Create | Dialog::Programs)
            )
        {
            self.dialog.active = Some(Dialog::Quick);
            self.dialog.query = saved.query;
            self.dialog.index = saved.index;
            self.dialog.quick_search = saved.search;
            self.dialog.quick_hovered = false;
        }
    }

    pub(super) fn reset_quick_search(&mut self) {
        self.dialog.quick_search = false;
        self.dialog.query.clear();
        self.dialog.index = self.quick_default();
    }

    pub(in crate::ui) fn quick_default(&self) -> usize {
        if self.launch_target().is_some() {
            let agent = self
                .project
                .as_ref()
                .and_then(|project| {
                    self.bots
                        .project_bot(self.workspace.project_root(&project.root))
                })
                .map_or(self.settings.prefs.default_agent.as_str(), |bot| {
                    bot.agent.as_str()
                });
            return AGENTS.iter().position(|p| p.id == agent).unwrap_or(0);
        }
        AGENTS
            .iter()
            .enumerate()
            .filter(|(_, p)| self.launcher.available.contains(&p.id))
            .min_by_key(|(_, p)| p.id != self.settings.prefs.default_agent)
            .map_or(0, |(index, _)| index)
    }

    fn quick_agent(&self, index: usize) -> Option<&'static Preset> {
        let query = self.dialog.query.trim().as_bytes();
        AGENTS.get(index).filter(|agent| {
            query.is_empty()
                || std::iter::once(agent.name)
                    .chain(agent.commands().iter().copied())
                    .any(|s| {
                        s.as_bytes()
                            .windows(query.len())
                            .any(|part| part.eq_ignore_ascii_case(query))
                    })
        })
    }

    pub(in crate::ui) fn quick_matches(&self, index: usize) -> bool {
        self.quick_agent(index).is_some()
    }

    pub(super) fn quick_enabled(&self, index: usize) -> bool {
        !self.launcher.loading_project && self.marked.is_empty() && self.quick_matches(index)
    }

    pub(in crate::ui) fn quick_action(&self, index: usize) -> Option<Act> {
        if !self.quick_enabled(index) {
            return None;
        }
        let agent = AGENTS[index];
        let target = self.launch_target();
        Some(if self.project.is_none() {
            Act::Open
        } else if target.is_some() || self.launcher.available.contains(&agent.id) {
            Self::launch_on(target, agent.id)
        } else {
            Act::Modal(Dialog::Programs)
        })
    }

    pub(in crate::ui) fn quick_select(&mut self, index: usize, cx: &mut Cx) {
        if self.dialog.index != index && self.quick_matches(index) {
            self.dialog.index = index;
            cx.notify();
        }
    }

    pub(in crate::ui) fn quick_focus(&mut self, cx: &mut Cx) {
        self.dialog.quick_search = true;
        cx.notify();
    }

    pub(in crate::ui) fn quick_clear(&mut self, cx: &mut Cx) {
        self.marked.clear();
        self.reset_quick_search();
        cx.notify();
    }

    pub(in crate::ui) fn quick_text(&mut self, text: &str) {
        let remaining = 64usize.saturating_sub(self.dialog.query.chars().count());
        self.dialog
            .query
            .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
        self.dialog.quick_search = true;
        self.sync_quick_selection();
    }

    fn sync_quick_selection(&mut self) {
        if !self.quick_matches(self.dialog.index)
            && let Some(index) = (0..AGENTS.len())
                .filter(|&i| self.quick_matches(i))
                .min_by_key(|&i| !self.launcher.available.contains(&AGENTS[i].id))
        {
            self.dialog.index = index;
        }
    }

    // Derive the page from the selection so searches, saved dialogs and
    // arrow keys always show the exact preset that Enter would launch.
    pub(super) fn quick_arc(&self) -> &'static [usize] {
        arc(self.dialog.index / PAGE_SIZE)
    }

    pub(super) fn quick_page_target(&self, previous: bool) -> Option<usize> {
        let current = self.dialog.index / PAGE_SIZE;
        (1..PAGE_COUNT).find_map(|offset| {
            let step = if previous {
                PAGE_COUNT - offset
            } else {
                offset
            };
            arc((current + step) % PAGE_COUNT)
                .iter()
                .copied()
                .filter(|&i| self.quick_matches(i))
                .min_by_key(|&i| !self.launcher.available.contains(&AGENTS[i].id))
        })
    }

    pub(super) fn step_quick(&mut self, previous: bool) {
        let Some(start) = ORDER.iter().position(|&i| i == self.dialog.index) else {
            return;
        };
        let n = ORDER.len();
        for step in 1..n {
            let offset = if previous { n - step } else { step };
            let next = ORDER[(start + offset) % n];
            if self.quick_matches(next) {
                self.dialog.index = next;
                break;
            }
        }
    }

    pub(in crate::ui) fn quick_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let m = key.modifiers;
        // On non-US layouts the physical number row can produce other text.
        let typed = key.key_char.as_deref().unwrap_or(&key.key);
        match key.key.as_str() {
            "left" | "up" => self.step_quick(true),
            "right" | "down" => self.step_quick(false),
            "pageup" | "pagedown" => {
                if let Some(index) = self.quick_page_target(key.key == "pageup") {
                    self.quick_select(index, cx);
                }
            }
            "k" if m == Modifiers::secondary_key() => self.quick_focus(cx),
            "u" if m.control => self.quick_clear(cx),
            "backspace" => {
                self.dialog.query.pop();
                if m.secondary() || self.dialog.query.is_empty() {
                    self.quick_clear(cx);
                } else {
                    self.sync_quick_selection();
                }
            }
            _ if !self.dialog.quick_search
                && m == Modifiers::none()
                && let [digit @ b'0'..=b'9'] = typed.as_bytes() =>
            {
                self.dialog.index = usize::from((digit - b'0' + 9) % 10);
                self.apply(Act::Submit, window, cx);
            }
            _ => return false,
        }
        true
    }
}
