use super::*;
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
    pub(super) fn issues_view(&self, cx: &Cx) -> AnyElement {
        let state = &self.issues;
        let ready = state.root.is_some() && self.root() == state.root;
        let mut top = row()
            .flex_wrap()
            .gap(px(7.))
            .flex_shrink_0()
            .child(label("外部任务", MAIN, Role::Page))
            .child(div().w(px(12.)));
        for source in Source::ALL {
            let active = source == state.source;
            top = top.child(
                self.button(source.name(), Act::Issues(Action::Load(source)), cx)
                    .when(active, |el| el.bg(rgb(RAISED)))
                    .child(label(
                        source.name(),
                        if active { BLUE } else { SUB },
                        Role::Body,
                    )),
            );
        }
        top = top.child(grow()).child(self.glyph(
            "sync-issues",
            "reload",
            Act::Issues(Action::Load(state.source)),
            cx,
        ));
        let mut list = col()
            .id("work-items")
            .w(relative(0.35))
            .h_full()
            .min_w_0()
            .gap(px(5.))
            .overflow_y_scroll()
            .pr(px(10.));
        let mut right = col()
            .id("issue-detail")
            .flex_1()
            .min_w_0()
            .h_full()
            .p(px(20.))
            .gap(px(15.))
            .overflow_y_scroll()
            .bg(rgb(SURFACE))
            .rounded(px(12.));
        if ready && let Some(issue) = state.rows.get(state.selected) {
            for (i, item) in state.rows.iter().enumerate() {
                list = list.child(
                    self.button(("task", i), Act::Issues(Action::Pick(i)), cx)
                        .h(px(66.))
                        .px(px(12.))
                        .when(i == state.selected, |el| el.bg(rgb(RAISED)))
                        .child(
                            col()
                                .min_w_0()
                                .gap(px(5.))
                                .child(label(cut(&item.id, 28), BLUE, Role::Key).truncate())
                                .child(label(item.title.clone(), MAIN, Role::Emphasis).truncate()),
                        ),
                );
            }
            let mut agents = row().gap(px(4.)).flex_wrap();
            for id in self
                .launcher
                .available
                .iter()
                .copied()
                .filter(|a| *a != "shell")
            {
                let p = preset(id);
                agents = agents.child(
                    self.button(id, Act::Issues(Action::Agent(id)), cx)
                        .when(self.issue_agent() == Some(id), |d| d.bg(rgb(RAISED)))
                        .child(p.icon(14.))
                        .child(label(p.name, MAIN, Role::Body)),
                );
            }
            right = right
                .child(label(issue.id.clone(), BLUE, Role::Key).truncate())
                .child(div().typography(Role::Heading).child(issue.title.clone()))
                .child(label(issue.url.clone(), SUB, Role::Code).truncate())
                .child(agents)
                .child(
                    row()
                        .gap(px(6.))
                        .flex_wrap()
                        .child(
                            self.button("branch-issue", Act::Issues(Action::Create), cx)
                                .bg(rgb(0x153848))
                                .child(icon("branch", BLUE, 14.))
                                .child(label(
                                    if self.busy {
                                        "创建中…"
                                    } else {
                                        "新建工作树并填入草稿"
                                    },
                                    BLUE,
                                    Role::Emphasis,
                                )),
                        )
                        .child(
                            self.button("draft-issue", Act::Issues(Action::Draft), cx)
                                .child(label("添加到当前会话草稿", GOLD, Role::Body)),
                        ),
                )
                .child(div().h(px(1.)).bg(rgb(LINE)))
                .child(
                    div()
                        .text_color(rgb(SUB))
                        .typography(Role::Body)
                        .child(issue.body.clone()),
                );
        } else {
            let text = if state.loading {
                "同步中…".ui_text().to_string()
            } else if !ready {
                "选择来源，加载指派给你的外部任务。".ui_text().to_string()
            } else {
                state
                    .error
                    .clone()
                    .unwrap_or_else(|| "没有匹配的记录".ui_text().to_string())
            };
            list = list.child(label("只读同步", BLUE, Role::Badge)).child(
                div()
                    .typography(Role::Hint)
                    .text_color(rgb(SUB))
                    .child(text),
            );
            let instructions = "在启动 Stars 的环境中提供访问凭证。联接后点击刷新。PR 与 CI 使用当前项目的 GitHub origin。";
            right = right
                .child(label(
                    tr!("连接 {0}", state.source.name()),
                    MAIN,
                    Role::Heading,
                ))
                .child(label(instructions, SUB, Role::Hint).whitespace_normal())
                .child(
                    div()
                        .typography(Role::Code)
                        .text_color(rgb(BLUE))
                        .child(state.source.setup()),
                )
                .child(
                    self.button("read-source", Act::Issues(Action::Load(state.source)), cx)
                        .bg(rgb(RAISED))
                        .child(label("加载任务", MAIN, Role::Emphasis)),
                );
        }
        let mut footer = row()
            .flex_shrink_0()
            .child(
                label(
                    self.root().map_or_else(
                        || "请打开项目".ui_text().to_string(),
                        |r| cut(&name(&r), 28),
                    ),
                    SUB,
                    Role::Hint,
                )
                .truncate(),
            )
            .child(grow());
        if self.project.as_ref().is_some_and(|p| !p.changes.is_empty()) {
            for (i, pr, title) in [(0, false, "复制提交摘要"), (1, true, "复制 PR 草稿")]
            {
                footer = footer.child(
                    self.button(
                        ("copy-draft", i as usize),
                        Act::Issues(Action::Copy(pr)),
                        cx,
                    )
                    .child(icon("copy", SUB, 13.))
                    .child(label(title, SUB, Role::Body)),
                );
            }
        }
        col()
            .size_full()
            .p(px(22.))
            .gap(px(18.))
            .child(top)
            .child(
                row()
                    .min_h_0()
                    .flex_1()
                    .gap(px(12.))
                    .child(list)
                    .child(right),
            )
            .child(footer)
            .into_any_element()
    }
}
