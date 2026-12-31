use super::*;

impl Workspace {
    pub(in crate::ui) fn race_event(&mut self, event: Event, cx: &mut Cx) {
        match event {
            Event::Board(recent, board) => {
                if self.race.board.as_ref().map(|b| b.summary.id)
                    != board.as_ref().map(|b| b.summary.id)
                {
                    self.race.pending = None;
                }
                self.race.recent = recent;
                self.race.board = board;
                self.race.loading = false;
            }
            Event::Notice(msg) => self.race.notice = Some(msg),
            Event::Error(msg) => {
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
            self.error = Some("后台忙，操作尚未提交".into());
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
