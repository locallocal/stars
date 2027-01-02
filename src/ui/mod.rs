//! GPUI workspace. The UI sends commands to the engine and only mutates
//! view state on its foreground thread.
// Only source literals are looked up. Arguments are rendered exactly once
// and may appear in a different order in the target language.
macro_rules! tr {
    ($source:literal, $($value:expr),+ $(,)?) => {
        $crate::extensions::locale::message($source, &[$(&$value),+])
    };
}

mod actions;
mod application;
mod background;
mod bots;
mod caret;
mod chat;
mod components;
mod deck;
mod dialog;
mod dropdown;
mod events;
mod extensions;
mod hosts;
mod icons;
mod input;
mod inspector;
mod issues;
mod languages;
mod launcher;
mod layout;
mod lifecycle;
mod notes;
mod observatory;
mod panels;
mod panes;
mod race;
mod runs;
mod scrollbars;
mod sessions;
mod settings;
mod single_line;
mod spaces;
mod typography;

use actions::Act;
pub(crate) use application::run;
use components::{
    MOD, UiText, col, deck_card, deck_overlay, deck_text, deck_title, dot, fitted_label, grow,
    icon, keycap, label, rgb, row, tag,
};
use dialog::{Dialog, Field};
use inspector::InspectorTab;
use typography::{Role, Typography};

use crate::{
    agents::{AGENTS, Preset, SHELL, programs},
    engine::{self, Command as Cmd, Update},
    extensions::themes::{
        BLUE, BORDER, CANVAS, CODE, GOLD, GREEN, LINE, MAIN, MUTED, RAISED, RED, SIDE, SUB, SURFACE,
    },
    ledger::{Bucket, Limits, Profile},
    projects::Snapshot,
    session::{Link, Message, Session},
    vt::{Frame, Input},
};
use gpui::{prelude::*, *};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

actions!(stars, [Quit, OpenSettings]);

type Cx<'a> = Context<'a, Workspace>;
type Position = (usize, usize);

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn preset(id: &str) -> Preset {
    programs().find(|p| p.id == id).copied().unwrap_or(SHELL)
}
fn cut(t: &str, budget: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    if unicode_width::UnicodeWidthStr::width(t) <= budget {
        return t.to_owned();
    }
    let mut left = budget.saturating_sub(1);
    let mut out = String::new();
    for c in t.chars() {
        let w = c.width().unwrap_or(0);
        if w > left {
            break;
        }
        left -= w;
        out.push(c);
    }
    out.push('…');
    out
}
fn compact(n: u64) -> String {
    match n {
        0 => "—".into(),
        1..=9999 => n.to_string(),
        10000..=999999 => format!("{:.1}K", n as f64 / 1e3),
        1000000..=999999999 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.1}B", n as f64 / 1e9),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Deck {
    ProjectBot,
    Tasks,
    Settings,
    Hosts,
    Runs,
    Race,
    Bots,
    Issues,
}
struct Workspace {
    workspace: spaces::State,
    settings: settings::State,
    library: sessions::State,
    dialog: dialog::State,
    dropdown: Option<dropdown::Menu>,
    inspector: inspector::State,
    terminal: input::State,
    caret: Rc<caret::State>,
    layout: layout::State,
    launcher: launcher::State,
    event_task: Option<Task<()>>,
    deck: Option<Deck>,
    hosts: hosts::State,
    extensions: extensions::State,
    remote: crate::remote::Status,
    run_preview: Option<(i64, String)>,
    run_bounds: Rc<Cell<Option<[f64; 4]>>>,
    runs: runs::State,
    bots: bots::State,
    race: race::State,
    issues: issues::State,
    issue_cache: HashMap<(PathBuf, crate::integrations::Source), Vec<crate::integrations::Item>>,
    panes: panes::State,
    disconnected: bool,
    split: bool,
    chat_focus: bool,
    obs: observatory::State,
    buckets: Vec<Bucket>,
    limits: Vec<Limits>,
    profiles: Vec<Profile>,
    profile: i64,
    last_report: std::time::Instant,
    tx: engine::Sender,
    focus: FocusHandle,
    roots: Vec<PathBuf>,
    project: Option<Arc<Snapshot>>,
    marked: String,
    error: Option<String>,
    busy: bool,
    checking: bool,
    health: Rc<std::collections::VecDeque<engine::HealthSample>>,
}
#[cfg(test)]
mod tests;
