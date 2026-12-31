//! The settings editor, command routing and inline hints share one keymap.
//! Store only overrides. A typed character (including IME output) is never a binding.
use super::*;
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum Binding {
    Jump,
    Quick,
    Runs,
    Dashboard,
    Open,
    Refresh,
    New,
    Shell,
    Cycle,
    Chat,
    Handoff,
    Review,
    Side,
    Drawer,
    Split,
    Stack,
    Detach,
    Close,
}

use self::Binding::*;
type Entry = (Binding, &'static str, &'static str);
const GROUPS: &[(&str, &[Entry])] = &[
    (
        "工作区",
        &[
            (Jump, "快速跳转", "secondary-k"),
            (Quick, "快速启动 Agent", "alt-space"),
            (Runs, "星阵编排", "secondary-m"),
            (Dashboard, "观星台", "secondary-shift-o"),
            (Open, "打开项目", "secondary-o"),
            // Ctrl+R belongs to reverse search in a terminal.
            (
                Refresh,
                "刷新项目",
                if cfg!(target_os = "macos") {
                    "secondary-r"
                } else {
                    "secondary-alt-r"
                },
            ),
        ],
    ),
    (
        "会话",
        &[
            (New, "新建会话", "secondary-n"),
            (Shell, "打开 Shell", "secondary-t"),
            (Cycle, "切换活跃会话", "secondary-."),
            (Chat, "Terminal ↔ Chat", "secondary-shift-j"),
            (Handoff, "阶段交接", "secondary-shift-h"),
            (Review, "跨 Agent 审查", "secondary-shift-r"),
        ],
    ),
    (
        "布局与窗口",
        &[
            (Side, "项目侧栏", "secondary-\\"),
            (Drawer, "文件与变更", "secondary-d"),
            (Split, "左右分屏", "secondary-shift-d"),
            (Stack, "上下分屏", "secondary-alt-shift-d"),
            (Detach, "移至独立窗口", "secondary-shift-w"),
            (Close, "关闭当前分屏、预览或会话", "secondary-w"),
        ],
    ),
];

type Keymap = BTreeMap<Binding, String>;

static DEFAULTS: LazyLock<Keymap> = LazyLock::new(|| {
    GROUPS
        .iter()
        .flat_map(|(_, entries)| entries.iter())
        .map(|&(binding, _, key)| (binding, Keystroke::parse(key).unwrap().unparse()))
        .collect()
});

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub(in crate::ui) struct Shortcuts {
    #[serde(deserialize_with = "read_bindings")]
    keys: Keymap,
}

fn canonical(k: &Keystroke) -> Result<String, &'static str> {
    let m = k.modifiers;
    if m == Modifiers::alt() && k.key == "space" {
        return Ok(k.unparse());
    }
    if !m.secondary() || m.function || (!cfg!(target_os = "macos") && m.platform) {
        return Err(if cfg!(target_os = "macos") {
            "请按住 ⌘，再按一个键"
        } else {
            "请按住 Ctrl，再按一个键"
        });
    }
    let key = k.key.to_ascii_lowercase();
    if !(key.len() == 1 && key.as_bytes()[0].is_ascii_graphic()
        || key
            .strip_prefix('f')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=24).contains(&n)))
    {
        return Err("请选择字母、数字、符号或功能键");
    }
    if matches!(key.as_str(), "c" | "v" | "x" | "a" | "z" | "q" | ",") && !m.alt
        || !cfg!(target_os = "macos") && !m.shift && !m.alt && key == "r"
    {
        return Err("该组合已由系统、编辑器或终端保留");
    }
    Ok(Keystroke {
        key,
        modifiers: m,
        key_char: None,
    }
    .unparse())
}

fn read_bindings<'de, D: Deserializer<'de>>(d: D) -> Result<Keymap, D::Error> {
    let mut keys = Keymap::deserialize(d)?;
    keys.retain(|binding, key| {
        *key != DEFAULTS[binding]
            && Keystroke::parse(key)
                .ok()
                .and_then(|k| canonical(&k).ok())
                .as_ref()
                == Some(key)
    });
    // Validate as a whole so a valid exchange survives the round trip.
    let mut used = HashSet::new();
    if !DEFAULTS
        .iter()
        .all(|(id, key)| used.insert(keys.get(id).unwrap_or(key)))
    {
        return Ok(Keymap::default());
    }
    Ok(keys)
}

