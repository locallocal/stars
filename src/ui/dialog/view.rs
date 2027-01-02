//! Shared modal frame and content for workspace dialogs.
use super::*;
use crate::ui::launcher::{FILTERS, ProgramStatus};
use crate::ui::settings::shortcuts::Binding;

fn paragraph(s: impl UiText) -> Div {
    div()
        .text_color(rgb(SUB))
        .typography(Role::Body)
        .child(s.ui_text())
}

impl Workspace {
    fn single_field(&self, placeholder: &'static str, cx: &Cx) -> Div {
        let (line, index) =
            self.dialog
                .form
                .single_line(Some(&self.marked), placeholder.ui_text(), None);
        row()
            .debug_selector(|| "dialog-input".into())
            .h(px(39.))
            .flex_shrink_0()
            .w_full()
            .bg(rgb(CODE))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(0x87602c))
            .px(px(10.))
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                    w.focus.focus(win);
                    w.marked.clear();
                    w.dialog.form.click_at(index(e.position.x), e.click_count);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(line)
    }
    pub(in crate::ui) fn modal(
        &self,
        dialog: &Dialog,
        viewport: Size<Pixels>,
        cx: &Cx,
    ) -> AnyElement {
        // Project messages share the IME-aware field but render inline in the thread.
        if self.project_composing() {
            return div().absolute().into_any_element();
        }
        if self.bot_editor_open() {
            return self.bot_editor(viewport, cx);
        }
        let title = dialog.title();
        let mut body = col()
            .id("modal-body")
            .w(px(if matches!(dialog, Dialog::Jump) {
                640.
            } else {
                460.
            }))
            .max_h(relative(0.88))
            .overflow_y_scroll()
            .p(px(19.))
            .gap(px(12.))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(14.))
            .bg(rgb(SURFACE))
            .shadow_lg()
            .child(
                row()
                    .w_full()
                    .child(icon("logo", GOLD, 18.))
                    .gap(px(9.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .typography(Role::Heading)
                            .text_color(rgb(MAIN))
                            .child(title),
                    )
                    .child(self.glyph("dismiss", "x", Act::Dismiss, cx)),
            );
        let cancel = || {
            self.button("cancel", Act::Dismiss, cx)
                .child(label("取消", SUB, Role::Body))
        };
        let danger = |id, title, act| {
            self.button(id, act, cx)
                .bg(rgb(0x371e28))
                .child(label(title, RED, Role::Emphasis))
        };
        match dialog {
            Dialog::FileChanges(file) => {
                use inspector::FileAction;
                let paths = file
                    .as_ref()
                    .map_or_else(|| self.inspector.unsaved_paths(), |path| vec![path.clone()]);
                let discard = if file.is_some() {
                    FileAction::Discard
                } else {
                    FileAction::DiscardAndQuit
                };
                body = body
                    .children(
                        paths
                            .into_iter()
                            .map(|path| paragraph(path.display().to_string())),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(cancel())
                            .child(grow())
                            .child(danger("discard-file", "放弃更改", Act::EditFile(discard)))
                            .when(file.is_some(), |row| {
                                row.child(self.primary(
                                    "save-close",
                                    "保存",
                                    Act::EditFile(FileAction::SaveAndClose),
                                    cx,
                                ))
                            }),
                    );
            }
            Dialog::Note => return self.note_dialog(cx),
            Dialog::Field(..) => body = self.text_field(body, cx),
            Dialog::Branch(kind) => body = body.child(self.branch_panel(kind, cx)),
            Dialog::Quick => return self.quick_launcher(viewport, cx),
            Dialog::Space(spaces::Form::Manage) => {
                for space in &self.workspace.catalog.spaces {
                    let id = space.id;
                    let current = id == self.workspace.catalog.active;
                    body = body.child(
                        row()
                            .gap(px(8.))
                            .flex_none()
                            .child(fitted_label(
                                self.workspace.space_name(id),
                                if current { GOLD } else { MAIN },
                                Role::Emphasis,
                            ))
                            .child(tag(space.projects.to_string()))
                            .child(
                                self.button(
                                    ("rename-space", id as usize),
                                    Act::Space(spaces::Action::Form(spaces::Form::Rename(id))),
                                    cx,
                                )
                                .child(label(
                                    "重命名",
                                    SUB,
                                    Role::Body,
                                )),
                            )
                            .when(!current, |b| {
                                b.child(
                                    self.button(
                                        ("delete-space", id as usize),
                                        Act::Space(spaces::Action::Form(spaces::Form::Delete(id))),
                                        cx,
                                    )
                                    .child(label(
                                        "删除",
                                        RED,
                                        Role::Body,
                                    )),
                                )
                            }),
                    );
                }
                body = body.child(self.primary(
                    "add-space",
                    "新建工作区",
                    Act::Space(spaces::Action::Form(spaces::Form::Create)),
                    cx,
                ));
            }
            Dialog::Space(spaces::Form::Delete(id)) => {
                body = body
                    .child(label(self.workspace.space_name(*id), MAIN, Role::Emphasis))
                    .child(paragraph("仅可删除空工作区，项目文件会保留。"))
                    .child(
                        row()
                            .justify_end()
                            .gap(px(8.))
                            .child(cancel())
                            .child(danger("delete-space", "删除工作区", Act::Submit)),
                    );
            }
            Dialog::Space(form) => {
                body = body.child(self.single_field("名称", cx));
                if let spaces::Form::Add(root) = form {
                    body = body.child(self.project_setup(root, cx));
                }
                let verb = match form {
                    spaces::Form::Add(_) => "添加项目",
                    spaces::Form::Create => "新建工作区",
                    _ => "保存",
                };
                body = body.child(
                    row().justify_end().gap(px(8.)).child(cancel()).child(
                        self.primary("space-submit", verb, Act::Submit, cx)
                            .debug_selector(|| "space-submit".into()),
                    ),
                );
            }
            Dialog::AddProfile => {
                let hint = "使用独立 HOME、配置和日志目录。请勿在此输入密钥。";
                body = body
                    .child(self.single_field("账号别名，例如 Work", cx))
                    .child(paragraph(hint))
                    .child(self.primary("add-p", "创建并选用", Act::Submit, cx));
            }
            Dialog::Address => {
                body = body
                    .child(self.single_field("localhost:3000 或项目内路径", cx))
                    .child(paragraph("仅访问本机回环地址和项目内的预览文件。"))
                    .child(self.primary("browse", "打开预览", Act::Submit, cx));
            }
            Dialog::DeleteProfile(id) => {
                body = body
                    .child(
                        label(
                            tr!("确定删除账号“{0}”吗？", self.profile_label(*id)),
                            MAIN,
                            Role::Emphasis,
                        )
                        .whitespace_normal(),
                    )
                    .child(paragraph(
                        "账号将从列表中移除，历史用量、本地配置和日志目录会保留。",
                    ))
                    .child(paragraph("此账号的历史会话仍可查看，但无法重新启动。"))
                    .when(self.profile == *id, |body| {
                        body.child(
                            paragraph("删除后，新会话将使用默认账号。")
                                .debug_selector(|| "profile-delete-fallback".into()),
                        )
                    })
                    .child(
                        row().justify_end().gap(px(8.)).child(cancel()).child(
                            danger(
                                "confirm-delete-profile",
                                "删除账号",
                                Act::DeleteProfile(*id),
                            )
                            .debug_selector(|| "confirm-delete-profile".into()),
                        ),
                    );
            }
            Dialog::Budget(id) => {
                body = body.child(self.budget_fields(*id, cx)).child(
                    row().justify_end().gap(px(8.)).child(cancel()).child(
                        self.primary("save-cap", "保存预算", Act::Submit, cx)
                            .debug_selector(|| "save-cap".into()),
                    ),
                );
            }
            Dialog::Programs => body = self.programs_form(body, cx),
            Dialog::Trees => body = self.tree_choices(body, cx),
            Dialog::Create => {
                body = body
                    .child(paragraph(
                        "从当前 HEAD 在应用数据目录的 worktrees 下创建独立工作树，未提交的修改保留在原工作区。",
                    ))
                    .child(self.single_field("名称，例如 auth-refactor", cx))
                    .child(label(
                        format!("wt/{}", cut(&self.dialog.form.text, 42)),
                        GOLD,
                        Role::Code,
                    ))
                    .child(label(
                        "可用英文字母、数字、连字符和下划线",
                        MUTED,
                        Role::Hint,
                    ))
                    .child(
                        row()
                            .justify_end()
                            .gap(px(8.))
                            .child(cancel())
                            .child(self.primary("submit", "创建并打开", Act::Submit, cx)),
                    );
            }
            Dialog::Jump => body = self.jump_choices(body, cx),
            Dialog::Info => body = self.about_stars(body),
            Dialog::Metrics => body = self.session_metrics(body, cx),
            Dialog::Remove(root) => {
                body = body
                    .child(paragraph(tr!(
                        "移除 {0} 会清除项目 Bot、会话索引、任务和自动化记录。项目文件、分支和工作树均保留。",
                        self.workspace.project_name(root)
                    )))
                    .child(row().justify_end().child(cancel()).child(danger(
                        "forget",
                        "移除记录",
                        Act::Remove(root.clone()),
                    )));
            }
            Dialog::Confirm {
                target,
                ports,
                unknown,
                running,
            } => {
                if !ports.is_empty() {
                    body = body.child(
                        div().typography(Role::Number).text_color(rgb(GOLD)).child(
                            ports
                                .iter()
                                .map(|p| format!(":{p}"))
                                .collect::<Vec<_>>()
                                .join("   "),
                        ),
                    );
                }
                if *unknown {
                    body = body.child(paragraph("无法完全检查子进程的监听端口。"));
                }
                body = body
                    .child(paragraph(if target.is_none() {
                        tr!(
                            "退出会终止 {0} 个会话及其子进程。可最小化窗口，让任务继续运行。",
                            running
                        )
                    } else {
                        "终止后无法恢复进程。保留运行可在侧栏重新进入会话。"
                            .ui_text()
                            .to_string()
                    }))
                    .child(self.primary("keep", "保持后台运行并隐藏", Act::Keep(*target), cx))
                    .child(
                        row()
                            .justify_end()
                            .gap(px(8.))
                            .child(cancel())
                            .child(danger("end", "终止并关闭", Act::End(*target))),
                    );
            }
            Dialog::Paste(_, s) => {
                body = body
                    .child(paragraph(tr!(
                        "剪贴板含 {0} 行，粘贴可能直接执行命令。",
                        s.lines().count()
                    )))
                    .child(row().justify_end().child(cancel()).child(self.primary(
                        "paste",
                        "继续粘贴",
                        Act::ConfirmPaste,
                        cx,
                    )));
            }
        }
        div()
            .id("scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x04060cc0))
            .child(body)
            .into_any_element()
    }
    fn text_field(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        let ed = &self.dialog.form;
        let (text, index) = ed.multiline(
            Some(&self.marked),
            SharedString::default(),
            &self.dialog.form_scroll,
        );
        body = body
            .child(
                div()
                    .id("form-text")
                    .debug_selector(|| "form-text".into())
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                            w.focus.focus(win);
                            w.marked.clear();
                            w.dialog.form.click_at(index(e.position), e.click_count);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .track_scroll(&self.dialog.form_scroll)
                    .border_1()
                    .border_color(rgb(if ed.all { BLUE } else { GOLD }))
                    .rounded(px(7.))
                    .p(px(12.))
                    .bg(rgb(CODE))
                    .min_h(px(76.))
                    .max_h(px(210.))
                    .overflow_y_scroll()
                    .typography(Role::Body)
                    .child(text),
            )
            .child(
                row()
                    .child(label("⇧ ↵ 换行    ⌘ A 全选    Esc 取消", MUTED, Role::Key).truncate())
                    .child(grow())
                    .child(self.primary("field-ok", "确认  ↵", Act::Submit, cx)),
            );

        body
    }
    fn programs_form(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        let guidance = if let Some(agent) = AGENTS
            .iter()
            .find(|p| self.launcher.status(p.id) == ProgramStatus::InvalidPath)
        {
            ProgramStatus::InvalidPath.description(self.launcher.launchers.contains_key(agent.id))
        } else if AGENTS
            .iter()
            .any(|p| self.launcher.status(p.id) == ProgramStatus::DesktopOnly)
        {
            ProgramStatus::DesktopOnly.description(false)
        } else {
            "默认从系统路径查找。也可选择本机已安装、可信的 CLI 程序。更改只影响之后新开的会话。"
        };
        body = body.child(paragraph(guidance));
        for p in AGENTS {
            let status = self.launcher.status(p.id);
            body = body.child(
                row()
                    .gap(px(9.))
                    .h(Role::Emphasis.line_height() + Role::Code.line_height() + px(6.))
                    .flex_shrink_0()
                    .child(p.icon(17.))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .child(
                                row()
                                    .gap(px(6.))
                                    .child(fitted_label(p.name, MAIN, Role::Emphasis))
                                    .when_some(self.launcher.qoder_choice(p.id), |r, edition| {
                                        r.child(tag(edition))
                                    })
                                    .child(dot(status.color()))
                                    .child(
                                        label(status.label(), status.color(), Role::Badge)
                                            .max_w(relative(0.45))
                                            .truncate(),
                                    ),
                            )
                            .child(self.launcher.program_location(*p)),
                    )
                    .when(self.launcher.launchers.contains_key(p.id), |d| {
                        d.child(
                            self.button(
                                SharedString::from(format!("reset-{}", p.id)),
                                Act::Reset(p.id),
                                cx,
                            )
                            .child(label("重置", SUB, Role::Body)),
                        )
                    })
                    .child(
                        self.button(p.id, Act::Pick(p.id), cx)
                            .bg(rgb(RAISED))
                            .child(label("选择程序", BLUE, Role::Body)),
                    ),
            );
        }
        body.child(
            row()
                .gap(px(7.))
                .child(
                    self.button("programs-detect", Act::Detect, cx)
                        .child(icon("reload", SUB, 13.))
                        .child(label("重新检测", SUB, Role::Body)),
                )
                .child(grow())
                .child(self.primary("done", "完成", Act::Dismiss, cx)),
        )
    }
    fn tree_choices(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        if let Some(p) = &self.project
            && p.is_git
        {
            for (i, t) in p.worktrees.iter().enumerate() {
                body = body.child(
                    self.button(("wt", i), Act::Inspect(t.path.clone()), cx)
                        .h(Role::Emphasis.line_height() + Role::Code.line_height() + px(10.))
                        .child(icon(
                            "branch",
                            if t.path == p.root { GOLD } else { SUB },
                            15.,
                        ))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(label(t.branch.clone(), MAIN, Role::Emphasis).truncate())
                                .child(
                                    label(t.path.to_string_lossy().into_owned(), MUTED, Role::Code)
                                        .truncate(),
                                ),
                        )
                        .when(t.path == p.root, |d| d.child(icon("check", GREEN, 14.))),
                );
            }
            body = body.child(self.primary("create", "新建工作树", Act::Modal(Dialog::Create), cx));
        } else {
            body = body.child(paragraph(
                "此目录没有 Git 工作树，请打开已提交过的 Git 仓库。",
            ));
        }
        body = body.child(
            self.button("add-proj", Act::Open, cx)
                .child(icon("folder", SUB, 14.))
                .child("打开其他项目".ui_text()),
        );

        body
    }
    fn jump_choices(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        body = body.child(self.single_field("搜索环境、项目、会话、任务助手、外部任务或命令…", cx));
        let results = self.results();
        if results.is_empty() {
            body = body.child(label("没有匹配结果", SUB, Role::Body));
        }
        let mut list = col().gap(px(3.));
        let count = results.len();
        let offset = self
            .dialog
            .index
            .saturating_sub(4)
            .min(count.saturating_sub(9));
        for (n, (name, act)) in results.into_iter().enumerate().skip(offset).take(9) {
            list = list.child(
                self.button(("result", n), act, cx)
                    .when(n == self.dialog.index, |d| d.bg(rgb(RAISED)))
                    .child(
                        label(
                            name,
                            if n == self.dialog.index { GOLD } else { SUB },
                            if n == self.dialog.index {
                                Role::Emphasis
                            } else {
                                Role::Body
                            },
                        )
                        .truncate(),
                    ),
            );
        }
        body = body.child(list).child(
            row()
                .gap(px(8.))
                .child(
                    self.button("jump-filter", Act::JumpFilter, cx)
                        .child(keycap("Tab"))
                        .child(label(
                            if self.dialog.form.text.starts_with('@') {
                                "任务助手"
                            } else {
                                FILTERS[self.dialog.jump_filter]
                            },
                            GOLD,
                            Role::Body,
                        )),
                )
                .child(label(count.to_string(), SUB, Role::Number))
                .child(grow())
                .child(
                    label(
                        "↵ 打开    Esc 关闭    ↑↓ 移动    @ 任务助手",
                        SUB,
                        Role::Key,
                    )
                    .truncate(),
                ),
        );

        body
    }
    fn about_stars(&self, mut body: Stateful<Div>) -> Stateful<Div> {
        let about = "会话直接启动本机 CLI。SQLite 保存本地项目、批注、用量、编排任务、助手自动化与工作摘要。重新启动已停止的会话会创建新进程，历史对话由各 CLI 管理。";
        body = body
            .child(paragraph("Rust  ·  GPUI  ·  Ghostty VT"))
            .child(paragraph(about));
        for (title, key) in [
            ("终端 ↔ 对话", Binding::Chat),
            ("会话交接", Binding::Handoff),
            ("跨 Agent 审查", Binding::Review),
            ("任务编排", Binding::Runs),
            ("左右分屏", Binding::Split),
            ("上下分屏", Binding::Stack),
            ("移至独立窗口", Binding::Detach),
            ("新建会话", Binding::New),
            ("打开项目", Binding::Open),
            ("打开 Shell", Binding::Shell),
            ("切换活跃会话", Binding::Cycle),
            ("快速搜索", Binding::Jump),
            ("切换沉浸模式", Binding::Side),
            ("文件与变更", Binding::Drawer),
            ("关闭当前会话", Binding::Close),
        ] {
            body = body.child(
                row()
                    .justify_between()
                    .child(label(title, SUB, Role::Body))
                    .child(keycap(self.shortcut_label(key))),
            );
        }

        body
    }
    fn session_metrics(&self, mut body: Stateful<Div>, cx: &Cx) -> Stateful<Div> {
        if let Some(s) = self.library.active() {
            let m = &s.metrics;
            body = body.child(
                row()
                    .child(
                        label(self.profile_label(s.link.profile), GOLD, Role::Emphasis)
                            .min_w_0()
                            .truncate(),
                    )
                    .child(grow())
                    .child(self.quota_strip()),
            );
            if !m.effort.is_empty() {
                body = body.child(label(tr!("推理强度 · {0}", m.effort), SUB, Role::Hint));
            }
            body = body.child(
                label(
                    format!("{}   ·   {}", preset(&s.agent).name, m.model),
                    MAIN,
                    Role::Emphasis,
                )
                .truncate(),
            );
            for (k, v) in [
                ("输入", m.input),
                ("输出", m.output),
                ("缓存读取", m.cache_read),
                ("缓存写入", m.cache_write),
                ("总计", m.tokens),
            ] {
                body = body.child(
                    row()
                        .justify_between()
                        .child(label(k, SUB, Role::Body))
                        .child(label(
                            if m.tokens == 0 {
                                "—".into()
                            } else {
                                v.to_string()
                            },
                            MAIN,
                            Role::Number,
                        )),
                );
            }
            if let Some(ctx) = m.context_pct {
                body = body.child(label(
                    tr!("上下文占用  {0}%", format_args!("{ctx:.1}")),
                    if ctx >= 80. { GOLD } else { SUB },
                    Role::Body,
                ));
            }
            if let Some(code) = m.exit_code {
                body = body.child(label(tr!("上条命令退出码   {0}", code), SUB, Role::Hint));
            }
        }
        body = body
            .child(
                self.button("go-dashboard", Act::Dashboard, cx)
                    .bg(rgb(RAISED))
                    .child(label("查看用量与监控", BLUE, Role::Emphasis)),
            )
            .child(paragraph(
                "配额来自 CLI 或标 * 的本地预算。未提供的数据以横线表示。",
            ));

        body
    }
}
