use super::*;
use crate::extensions::themes::NAV_ACCENT;
use crate::integrations::{Event, Item, Request, Source};

#[derive(Clone)]
pub(super) enum Action {
    Load(Source),
    Pick(usize),
    Jump(Source, usize),
    Agent(&'static str),
    Create,
    Draft,
    Copy(bool),
}
pub(super) struct State {
    source: Source,
    root: Option<PathBuf>,
    rows: Vec<Item>,
    selected: usize,
    loading: bool,
    agent: Option<&'static str>,
    error: Option<String>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            source: Source::Github,
            root: None,
            rows: vec![],
            selected: 0,
            loading: false,
            agent: None,
            error: None,
        }
    }
}
impl Workspace {
    pub(super) fn jump_issues(&self) -> Vec<(String, Act)> {
        self.issue_cache
            .iter()
            .filter(|((root, _), _)| self.root().as_ref() == Some(root))
            .flat_map(|((_, source), rows)| {
                rows.iter().enumerate().map(move |(i, item)| {
                    (
                        format!("{} · {}  {}", source.name(), item.id, item.title),
                        Act::Issues(Action::Jump(*source, i)),
                    )
                })
            })
            .collect()
    }
    pub(super) fn issues_event(&mut self, Event(path, source, result): Event) {
        if self.issues.root.as_ref() != Some(&path) || source != self.issues.source {
            return;
        }
        self.issues.loading = false;
        match result {
            Ok(rows) => {
                self.issue_cache.insert((path, source), rows.clone());
                self.issues.rows = rows;
            }
            Err(e) => self.issues.error = Some(crate::extensions::locale::diagnostic(&e)),
        }
    }
    fn issue_agent(&self) -> Option<&'static str> {
        self.issues
            .agent
            .filter(|s| self.launcher.available.contains(s))
            .or_else(|| {
                self.launcher
                    .available
                    .iter()
                    .copied()
                    .find(|s| *s != "shell")
            })
    }
    pub(super) fn issues_action(&mut self, a: Action, cx: &mut Cx) {
        let Some(root) = self.root() else {
            self.choose_path(actions::PathTarget::Project, cx);
            return;
        };
        match a {
            Action::Load(source) => {
                if self.issues.loading {
                    return;
                }
                self.issues = State {
                    source,
                    root: Some(root.clone()),
                    loading: true,
                    agent: self.issues.agent,
                    ..Default::default()
                };
                self.send(Cmd::Issues(Request::Load(root, source)));
            }
            Action::Jump(source, i) => {
                if let Some(rows) = self.issue_cache.get(&(root.clone(), source))
                    && i < rows.len()
                {
                    self.dialog.active = None;
                    self.deck = Some(Deck::Issues);
                    self.obs.visible = false;
                    self.issues = State {
                        source,
                        root: Some(root),
                        rows: rows.clone(),
                        selected: i,
                        agent: self.issues.agent,
                        ..Default::default()
                    };
                }
            }
            Action::Pick(i) => self.issues.selected = i,
            Action::Agent(id) => self.issues.agent = Some(id),
            Action::Copy(pr) => {
                if let Some(p) = &self.project {
                    let files = p
                        .changes
                        .iter()
                        .take(24)
                        .map(|c| format!("- {} {} (+{} −{})", c.status, c.path, c.added, c.deleted))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let title = self
                        .issues
                        .rows
                        .get(self.issues.selected)
                        .filter(|_| self.issues.root.as_ref() == Some(&root))
                        .map(|i| format!("{} ({})", i.title, i.id))
                        .unwrap_or_else(|| {
                            p.changes
                                .first()
                                .map_or_else(|| "更新项目".into(), |c| format!("更新 {}", c.path))
                        });
                    let kind = if p.changes.iter().all(|c| c.path.ends_with(".md")) {
                        "docs"
                    } else if p.changes.iter().any(|c| c.path.contains("test")) {
                        "test"
                    } else {
                        "fix"
                    };
                    let subject = format!("{kind}: {}", cut(&title.replace('\n', " "), 66));
                    let draft = if pr {
                        format!(
                            "## {title}\n\n### 变更\n{files}\n\n### 验证\n- [ ] 补充测试命令与结果"
                        )
                    } else {
                        subject
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(crate::redaction::redact(
                        &draft,
                    )));
                }
            }
            Action::Create | Action::Draft => {
                if self.issues.root.as_ref() != Some(&root) {
                    return;
                }
                let Some(item) = self.issues.rows.get(self.issues.selected).cloned() else {
                    return;
                };
                if matches!(a, Action::Draft) {
                    if !self
                        .library
                        .active()
                        .is_some_and(|s| s.agent != "shell" && s.pid.is_some() && s.root == root)
                    {
                        self.error = Some("请先选择当前项目运行中的 Agent".ui_text().to_string());
                        return;
                    }
                    self.stage_feedback(&item.prompt());
                    self.deck = None;
                } else if self.busy {
                    self.error = Some("请等待上一个项目操作完成".ui_text().to_string());
                } else if let Some(agent) = self.issue_agent() {
                    self.busy = true;
                    self.send(Cmd::Issues(Request::Create(root, agent.into(), item)));
                } else {
                    self.dialog.active = Some(Dialog::Programs)
                }
            }
        }
    }
    fn issue_sources(&self, width: f32, cx: &Cx) -> Stateful<Div> {
        let mut tabs = deck::tabs("issue-sources", width);
        for source in Source::ALL {
            let selected = source == self.issues.source;
            tabs = tabs.child(
                self.page_tab(
                    source.name(),
                    Act::Issues(Action::Load(source)),
                    selected,
                    cx,
                )
                .debug_selector(move || format!("issue-tab-{source:?}"))
                .child(deck::tab_label(source.name(), selected)),
            );
        }
        tabs
    }

    fn issue_setup(&self, ready: bool, width: f32, cx: &Cx) -> Div {
        let state = &self.issues;
        let message = if state.loading {
            "同步中…".ui_text()
        } else if !ready {
            "选择来源，加载指派给你的外部任务。".ui_text()
        } else {
            state
                .error
                .clone()
                .map_or_else(|| "没有匹配的记录".ui_text(), Into::into)
        };
        let tone = if ready && state.error.is_some() {
            RED
        } else {
            SUB
        };
        let instructions = "在启动 Stars 的环境中提供访问凭证。联接后点击刷新。PR 与 CI 使用当前项目的 GitHub origin。";
        let show_art = px(width - 2. * deck::INSET) >= Role::Body.width_for(48) + px(350.);
        deck::intro()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .child(
                        row()
                            .gap(px(10.))
                            .flex_wrap()
                            .child(label(
                                tr!("连接 {0}", state.source.name()),
                                MAIN,
                                Role::Page,
                            ))
                            .child(tag("只读同步")),
                    )
                    .child(deck_text(message, tone))
                    .child(label(instructions, SUB, Role::Hint).whitespace_normal())
                    .child(
                        div()
                            .bg(rgb(CODE))
                            .rounded(px(7.))
                            .px(px(12.))
                            .py(px(10.))
                            .typography(Role::Code)
                            .text_color(rgb(NAV_ACCENT))
                            .child(state.source.setup()),
                    )
                    .child(
                        row().child(
                            self.page_primary(
                                "read-source",
                                Act::Issues(Action::Load(state.source)),
                                cx,
                            )
                            .debug_selector(|| "read-source".into())
                            .child(label(
                                "加载任务",
                                CANVAS,
                                Role::Emphasis,
                            )),
                        ),
                    ),
            )
            .when(show_art, |d| {
                d.child(deck::orbit([
                    icon("branch", BLUE, 16.).into_any_element(),
                    icon("review", NAV_ACCENT, 16.).into_any_element(),
                    icon("activity", GREEN, 16.).into_any_element(),
                ]))
            })
    }

    fn issue_list(&self, width: f32, cx: &Cx) -> Div {
        let mut list = deck::card()
            .id("work-items")
            .debug_selector(|| "work-items".into())
            .p(px(10.))
            .gap(px(5.));
        for (i, item) in self.issues.rows.iter().enumerate() {
            let selected = i == self.issues.selected;
            let button = self.plain_button(("task", i), Act::Issues(Action::Pick(i)), cx);
            list = list.child(
                layout::Sidebar::interactive(button, selected)
                    .debug_selector(move || format!("issue-item-{i}"))
                    .h(Role::Key.line_height() + Role::Body.line_height() + px(26.))
                    .px(px(12.))
                    .rounded(px(9.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(5.))
                            .child(
                                label(
                                    item.id.clone(),
                                    if selected { NAV_ACCENT } else { SUB },
                                    Role::Key,
                                )
                                .w_full()
                                .truncate(),
                            )
                            .child(
                                label(item.title.clone(), MAIN, Role::Emphasis)
                                    .w_full()
                                    .truncate(),
                            ),
                    ),
            );
        }
        scrollbars::page_viewport(list, cx)
            .flex_basis(px(width))
            .h_full()
            .flex_none()
    }

    fn issue_detail(&self, issue: &Item, width: f32, cx: &Cx) -> Div {
        let current = self.issue_agent();
        let mut agents = deck::agent_grid(width).flex_none();
        for id in self
            .launcher
            .available
            .iter()
            .copied()
            .filter(|a| *a != "shell")
        {
            agents = agents.child(self.page_agent(
                id,
                Act::Issues(Action::Agent(id)),
                preset(id),
                current == Some(id),
                cx,
            ));
        }
        // Both localized actions can wrap independently in a narrow detail pane.
        let action = |button: Stateful<Div>| {
            button
                .max_w_full()
                .h_auto()
                .min_h(deck::button_height())
                .py(px(5.))
        };
        let actions = row()
            .gap(px(8.))
            .flex_wrap()
            .flex_none()
            .child(
                action(self.page_primary("branch-issue", Act::Issues(Action::Create), cx))
                    .debug_selector(|| "branch-issue".into())
                    .child(icon("branch", CANVAS, 15.))
                    .child(
                        label(
                            if self.busy {
                                "创建中…"
                            } else {
                                "新建工作树并填入草稿"
                            },
                            CANVAS,
                            Role::Emphasis,
                        )
                        .min_w_0()
                        .whitespace_normal(),
                    ),
            )
            .child(
                action(self.page_secondary(
                    "task-issue",
                    Act::Bots(bots::Action::ImportIssue(issue.prompt())),
                    cx,
                ))
                .child(label("添加到任务面板", MAIN, Role::Body).whitespace_normal()),
            )
            .child(
                action(self.page_secondary("draft-issue", Act::Issues(Action::Draft), cx))
                    .debug_selector(|| "draft-issue".into())
                    .child(
                        label("添加到当前会话草稿", MAIN, Role::Body)
                            .min_w_0()
                            .whitespace_normal(),
                    ),
            );
        let content = deck::card()
            .id(("issue-detail", self.issues.selected))
            .debug_selector(|| "issue-detail".into())
            .child(
                label(issue.id.clone(), NAV_ACCENT, Role::Key)
                    .flex_none()
                    .w_full()
                    .truncate(),
            )
            .child(
                deck_title(issue.title.clone())
                    .flex_none()
                    .whitespace_normal(),
            )
            .child(
                label(issue.url.clone(), SUB, Role::Code)
                    .flex_none()
                    .w_full()
                    .truncate(),
            )
            .when(current.is_some(), |d| d.child(agents))
            .child(actions)
            .child(div().flex_none().h(px(1.)).bg(rgb(BORDER)))
            .child(deck_text(issue.body.clone(), SUB).flex_none());
        scrollbars::page_viewport(content, cx).h_full()
    }

    fn issue_footer(&self, cx: &Cx) -> Div {
        let project = self
            .root()
            .map_or_else(|| "请打开项目".ui_text().to_string(), |r| name(&r));
        let mut footer = row().flex_none().flex_wrap().gap(px(8.)).child(
            row()
                .gap(px(7.))
                .min_w(px(110.))
                .flex_1()
                .child(icon("folder", SUB, 15.))
                .child(fitted_label(project, SUB, Role::Hint)),
        );
        if self.project.as_ref().is_some_and(|p| !p.changes.is_empty()) {
            for (i, pr, title) in [(0, false, "复制提交摘要"), (1, true, "复制 PR 草稿")]
            {
                footer = footer.child(
                    self.page_secondary(
                        ("copy-draft", i as usize),
                        Act::Issues(Action::Copy(pr)),
                        cx,
                    )
                    .child(icon("copy", SUB, 14.))
                    .child(label(title, SUB, Role::Body)),
                );
            }
        }
        footer
    }

    pub(super) fn issues_view(&self, width: f32, cx: &Cx) -> AnyElement {
        let state = &self.issues;
        let ready = state.root.is_some() && self.root() == state.root;
        let header = deck::header(
            "issues",
            "外部任务",
            "同步外部任务，交给 Agent 在当前会话或新工作树中处理。",
        )
        .child(self.page_refresh(
            "sync-issues",
            Act::Issues(Action::Load(state.source)),
            cx,
        ));
        let page = deck::page()
            .child(header)
            .child(self.issue_sources(width, cx));
        if ready && let Some(issue) = state.rows.get(state.selected) {
            let list_width = ((width - 2. * deck::INSET) * 0.32).min(340.).round();
            page.child(
                deck::content()
                    .child(
                        row()
                            .min_h_0()
                            .flex_1()
                            .gap(px(deck::GAP))
                            .child(self.issue_list(list_width, cx))
                            .child(self.issue_detail(issue, width - list_width - deck::GAP, cx)),
                    )
                    .child(self.issue_footer(cx)),
            )
            .into_any_element()
        } else {
            let body = deck::body("issue-setup")
                .child(self.issue_setup(ready, width, cx))
                .child(self.issue_footer(cx));
            page.child(scrollbars::page_viewport(body, cx))
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Cmd, Deck, Event, Item, Request, Source};
    use crate::ui::tests::{act, fixture};
    use gpui::{Modifiers, TestAppContext, point, px, size};

    #[gpui::test]
    fn switching_source_and_item_keeps_the_source_tabs_and_cards_aligned(cx: &mut TestAppContext) {
        let (view, cx, rx) = fixture(cx);
        cx.simulate_resize(size(px(720.), px(480.)));
        act(&view, cx, Act::Deck(Some(Deck::Issues)));
        let tabs = cx.debug_bounds("tool-tabs").unwrap();
        let linear = cx.debug_bounds("issue-tab-Linear").unwrap();
        assert!(linear.is_contained_within(&tabs));
        assert!(cx.debug_bounds("read-source").unwrap().top() > tabs.bottom());
        cx.simulate_click(linear.center(), Modifiers::none());
        assert!(
            rx.try_iter()
                .any(|cmd| matches!(cmd, Cmd::Issues(Request::Load(_, Source::Linear))))
        );
        let rows = (0..24)
            .map(|i| Item {
                id: format!("STAR-{i}"),
                title: format!("Task {i}"),
                body: "Detail\n".repeat(50),
                url: String::new(),
            })
            .collect();
        view.update(cx, |w, cx| {
            w.issues_event(Event("/test".into(), Source::Linear, Ok(rows)));
            cx.notify();
        });
        cx.run_until_parked();
        let list = cx.debug_bounds("work-items").unwrap();
        let detail = cx.debug_bounds("issue-detail").unwrap();
        assert!(list.right() < detail.left() && list.top() > tabs.bottom());
        assert_eq!(list.top(), detail.top());
        assert_eq!(list.bottom(), detail.bottom());
        let item = cx.debug_bounds("issue-item-1").unwrap();
        let branch = cx.debug_bounds("branch-issue").unwrap();
        let inset = super::scrollbars::TRACK / 2.;
        cx.simulate_click(
            point(detail.right() - inset, detail.bottom() - inset),
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert!(cx.debug_bounds("branch-issue").unwrap().top() < branch.top());
        assert_eq!(cx.debug_bounds("issue-item-1").unwrap(), item);
        cx.simulate_click(item.center(), Modifiers::none());
        assert_eq!(view.read_with(cx, |w, _| w.issues.selected), 1);
        assert_eq!(cx.debug_bounds("branch-issue").unwrap(), branch);
        cx.simulate_click(
            point(list.right() - inset, list.bottom() - inset),
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("issue-item-23")
                .unwrap()
                .is_contained_within(&list)
        );
        assert_eq!(cx.debug_bounds("branch-issue").unwrap(), branch);
        assert_eq!(view.read_with(cx, |w, _| w.issues.selected), 1);
        assert_eq!(cx.debug_bounds("tool-tabs").unwrap(), tabs);
        for language in 0..crate::extensions::locale::LANGUAGES.len() {
            view.update(cx, |w, cx| {
                crate::extensions::locale::activate(language, Default::default());
                crate::ui::typography::activate(19, "", &w.settings.fonts);
                cx.notify();
            });
            cx.run_until_parked();
            let detail = cx.debug_bounds("issue-detail").unwrap();
            for button in ["branch-issue", "draft-issue"] {
                let action = cx.debug_bounds(button).unwrap();
                assert!(action.left() >= detail.left() && action.right() <= detail.right());
            }
        }
    }
}