fn key_label(key: &str) -> String {
    Keystroke::parse(key)
        .map(|k| {
            k.to_string()
                .replace("space", "Space")
                .replace("ctrl-", "Ctrl ")
                .replace("shift-", "Shift ")
                .replace("alt-", "Alt ")
        })
        .unwrap_or_default()
}

impl Shortcuts {
    fn key(&self, id: Binding) -> &str {
        self.keys.get(&id).unwrap_or(&DEFAULTS[&id])
    }

    fn owner(&self, key: &str) -> Option<Binding> {
        DEFAULTS.keys().copied().find(|&id| self.key(id) == key)
    }

    pub(in crate::ui) fn resolve(&self, k: &Keystroke) -> Option<Binding> {
        self.owner(&canonical(k).ok()?)
    }

    fn set(&mut self, id: Binding, key: String) {
        if key == DEFAULTS[&id] {
            self.keys.remove(&id);
        } else {
            self.keys.insert(id, key);
        }
    }
}

#[derive(Default)]
pub(in crate::ui) struct State {
    recording: Option<Binding>,
    error: Option<&'static str>,
    conflict: Option<Binding>,
    confirm_reset: bool,
}

#[derive(Clone)]
pub(in crate::ui) enum Action {
    Record(Binding),
    Restore(Binding),
    Swap,
    ResetAll,
    Cancel,
}

fn act(action: Action) -> Act {
    Act::Settings(settings::Action::Shortcut(action))
}

impl Workspace {
    pub(in crate::ui) fn shortcut_label(&self, id: Binding) -> String {
        key_label(self.settings.prefs.shortcuts.key(id))
    }

    pub(super) fn shortcut_action(&mut self, action: Action, cx: &mut Cx) {
        let state = std::mem::take(&mut self.settings.shortcuts);
        match action {
            Action::Record(id) => self.settings.shortcuts.recording = Some(id),
            Action::Restore(id) => self.assign_shortcut(id, DEFAULTS[&id].clone(), cx),
            Action::Swap => {
                if let (Some(id), Some(other)) = (state.recording, state.conflict) {
                    self.change_prefs(cx, |prefs| {
                        let keys = &mut prefs.shortcuts;
                        let old = keys.key(id).to_owned();
                        keys.set(id, keys.key(other).to_owned());
                        keys.set(other, old);
                    });
                }
            }
            Action::ResetAll if state.confirm_reset => self.change_prefs(cx, |prefs| {
                prefs.shortcuts = Shortcuts::default();
            }),
            Action::ResetAll => self.settings.shortcuts.confirm_reset = true,
            Action::Cancel => {}
        }
        cx.notify();
    }

    fn assign_shortcut(&mut self, id: Binding, key: String, cx: &mut Cx) {
        let keys = &self.settings.prefs.shortcuts;
        if let Some(other) = keys.owner(&key).filter(|&other| other != id) {
            self.settings.shortcuts = State {
                recording: Some(id),
                conflict: Some(other),
                ..Default::default()
            };
        } else {
            self.settings.shortcuts = State::default();
            if keys.key(id) != key {
                self.change_prefs(cx, |prefs| prefs.shortcuts.set(id, key));
            }
        }
    }

