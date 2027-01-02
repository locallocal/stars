use super::*;

// Translate only the known report format, leaving the Git result
// (commit, PR URL or diagnostic) untouched.
fn cleanup_notice(text: &str) -> Option<String> {
    let (clean, kept) = text
        .strip_prefix("已移除 ")?
        .strip_suffix(" 个运行中、有改动或需核查的工作树。所有分支均保留。")?
        .split_once(" 个干净工作树，保留 ")?;
    Some(tr!(
        "已移除 {0} 个干净工作树，保留 {1} 个运行中、有改动或需核查的工作树。所有分支均保留。",
        clean.parse::<usize>().ok()?,
        kept.parse::<usize>().ok()?
    ))
}

fn race_notice(text: String) -> String {
    let done = "测试完成。仅展示与当前差异一致的结果。";
    if text == done {
        return done.ui_text().to_string();
    }
    if let Some((result, cleanup)) = text
        .strip_prefix("已采纳 · ")
        .and_then(|s| s.rsplit_once(" · "))
        && let Some(report) = cleanup_notice(cleanup)
    {
        return tr!("已采纳方案 · {0} · {1}", result, report);
    }
    cleanup_notice(&text).unwrap_or(text)
}

impl Workspace {
    pub(in crate::ui) fn race_event(&mut self, event: Event, cx: &mut Cx) {
        match event {
            Event::Board(mut recent, board) => {
                let current = self.project_root();
                recent.retain(|s| current.as_deref() == Some(self.workspace.project_root(&s.root)));
                let board = board.filter(|b| {
                    current.as_deref() == Some(self.workspace.project_root(&b.summary.root))
                });
                if self.race.board.as_ref().map(|b| b.summary.id)
                    != board.as_ref().map(|b| b.summary.id)
                {
                    self.race.pending = None;
                    self.race.diff_scrolls.clear();
                }
                if let Some(active) = &board {
                    for card in &active.cards {
                        self.race.diff_scrolls.entry(card.entry.id).or_default();
                    }
                }
                self.race.recent = recent;
                self.race.board = board;
                self.race.loading = false;
            }
            Event::Notice(msg) => {
                self.race.notice = Some(race_notice(msg));
            }
            Event::Error(msg) => {
                let msg = crate::extensions::locale::diagnostic(&msg);
                self.race.loading = false;
                if matches!(self.deck, Some(Deck::Race)) {
                    self.error = Some(msg);
                } else {
                    self.race.notice = Some(msg);
                }
            }
        }
        cx.notify();
    }

    fn race_send(&mut self, req: Request) {
        if self.tx.try_send(Cmd::Race(req)).is_ok() {
            self.race.loading = true;
            self.race.notice = None;
        } else {
            self.error = Some("后台忙，操作尚未提交".ui_text().to_string());
        }
    }

    pub(in crate::ui) fn race_action(&mut self, a: Action, cx: &mut Cx) {
        use self::Action::*;
        if self.race.loading && matches!(a, Create | Check | Choose(..) | Cleanup | Confirm) {
            return;
        }
        if !matches!(a, Confirm) {
            self.race.pending = None;
        }
        match a {
            Back => self.deck = None,
            Select(id) => self.race_send(Request::Select(id)),
            Refresh => self.race_send(Request::Refresh),
            Dismiss => self.race.notice = None,
            Cancel => (),
            Prompt => self.race_edit_prompt(),
            Command => self.race_edit_command(),
            Toggle(agent) => self.race_toggle(agent),
            Create => self.race_create(),
            Check => self.race_check(),
            Choose(key, method) => self.race_choose(key, method),
            Cleanup => self.race_cleanup(),
            Confirm => {
                if let Some(confirmation) = self.race.pending.take() {
                    self.race_send(confirmation.request);
                }
            }
            Session(id) => {
                self.deck = None;
                if self
                    .library
                    .items
                    .iter()
                    .any(|s| s.id == id && s.pid.is_some())
                {
                    self.activate(id);
                } else {
                    self.history(id);
                }
            }
            Folder(root) => {
                self.deck = None;
                self.send(Cmd::Inspect(root));
            }
        }
        cx.notify();
    }
}
