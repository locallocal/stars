use super::chat::Action as Chat;
use super::*;
use crate::session::Quota;

const QUOTA_GAP: f32 = 10.;
const QUOTA_CELLS: usize = 15;

pub(super) fn quota_width() -> Pixels {
    Role::Number.width_for(QUOTA_CELLS) * 2. + px(QUOTA_GAP)
}

pub(super) fn remaining(q: Quota) -> String {
    let t = q.resets_at - chrono::Local::now().timestamp();
    if q.resets_at == 0 {
        "—".into()
    } else if t <= 0 {
        "更新中".ui_text().to_string()
    } else if t >= 86400 {
        format!("{}d{:02}h", t / 86400, t % 86400 / 3600)
    } else {
        format!("{}h{:02}m", t / 3600, t % 3600 / 60)
    }
}
pub(super) fn tree(sessions: &[Session], root: &Path) -> Vec<(usize, usize)> {
    let mut children: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
    for (i, s) in sessions.iter().enumerate().filter(|(_, s)| s.root == root) {
        let parent = s
            .link
            .parent
            .filter(|p| sessions.iter().any(|s| s.id == *p && s.root == root));
        children.entry(parent).or_default().push(i);
    }
    let mut seen = HashSet::new();
    let mut stack = vec![(None, 0)];
    let mut out = vec![];
    while let Some((id, depth)) = stack.pop() {
        if let Some(indices) = children.get(&id) {
            for &i in indices.iter().rev() {
                if seen.insert(i) {
                    stack.push((Some(sessions[i].id), depth + 1));
                }
            }
        }
        if let Some(id) = id
            && let Some(i) = sessions.iter().position(|s| s.id == id)
        {
            out.push((i, depth - 1));
        }
    }
    out
}
impl Workspace {
    pub(super) fn profile_label(&self, id: i64) -> String {
        self.profiles
            .iter()
            .find(|p| id != 0 && p.id == id)
            .map_or_else(|| "默认".ui_text().to_string(), |p| p.label.clone())
    }
    pub(super) fn quota_strip(&self) -> Div {
        let l = self.library.active().and_then(|s| {
            self.limits
                .iter()
                .find(|l| l.profile == s.link.profile && l.agent == s.agent)
        });
        let mut bar = row().gap(px(QUOTA_GAP)).w(quota_width()).flex_shrink_0();
        for (key, q, k) in [
            ("5h", l.and_then(|l| l.five), 0),
            ("7d", l.and_then(|l| l.week), 1),
        ] {
            let hint = if l.is_some_and(|l| l.local[k]) {
                "*"
            } else {
                ""
            };
            let text = q.map_or_else(
                || format!("{key} —"),
                |q| format!("{key}{hint} {:.0}% {}", q.used_pct, remaining(q)),
            );
            let c = match q {
                Some(q) if q.used_pct >= 95. => RED,
                Some(q) if q.used_pct >= 85. => GOLD,
                Some(_) => BLUE,
                None => MUTED,
            };
            bar = bar.child(
                label(text, c, Role::Number)
                    .w(Role::Number.width_for(QUOTA_CELLS))
                    .truncate(),
            );
        }
        bar
    }
    pub(super) fn profile_panel(&self, cx: &Cx) -> Div {
        let hint = "选择后仅影响新会话。独立账号使用专属 HOME 和 CLI 配置目录，需要首次登录。已有会话保持原账号。";
        let mut list = col().gap(px(9.)).child(
            div()
                .text_color(rgb(SUB))
                .typography(Role::Hint)
                .child(hint.ui_text()),
        );
        for p in &self.profiles {
            let chosen = self.profile == p.id;
            list = list.child(
                row()
                    .gap(px(6.))
                    .child(
                        self.button(("account", p.id as usize), Act::Account(p.id), cx)
                            .flex_1()
                            .min_w_0()
                            .h(Role::Emphasis.line_height() + Role::Hint.line_height() + px(12.))
                            .bg(rgb(if chosen { 0x27221f } else { CODE }))
                            .child(icon(
                                if chosen { "check" } else { "profile" },
                                if chosen { GOLD } else { MUTED },
                                16.,
                            ))
                            .child(
                                col()
                                    .min_w_0()
                                    .child(
                                        label(self.profile_label(p.id), MAIN, Role::Emphasis)
                                            .truncate(),
                                    )
                                    .child(label(
                                        if p.id == 0 {
                                            "沿用系统环境"
                                        } else {
                                            "独立配置目录"
                                        },
                                        MUTED,
                                        Role::Hint,
                                    )),
                            ),
                    )
                    .child(
                        self.button(("cap", p.id as usize), Act::Modal(Dialog::Budget(p.id)), cx)
                            .child(label("本地预算", BLUE, Role::Body)),
                    ),
            );
        }
        list.child(
            self.button("add-profile", Act::Modal(Dialog::AddProfile), cx)
                .bg(rgb(RAISED))
                .h(px(36.))
                .justify_center()
                .child(icon("plus", GOLD, 15.))
                .child(label("新建隔离账号", GOLD, Role::Emphasis)),
        )
        .child(
            self.button("open-usage", Act::Dashboard, cx)
                .child(icon("activity", BLUE, 14.))
                .child(label("到观星台查看配额与用量", SUB, Role::Body)),
        )
    }
    pub(super) fn branch_panel(&self, kind: &'static str, cx: &Cx) -> Div {
        let Some(s) = self.library.active() else {
            return col();
        };
        let details = match kind {
            "review" => {
                "向另一个 Agent 发起独立只读审查。完成后可在子会话将报告回传。只读要求写入提示词，实际权限由 CLI 控制。"
            }
            "fork" => "创建关联分支会话，在同一工作树从已有结论探索其他方案。",
            _ => {
                "将当前目标、最新结论、变更文件和未解决批注整理成可编辑的交接包。原会话会继续运行。"
            }
        };
        let mut body = col()
            .gap(px(8.))
            .child(
                row()
                    .gap(px(7.))
                    .child(preset(&s.agent).icon(16.))
                    .child(label(
                        format!("{}  #{}", preset(&s.agent).name, s.id),
                        MAIN,
                        Role::Emphasis,
                    ))
                    .child(grow())
                    .child(tag(self.profile_label(self.profile))),
            )
            .child(
                div()
                    .typography(Role::Body)
                    .text_color(rgb(SUB))
                    .child(details.ui_text()),
            )
            .child(label("选择接收方 · 启动后检查草稿再发送", GOLD, Role::Hint));
        if kind == "review" && s.agent == "shell" {
            return body.child(label(
                "请先选择接收审查报告的 Agent 会话。",
                GOLD,
                Role::Hint,
            ));
        }
        if kind == "fork" && s.pid.is_some() && s.agent != "shell" {
            body = body.child(
                self.button("fork-native", Act::Chat(Chat::Insert("/fork".into())), cx)
                    .child(label(
                        "在当前会话填入 /fork（需 CLI 支持）",
                        BLUE,
                        Role::Body,
                    )),
            );
        }
        let mut n = 0usize;
        for p in AGENTS {
            if !self.launcher.available.contains(&p.id) {
                continue;
            }
            n += 1;
            body = body.child(
                self.button(("child", n), Act::Child(kind, p.id), cx)
                    .bg(rgb(RAISED))
                    .h(px(37.))
                    .child(p.icon(16.))
                    .child(label(p.name, MAIN, Role::Body))
                    .child(grow())
                    .when(s.agent == p.id, |d| {
                        d.child(label("独立新会话", SUB, Role::Caption))
                    })
                    .child(icon("right", SUB, 13.)),
            );
        }
        body.child(
            self.button("setup-target", Act::Modal(Dialog::Programs), cx)
                .child(label("配置其他 CLI", BLUE, Role::Body)),
        )
    }
    pub(super) fn launch_ring(&self, cx: &Cx) -> Div {
        let selected = AGENTS[self.dialog.index.min(AGENTS.len() - 1)];
        let ready = self.launcher.available.contains(&selected.id);
        let mut orbit = col()
            .relative()
            .w(px(420.))
            .h(px(294.))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .top(px(28.))
                    .left(px(44.))
                    .w(px(332.))
                    .h(px(238.))
                    .border_1()
                    .border_color(rgb(LINE))
                    .rounded_full(),
            )
            .child(
                col()
                    .items_center()
                    .gap(px(7.))
                    .child(selected.icon(32.))
                    .child(label(selected.name, MAIN, Role::Heading))
                    .child(
                        self.button(
                            "quick-go",
                            if ready {
                                Act::Start(selected.id)
                            } else {
                                Act::Modal(Dialog::Programs)
                            },
                            cx,
                        )
                        .h(Role::Emphasis.line_height() + px(10.))
                        .bg(rgb(RAISED))
                        .child(label(
                            if ready {
                                "↵ 启动会话"
                            } else {
                                "配置程序"
                            },
                            if ready { GOLD } else { SUB },
                            Role::Emphasis,
                        )),
                    ),
            );
        for (i, p) in AGENTS.iter().enumerate() {
            let ready = self.launcher.available.contains(&p.id);
            let action = if ready {
                Act::Start(p.id)
            } else {
                Act::Modal(Dialog::Programs)
            };
            let angle = i as f32 * std::f32::consts::TAU / AGENTS.len() as f32;
            orbit = orbit.child(
                self.button(("quick", i), action, cx)
                    .absolute()
                    .left(px(181. + 166. * angle.sin()))
                    .top(px(128. - 119. * angle.cos()))
                    .w(px(58.))
                    .h(px(38.))
                    .rounded(px(17.))
                    .px_0()
                    .justify_center()
                    .border_1()
                    .border_color(rgb(if self.dialog.index == i { GOLD } else { LINE }))
                    .bg(rgb(if self.dialog.index == i {
                        0x2c2216
                    } else {
                        RAISED
                    }))
                    .child(
                        p.icon(17.)
                            .when(!ready && self.dialog.index != i, |logo| logo.opacity(0.55)),
                    )
                    .child(label(
                        if i < 10 {
                            ((i + 1) % 10).to_string()
                        } else {
                            String::new()
                        },
                        if self.dialog.index == i { GOLD } else { SUB },
                        Role::Key,
                    )),
            );
        }
        col()
            .items_center()
            .gap(px(9.))
            .child(orbit)
            .child(label(
                "数字键 1–0 选择，方向键切换，回车启动",
                SUB,
                Role::Hint,
            ))
            .child(
                row()
                    .gap(px(6.))
                    .child(
                        self.button("quick-account", Act::Modal(Dialog::Profiles), cx)
                            .flex_shrink()
                            .min_w_0()
                            .child(icon("profile", GOLD, 14.))
                            .child(
                                label(cut(&self.profile_label(self.profile), 18), GOLD, Role::Body)
                                    .truncate(),
                            ),
                    )
                    .child(
                        self.button("quick-tree", Act::Modal(Dialog::Trees), cx)
                            .flex_shrink()
                            .min_w_0()
                            .child(icon("branch", BLUE, 14.))
                            .child(
                                label(
                                    self.project.as_ref().map_or_else(
                                        || "打开项目".ui_text().to_string(),
                                        |p| cut(&p.branch, 20),
                                    ),
                                    BLUE,
                                    Role::Code,
                                )
                                .truncate(),
                            ),
                    ),
            )
    }
    pub(super) fn browser_panel(&self, cx: &Cx) -> Div {
        let (address, color, action) = if self.inspector.address.is_empty() {
            (
                "输入 localhost 地址…".ui_text().to_string(),
                MUTED,
                Act::Modal(Dialog::Address),
            )
        } else {
            (
                self.inspector.address.clone(),
                MAIN,
                Act::Browser(self.inspector.address.clone()),
            )
        };
        let field = self
            .button("local-address", Act::Modal(Dialog::Address), cx)
            .h(px(36.))
            .bg(rgb(CODE))
            .border_1()
            .border_color(rgb(LINE))
            .child(fitted_label(address, color, Role::Code))
            .child(icon("open", SUB, 13.));
        let control = |id: &'static str, action, title: &'static str, tint, role| {
            self.button(id, action, cx)
                .h_auto()
                .min_h(px(32.))
                .py(px(5.))
                .max_w_full()
                .justify_center()
                .child(
                    label(title, tint, role)
                        .min_w_0()
                        .whitespace_normal()
                        .text_center(),
                )
        };
        // Wrap at the actual translated button widths, including the current font size.
        let controls = row()
            .flex_shrink_0()
            .flex_wrap()
            .gap(px(7.))
            .child(
                control("show-host", action, "打开浮窗", GOLD, Role::Emphasis)
                    .bg(rgb(RAISED))
                    .flex_auto(),
            )
            .child(
                control("close-host", Act::HideBrowser, "关闭浮窗", SUB, Role::Body).flex_auto(),
            );
        let hint = "在浮窗启用 Design，选择页面元素。确认后，选择器、结构、样式和截图路径将加入 Chat 草稿。";
        let mut panel = col()
            .id("browser-inspector")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(14.))
            .gap(px(11.))
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(7.))
                    .child(icon("browser", BLUE, 15.))
                    .child(
                        label("预览与 Design Mode", MAIN, Role::Heading)
                            .min_w_0()
                            .whitespace_normal(),
                    ),
            )
            .child(field)
            .child(controls)
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(rgb(SUB))
                    .typography(Role::Hint)
                    .child(hint.ui_text()),
            );
        if let Some(text) = &self.inspector.picked {
            panel = panel
                .child(
                    div()
                        .flex_shrink_0()
                        .bg(rgb(CODE))
                        .p(px(9.))
                        .typography(Role::Code)
                        .child(cut(text, 280)),
                )
                .child(
                    control(
                        "insert-selection",
                        Act::Chat(Chat::UseSelection),
                        "加入当前 Agent 草稿",
                        BLUE,
                        Role::Emphasis,
                    )
                    .bg(rgb(RAISED)),
                );
        }
        if let Some(p) = &self.project {
            panel = panel.child(
                label("项目预览文件", MUTED, Role::Emphasis)
                    .flex_shrink_0()
                    .whitespace_normal()
                    .mt(px(9.)),
            );
            let files = p.files.iter().filter(|s| {
                !s.starts_with('.')
                    && s.rsplit_once('.').is_some_and(|(_, ext)| {
                        matches!(
                            ext.to_lowercase().as_str(),
                            "html"
                                | "htm"
                                | "pdf"
                                | "md"
                                | "markdown"
                                | "png"
                                | "jpg"
                                | "jpeg"
                                | "svg"
                                | "gif"
                                | "heic"
                                | "webp"
                                | "mp4"
                                | "m4v"
                                | "mov"
                                | "mp3"
                                | "wav"
                                | "m4a"
                                | "flac"
                                | "aac"
                                | "webm"
                                | "avif"
                        )
                    })
            });
            for (i, file) in files.take(100).enumerate() {
                panel = panel.child(
                    self.button(("media", i), Act::Browser(file.clone()), cx)
                        .child(icon("files", SUB, 14.))
                        .child(
                            label(file.clone(), SUB, Role::Code)
                                .min_w_0()
                                .flex_1()
                                .truncate(),
                        )
                        .child(icon("open", MUTED, 11.)),
                );
            }
        }
        col().min_h_0().flex_1().child(panel)
    }
}
