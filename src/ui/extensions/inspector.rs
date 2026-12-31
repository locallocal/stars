use super::{Action, *};
use library::Section;
fn heading(text: &'static str) -> Div {
    label(text, SUB, Role::Emphasis).mt(px(8.))
}
fn metric(text: impl UiText, value: String) -> Div {
    panel_row(text, Role::Body, value, Role::Number)
}
fn panel_row(text: impl UiText, title_role: Role, value: String, value_role: Role) -> Div {
    row()
        .gap(px(8.))
        .child(label(text, MAIN, title_role).truncate())
        .child(grow())
        .child(
            label(value, BLUE, value_role)
                .max_w(relative(0.65))
                .truncate(),
        )
}
fn public_path(path: &str) -> bool {
    !path.split('/').any(crate::projects::sensitive)
}
impl Workspace {
    pub(super) fn validate_extension_panel(&mut self) {
        if self
            .extensions
            .active_panel
            .as_deref()
            .and_then(|id| self.extensions.settings.enabled(id))
            .is_none_or(|p| !matches!(p.content, Content::Panel { .. }))
        {
            self.extensions.active_panel = None;
            self.inspector.close_extension();
        }
    }
    pub(in crate::ui) fn extension_tabs(&self, cx: &Cx) -> Option<AnyElement> {
        let mut buttons = row()
            .id("extension-tabs")
            .gap(px(4.))
            .px(px(7.))
            .h(px(35.))
            .overflow_x_scroll()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(BORDER));
        let mut any = false;
        for item in self.extensions.settings.installed.values() {
            if !item.enabled || !matches!(item.package.content, Content::Panel { .. }) {
                continue;
            }
            any = true;
            let p = &item.package;
            let active = self.inspector.tab == InspectorTab::Extension
                && self.extensions.active_panel.as_ref() == Some(&p.id);
            buttons = buttons.child(
                self.button(
                    SharedString::from(format!("inspect-{}", p.id)),
                    Act::Extensions(Action::Use(p.id.clone())),
                    cx,
                )
                .when(active, |b| b.bg(rgb(RAISED)))
                .h((Role::Body.line_height() + px(4.)).max(px(25.)))
                .flex_shrink_0()
                .child(icon("grid", BLUE, 12.))
                .child(label(
                    p.name.clone(),
                    if active { MAIN } else { SUB },
                    Role::Body,
                )),
            );
        }
        any.then(|| buttons.into_any_element())
    }

    pub(in crate::ui) fn extension_panel(&self, cx: &Cx) -> AnyElement {
        let mut panel = col()
            .id("extension-panel")
            .p(px(13.))
            .gap(px(8.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let Some(pkg) = self
            .extensions
            .active_panel
            .as_ref()
            .and_then(|id| self.extensions.settings.enabled(id))
        else {
            return panel.into_any_element();
        };
        let Content::Panel { sections } = &pkg.content else {
            return panel.into_any_element();
        };
        panel = panel.child(
            row()
                .gap(px(7.))
                .child(icon("grid", GOLD, 15.))
                .child(label(pkg.name.clone(), MAIN, Role::Heading).truncate())
                .child(grow())
                .child(
                    self.button(
                        "manage-extension",
                        Act::Extensions(Action::Open(Page::Installed)),
                        cx,
                    )
                    .debug_selector(|| "manage-extension".into())
                    .child(label("管理", BLUE, Role::Body)),
                ),
        );
        for section in sections {
            match section {
                Section::Sessions => {
                    panel = panel.child(heading("会话"));
                    for s in self
                        .library
                        .items
                        .iter()
                        .filter(|s| s.pid.is_some())
                        .take(40)
                    {
                        panel = panel.child(metric(
                            format!("#{}  {}", s.id, preset(&s.agent).name),
                            s.metrics
                                .context_pct
                                .map_or("—".into(), |n| format!("{n:.0}%")),
                        ));
                    }
                    if !self.library.items.iter().any(|s| s.pid.is_some()) {
                        panel = panel.child(label("暂无活动会话", MUTED, Role::Hint));
                    }
                }
                Section::Usage => {
                    let sessions = self.library.items.iter().filter(|s| s.pid.is_some());
                    let (count, input, output) =
                        sessions.fold((0, 0u64, 0u64), |(count, i, o), s| {
                            (
                                count + 1,
                                i.saturating_add(s.metrics.input),
                                o.saturating_add(s.metrics.output),
                            )
                        });
                    panel = panel
                        .child(heading("用量"))
                        .child(metric("活跃会话", count.to_string()))
                        .child(metric("输入", compact(input)))
                        .child(metric("输出", compact(output)));
                }
                _ => {
                    let Some(project) = self.project.as_ref() else {
                        panel = panel.child(label("尚未打开项目", SUB, Role::Hint));
                        break;
                    };
                    match section {
                        Section::Overview => {
                            panel = panel
                                .child(heading("工作区"))
                                .child(panel_row(
                                    "项目",
                                    Role::Body,
                                    name(&project.root),
                                    Role::Emphasis,
                                ))
                                .child(panel_row(
                                    "工作树",
                                    Role::Body,
                                    project.branch.clone(),
                                    Role::Code,
                                ))
                                .child(metric("Files", project.files.len().to_string()));
                        }
                        Section::Changes => {
                            panel = panel.child(heading("变更")).child(metric(
                                "Diff",
                                format!("+{}  −{}", project.added, project.deleted),
                            ));
                            for c in project
                                .changes
                                .iter()
                                .filter(|c| public_path(&c.path))
                                .take(45)
                            {
                                panel = panel.child(panel_row(
                                    c.path.clone(),
                                    Role::Code,
                                    format!("{} +{} −{}", c.status, c.added, c.deleted),
                                    Role::Number,
                                ));
                            }
                        }
                        Section::Notes => {
                            panel = panel.child(heading("待处理"));
                            let mut count = 0;
                            for note in self
                                .inspector
                                .notes
                                .iter()
                                .filter(|n| {
                                    !n.resolved && n.root == project.root && public_path(&n.path)
                                })
                                .take(30)
                            {
                                count += 1;
                                panel = panel.child(panel_row(
                                    note.path.clone(),
                                    Role::Code,
                                    format!("L{}", note.anchor.line),
                                    Role::Key,
                                ));
                            }
                            if count == 0 {
                                panel = panel.child(label("没有待处理请求", MUTED, Role::Hint));
                            }
                        }
                        Section::FileTypes => {
                            let mut types = HashMap::<&str, usize>::new();
                            for path in project.files.iter().filter(|p| public_path(p)) {
                                let ext = Path::new(path)
                                    .extension()
                                    .and_then(|x| x.to_str())
                                    .filter(|s| s.len() < 20)
                                    .unwrap_or("—");
                                *types.entry(ext).or_default() += 1;
                            }
                            let mut sorted: Vec<_> = types.into_iter().collect();
                            sorted.sort_unstable_by_key(|(ext, n)| (std::cmp::Reverse(*n), *ext));
                            panel = panel.child(heading("文件类型"));
                            for (ext, n) in sorted.into_iter().take(20) {
                                panel = panel.child(panel_row(
                                    ext.to_owned(),
                                    Role::Code,
                                    n.to_string(),
                                    Role::Number,
                                ));
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }
        panel.into_any_element()
    }
}