    pub(in crate::ui) fn record_shortcut(&mut self, k: &Keystroke, cx: &mut Cx) -> bool {
        let state = &mut self.settings.shortcuts;
        if k.key == "escape" && (state.recording.is_some() || state.confirm_reset) {
            *state = State::default();
        } else if let Some(id) = state.recording {
            match canonical(k) {
                Ok(key) => self.assign_shortcut(id, key, cx),
                Err(error) => {
                    state.conflict = None;
                    state.error = Some(error);
                }
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn shortcut_row(&self, id: Binding, title: &'static str, width: f32, cx: &Cx) -> Div {
        let state = &self.settings.shortcuts;
        let recording = state.recording == Some(id);
        let changed = self.settings.prefs.shortcuts.keys.contains_key(&id);
        let mut line = row()
            .gap(px(9.))
            .min_h(px(43.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(label(title, MAIN, 13.).flex_1().min_w_0().truncate());
        if recording {
            line = line
                .child(label("按下组合键…", GOLD, 12.))
                .child(self.pref_button("key-cancel", "取消", act(Action::Cancel), cx));
        } else {
            if changed {
                line = line.child(self.pref_button(
                    ("key-reset", id as usize),
                    "还原",
                    act(Action::Restore(id)),
                    cx,
                ));
            }
            line = line.child(
                self.pref_button(
                    ("key-record", id as usize),
                    self.shortcut_label(id),
                    act(Action::Record(id)),
                    cx,
                )
                .min_w(px(if width < 540. { 76. } else { 104. }))
                .justify_center()
                .border_color(rgb(if changed { BLUE } else { BORDER })),
            );
        }
        let mut item = col().flex_shrink_0().child(line);
        if recording {
            if let Some(other) = state.conflict {
                let existing = GROUPS
                    .iter()
                    .flat_map(|(_, entries)| entries.iter())
                    .find(|entry| entry.0 == other)
                    .map(|entry| entry.1)
                    .unwrap_or_default();
                item = item.child(
                    row()
                        .gap(px(8.))
                        .py(px(7.))
                        .child(
                            deck_text(
                                format!(
                                    "{}  ·  {}  ·  {}",
                                    "快捷键冲突".ui_text(),
                                    self.shortcut_label(other),
                                    existing.ui_text()
                                ),
                                GOLD,
                            )
                            .flex_1(),
                        )
                        .child(self.pref_button("key-swap", "交换快捷键", act(Action::Swap), cx)),
                );
            } else if let Some(error) = state.error {
                item = item.child(deck_text(error, GOLD).py(px(6.)));
            }
        }
        item
    }

    pub(super) fn shortcuts_page(&self, width: f32, cx: &Cx) -> Div {
        let reset = self.settings.shortcuts.confirm_reset;
        let changed = !self.settings.prefs.shortcuts.keys.is_empty();
        let mut content = col().min_w_0().flex_shrink_0().child(
            row()
                .gap(px(8.))
                .child(
                    deck_text(
                        if reset {
                            "所有自定义键位将被还原。"
                        } else {
                            "点击键位后按下新组合键，按 Esc 取消录制。"
                        },
                        SUB,
                    )
                    .flex_1(),
                )
                .when(reset, |row| {
                    row.child(self.pref_button("key-cancel-all", "取消", act(Action::Cancel), cx))
                })
                .when(changed, |row| {
                    row.child(self.pref_button(
                        "key-defaults",
                        if reset {
                            "确认还原"
                        } else {
                            "恢复默认"
                        },
                        act(Action::ResetAll),
                        cx,
                    ))
                }),
        );
        for &(title, entries) in GROUPS {
            content = content.child(section(title).mt(px(24.)).mb(px(8.)));
            for &(id, label, _) in entries {
                content = content.child(self.shortcut_row(id, label, width, cx));
            }
        }
        content
            .child(section("保留按键").mt(px(24.)).mb(px(8.)))
            .child(setting_row("打开设置", "在主窗口中使用").child(tag(format!("{MOD},"))))
            .child(
                setting_row("复制或中断", "有选区时复制，无选区时发送中断信号")
                    .child(tag("Ctrl C")),
            )
            .child(setting_row("返回", "关闭弹窗、退出预览或取消录制").child(tag("Esc")))
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Binding::*, DEFAULTS, Shortcuts, act, canonical};
    use crate::ui::tests::{act as apply, fixture};
    use crate::ui::{
        Act, Cmd, Deck, Dialog,
        settings::{self, Page},
    };
    use gpui::{Keystroke, TestAppContext, px, size};

    fn stroke(key: &str) -> Keystroke {
        Keystroke::parse(key).unwrap()
    }

    #[test]
    fn defaults_are_unique_and_never_take_over_plain_text_or_clipboard_keys() {
        let prefs = Shortcuts::default();
        for (&id, key) in DEFAULTS.iter() {
            assert_eq!(prefs.resolve(&stroke(key)), Some(id), "{key}");
        }
        for key in [
            "a",
            "shift-b",
            "ctrl-c",
            "secondary-v",
            "secondary-,",
            "secondary-q",
            "tab",
            "alt-x",
        ] {
            assert!(canonical(&stroke(key)).is_err(), "{key}");
        }
        assert_eq!(prefs.resolve(&stroke("alt-space")), Some(Quick));
        assert_eq!(prefs.resolve(&stroke("secondary-alt-shift-d")), Some(Stack));
        assert_eq!(prefs.resolve(&stroke("secondary-shift-d")), Some(Split));
    }

    #[test]
    fn persisted_overrides_are_validated_as_a_set() {
        let mut shortcuts = Shortcuts::default();
        shortcuts.set(Jump, DEFAULTS[&New].clone());
        let read = |s: &Shortcuts| {
            serde_json::from_value::<Shortcuts>(serde_json::to_value(s).unwrap()).unwrap()
        };
        assert_eq!(read(&shortcuts), Shortcuts::default());
        shortcuts.set(New, DEFAULTS[&Jump].clone());
        assert_eq!(read(&shortcuts), shortcuts);
        shortcuts.set(Side, "c".to_string());
        assert_eq!(read(&shortcuts).key(Side), DEFAULTS[&Side]);
    }

    #[gpui::test]
    fn terminal_copy_and_interrupt_stay_available_after_editing(cx: &mut TestAppContext) {
        let (view, cx, recv) = fixture(cx);
        apply(
            &view,
            cx,
            Act::Settings(settings::Action::Open(Page::Shortcuts)),
        );
        apply(&view, cx, act(Action::Record(Jump)));
        cx.simulate_keystrokes("ctrl-c secondary-,");
        view.read_with(cx, |w, _| {
            assert_eq!(w.settings.shortcuts.recording, Some(Jump));
            assert!(w.settings.shortcuts.error.is_some());
        });
        apply(
            &view,
            cx,
            Act::Settings(settings::Action::Open(Page::Notifications)),
        );
        cx.simulate_keystrokes("escape");
        view.update(cx, |w, _| {
            assert!(w.settings.shortcuts.recording.is_none());
            w.terminal.selection = Some(((0, 0), (0, 0)));
        });
        cx.simulate_keystrokes("ctrl-c");
        assert!(view.read_with(cx, |w, _| w.terminal.selection.is_none()));
        assert!(!recv.try_iter().any(|cmd| matches!(cmd, Cmd::Input(..))));
        cx.simulate_keystrokes("ctrl-c");
        assert!(recv.try_iter().any(|cmd| matches!(cmd, Cmd::Input(7, crate::vt::Input::Key { name, ctrl: true, .. }) if name == "c")));
    }

    #[gpui::test]
    fn record_swap_and_restore_change_dispatch_without_typing_into_the_pty(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, recv) = fixture(cx);
        cx.simulate_resize(size(px(800.), px(520.)));
        cx.simulate_keystrokes("secondary-,");
        assert!(view.read_with(cx, |w, _| w.deck == Some(Deck::Settings)));
        let page = Act::Settings(settings::Action::Open(Page::Shortcuts));
        apply(&view, cx, page.clone());
        apply(&view, cx, act(Action::Record(Jump)));
        cx.simulate_keystrokes("secondary-v");
        assert!(view.read_with(cx, |w, _| w.settings.shortcuts.error.is_some()));
        cx.simulate_keystrokes("escape");
        assert!(view.read_with(cx, |w, _| w.deck == Some(Deck::Settings)));
        apply(&view, cx, act(Action::Record(Jump)));
        cx.simulate_keystrokes("secondary-n");
        view.read_with(cx, |w, _| {
            assert_eq!(w.settings.shortcuts.conflict, Some(New));
            assert_eq!(w.settings.prefs.shortcuts, Shortcuts::default());
        });
        apply(&view, cx, act(Action::Swap));
        cx.simulate_keystrokes("escape secondary-n");
        assert!(view.read_with(cx, |w, _| matches!(w.dialog.active, Some(Dialog::Jump))));
        cx.simulate_keystrokes("escape");
        apply(&view, cx, page.clone());
        apply(&view, cx, act(Action::Record(Runs)));
        cx.simulate_keystrokes("secondary-shift-g escape secondary-shift-g");
        assert!(view.read_with(cx, |w, _| w.deck == Some(Deck::Runs)));
        cx.simulate_keystrokes("secondary-shift-g");
        assert!(view.read_with(cx, |w, _| w.deck.is_none()));
        apply(&view, cx, page);
        apply(&view, cx, act(Action::Restore(Runs)));
        assert!(
            view.read_with(cx, |w, _| w.settings.prefs.shortcuts.key(Runs)
                == DEFAULTS[&Runs])
        );
        apply(&view, cx, act(Action::ResetAll));
        assert!(view.read_with(cx, |w, _| w.settings.shortcuts.confirm_reset));
        apply(&view, cx, act(Action::ResetAll));
        assert_eq!(
            view.read_with(cx, |w, _| w.settings.prefs.shortcuts.clone()),
            Shortcuts::default()
        );
        assert!(
            !recv
                .try_iter()
                .any(|m| matches!(m, Cmd::Input(..) | Cmd::Deliver(..)))
        );
    }
}
