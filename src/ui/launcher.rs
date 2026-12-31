use super::*;
pub(super) const FILTERS: [&str; 7] = ["全部", "主机", "项目", "会话", "Bots", "Issues", "命令"];
fn score(name: &str, query: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(0);
    }
    let value = name.to_lowercase();
    if let Some(pos) = value.find(query) {
        return Some(pos.min(99));
    }
    let mut rest = value.as_str();
    let mut cost = 100;
    for c in query.chars().filter(|c| !c.is_whitespace()) {
        let offset = rest.find(c)?;
        cost += offset;
        rest = &rest[offset + c.len_utf8()..];
    }
    Some(cost)
}

impl Workspace {
    pub(super) fn results(&self) -> Vec<(String, Act)> {
        let mut entries: Vec<(String, Act)> = vec![
            ("打开项目".into(), Act::Open),
            ("Needs You · 待处理".into(), Act::Bots(bots::Action::Inbox)),
            ("新建会话".into(), Act::New),
            ("Observatory · 观星台".into(), Act::Dashboard),
            (
                "Constellation · 星阵编排".into(),
                Act::Deck(Some(Deck::Runs)),
            ),
            ("Race · 多 Agent 竞速".into(), Act::Deck(Some(Deck::Race))),
            ("@ Bots · 常驻星使".into(), Act::Deck(Some(Deck::Bots))),
            (
                "Issues · GitHub / Linear / Jira".into(),
                Act::Deck(Some(Deck::Issues)),
            ),
            (
                "Hosts · 宿主机与云沙箱".into(),
                Act::Deck(Some(Deck::Hosts)),
            ),
            ("Remote · 移动接管".into(), Act::Deck(Some(Deck::Remote))),
            (
                "Marketplace · 扩展与主题".into(),
                Act::Deck(Some(Deck::Extensions)),
            ),
            ("左右分屏".into(), Act::Pane(panes::Action::Split(false))),
            ("上下分屏".into(), Act::Pane(panes::Action::Split(true))),
            ("独立副窗".into(), Act::Pane(panes::Action::Detach)),
            ("账号与配额".into(), Act::Modal(Dialog::Profiles)),
            ("Browser · 网页预览".into(), Act::Panel("browser")),
            ("Prompts · 提示词".into(), Act::Panel("prompts")),
            ("Files · 浏览文件".into(), Act::Tab(false)),
            ("Diff · 查看变更".into(), Act::Tab(true)),
        ];
        if self.project.as_ref().is_some_and(|p| p.is_git) {
            entries.push(("新建 Worktree".into(), Act::Modal(Dialog::Create)));
        }
        if self.active().is_some() {
            entries.extend([
                ("Terminal ↔ Chat".into(), Act::Chat(chat::Action::Toggle)),
                (
                    "交棒 · Handoff".into(),
                    Act::Modal(Dialog::Branch("handoff")),
                ),
                ("独立审查".into(), Act::Modal(Dialog::Branch("review"))),
                ("分叉会话".into(), Act::Modal(Dialog::Branch("fork"))),
            ]);
        }
        for (text, _) in &mut entries {
            if let Some(localized) = crate::extensions::locale::translate(text) {
                *text = localized;
            }
        }
        for s in &self.sessions {
            entries.push((
                format!(
                    "{}  ·  {}  ·  {}  #{}",
                    self.hosts.name(s.id).unwrap_or("Local"),
                    name(&s.root),
                    preset(&s.agent).name,
                    s.id
                ),
                Act::Session(s.id),
            ));
        }
        for p in PRESETS.iter().filter(|p| self.available.contains(&p.id)) {
            entries.push((format!("{} {}", "启动".ui_text(), p.name), Act::Start(p.id)));
        }
        for root in &self.roots {
            entries.push((
                format!("{} {}", "打开".ui_text(), name(root)),
                Act::Inspect(root.clone()),
            ));
        }
        entries.extend(self.host_results());
        entries.extend(self.bots.jump_bots());
        entries.extend(self.jump_issues());
        let query = self.query.trim().to_lowercase();
        let filter = if query.starts_with('@') {
            4
        } else {
            self.jump_filter
        };
        let q = query.trim_start_matches('@').trim();
        if !q.is_empty()
            && matches!(filter, 0 | 2)
            && let Some(p) = &self.project
        {
            entries.extend(
                p.files
                    .iter()
                    .filter(|f| score(f, q).is_some())
                    .take(40)
                    .map(|f| (f.clone(), Act::File(f.clone(), false))),
            );
        }
        let mut hits = entries
            .into_iter()
            .filter_map(|(text, act)| {
                let group = match &act {
                    Act::Hosts(_) => 1,
                    Act::Inspect(_) | Act::File(..) => 2,
                    Act::Session(_) => 3,
                    Act::Bots(bots::Action::Run(_) | bots::Action::Home) => 4,
                    Act::Issues(issues::Action::Jump(..)) => 5,
                    _ => 6,
                };
                if filter != 0 && filter != group {
                    return None;
                }
                Some((score(&text, q)?, text, act))
            })
            .collect::<Vec<_>>();
        hits.sort_by_key(|(s, _, _)| *s);
        hits.into_iter().map(|(_, text, act)| (text, act)).collect()
    }
    fn primary(&self, id: &'static str, title: &'static str, act: Act, cx: &Cx) -> Stateful<Div> {
        row()
            .id(id)
            .rounded(px(7.))
            .cursor_pointer()
            .flex_shrink_0()
            .on_click(cx.listener(move |w, _, win, cx| w.apply(act.clone(), win, cx)))
            .px(px(15.))
            .justify_center()
            .h(px(33.))
            .bg(rgb(GOLD))
            .hover(|d| d.bg(rgb(0xffba4c)))
            .child(label(title, CANVAS, 13.).font_weight(FontWeight::SEMIBOLD))
    }
    pub(super) fn launchpad(&self, width: f32, height: f32, cx: &Cx) -> impl IntoElement {
        let roomy = height >= 700.;
        let wide = width > 510.;
        let w = (width - 48.).clamp(276., 504.);
        let mut panel = col()
            .w(px(w))
            .flex_shrink_0()
            .items_center()
            .child(
                img(ImageSource::Resource(Resource::Embedded(
                    "orbit.png".into(),
                )))
                .w(px(if roomy { 330. } else { 230. }))
                .h(px(if roomy { 119. } else { 83. })),
            )
            .child(
                label(
                    if self.project.is_some() {
                        "新建会话"
                    } else {
                        "欢迎使用 Stars"
                    },
                    MAIN,
                    21.,
                )
                .line_height(px(36.))
                .font_weight(FontWeight::SEMIBOLD),
            );
        if let Some(project) = &self.project {
            panel = panel
                .child(
                    row()
                        .gap(px(6.))
                        .mt(px(5.))
                        .max_w_full()
                        .child(icon("folder", MUTED, 13.))
                        .child(
                            label(
                                cut(&project.root.to_string_lossy(), (w / 7.) as usize - 3),
                                MUTED,
                                12.,
                            )
                            .truncate(),
                        ),
                )
                .child(
                    self.button("launch-shell", Act::Start("shell"), cx)
                        .mt(px(if roomy { 26. } else { 16. }))
                        .px(px(16.))
                        .h(px(46.))
                        .w_full()
                        .bg(rgb(0x211d1a))
                        .border_1()
                        .border_color(rgb(0x694b28))
                        .rounded(px(9.))
                        .gap(px(10.))
                        .child(icon("terminal", GOLD, 18.))
                        .child(label("打开 Shell", 0xffd694, 14.).font_weight(FontWeight::MEDIUM))
                        .child(grow())
                        .child(mono(format!("{MOD}T"), 0xc79c5e, 11.))
                        .child(icon("right", GOLD, 13.)),
                )
                .child(
                    row()
                        .w_full()
                        .mt(px(if roomy { 19. } else { 12. }))
                        .mb(px(7.))
                        .child(
                            self.button("profile-launch", Act::Modal(Dialog::Profiles), cx)
                                .px(px(3.))
                                .child(icon("profile", GOLD, 14.))
                                .child(label(cut(&self.profile_label(self.profile), 13), MAIN, 12.))
                                .child(icon("down", MUTED, 11.)),
                        )
                        .child(grow())
                        .child(label(
                            format!(
                                "已检测到 {} / 10",
                                self.available.iter().filter(|&&a| a != "shell").count()
                            ),
                            MUTED,
                            11.,
                        ))
                        .child(
                            self.button("launch-paths", Act::Modal(Dialog::Programs), cx)
                                .child(label("配置", BLUE, 11.)),
                        )
                        .child(self.glyph("detect", "reload", Act::Detect, cx)),
                );
            for pair in PRESETS[..10].chunks(2) {
                let mut line = row().w_full().gap(px(9.)).mb(px(8.));
                for p in pair {
                    let ready = self.available.contains(&p.id);
                    line = line.child(
                        self.button(
                            p.id,
                            if ready {
                                Act::Start(p.id)
                            } else {
                                Act::Modal(Dialog::Programs)
                            },
                            cx,
                        )
                        .flex_1()
                        .min_w_0()
                        .h(px(if roomy { 43. } else { 35. }))
                        .px(px(if wide { 13. } else { 8. }))
                        .rounded(px(8.))
                        .bg(rgb(SURFACE))
                        .border_1()
                        .border_color(rgb(if ready { LINE } else { BORDER }))
                        .child(icon(p.id, p.color, 17.))
                        .child(
                            label(
                                p.name,
                                if ready { MAIN } else { SUB },
                                if wide { 13. } else { 12. },
                            )
                            .truncate(),
                        )
                        .child(grow())
                        .when(ready, |d| d.child(dot(GREEN)))
                        .when(!ready && wide, |d| d.child(label("未检测到", MUTED, 10.))),
                    );
                }
                panel = panel.child(line);
            }
            if project.is_git {
                panel = panel.child(
                    self.button("isolated", Act::Modal(Dialog::Create), cx)
                        .mt(px(8.))
                        .child(icon("branch", BLUE, 14.))
                        .child(label("新建隔离工作树", BLUE, 12.)),
                );
            }
        } else {
            panel = panel
                .child(label("选择一个本地目录，开始并行使用 CLI Agent", SUB, 13.).mt(px(8.)))
                .child(
                    self.primary("open-first", "打开项目", Act::Open, cx)
                        .mt(px(24.)),
                )
                .child(label("支持普通目录与 Git 仓库", MUTED, 11.).mt(px(14.)));
        }
        div().id("launchpad").size_full().overflow_y_scroll().child(
            col()
                .min_h_full()
                .items_center()
                .justify_center()
                .py(px(15.))
                .child(panel),
        )
    }
    fn single_field(&self, placeholder: &'static str) -> Div {
        let text = format!("{}{}", self.query, self.marked);
        row()
            .h(px(39.))
            .flex_shrink_0()
            .w_full()
            .bg(rgb(CODE))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(0x87602c))
            .px(px(10.))
            .when(text.is_empty(), |d| d.child(label(placeholder, MUTED, 13.)))
            .when(!text.is_empty(), |d| {
                d.child(mono(cut(&text, 48), MAIN, 13.))
                    .child(div().h(px(16.)).w(px(1.)).bg(rgb(GOLD)))
            })
    }
    pub(super) fn modal(&self, dialog: &Dialog, cx: &Cx) -> AnyElement {
        if matches!(dialog, Dialog::Note) {
            return self.note_dialog(cx);
        }
        let title = match dialog {
            Dialog::Field(title, _) => title.as_str(),
            Dialog::Note => unreachable!(),
            Dialog::Profiles => "账号与配额",
            Dialog::AddProfile => "新建隔离账号",
            Dialog::Budget(_) => "本地滚动预算",
            Dialog::Address => "预览本地服务或项目文件",
            Dialog::Quick => "Star Launcher",
            Dialog::Branch(kind) => match *kind {
                "review" => "发起独立审查",
                "fork" => "分叉会话",
                _ => "阶段交接 · Handoff",
            },
            Dialog::Trees => "切换工作树",
            Dialog::Create => "新建 Git Worktree",
            Dialog::Jump => "快速跳转",
            Dialog::Programs => "配置 CLI 程序",
            Dialog::Info => "Stars   ·   v1.0 GA",
            Dialog::Metrics => "当前会话遥测",
            Dialog::Remove(_) => "移除项目记录",
            Dialog::Confirm { ports, .. } if !ports.is_empty() => "检测到正在监听的服务",
            Dialog::Confirm { .. } => "关闭运行中的会话",
            Dialog::Paste(..) => "确认多行粘贴",
        };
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
                        label(
                            crate::extensions::locale::translate(title)
                                .unwrap_or_else(|| title.to_owned()),
                            MAIN,
                            15.,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(grow())
                    .child(self.glyph("dismiss", "x", Act::Dismiss, cx)),
            );
        let cancel = || {
            self.button("cancel", Act::Dismiss, cx)
                .child(label("取消", SUB, 13.))
        };
        let paragraph = |s: String| {
            let s = crate::extensions::locale::translate(&s).unwrap_or(s);
            div()
                .text_color(rgb(SUB))
                .line_height(px(21.))
                .text_size(px(13.))
                .child(s)
        };
        let danger = |id, title, act| {
            self.button(id, act, cx)
                .bg(rgb(0x371e28))
                .child(label(title, RED, 12.))
        };
        match dialog {
            Dialog::Note=>unreachable!(),
            Dialog::Field(..)=>{
                let ed=&self.form;
                let text=format!("{}{}▏{}",&ed.text[..ed.at],self.marked,&ed.text[ed.at..]);
                body=body.child(div().id("form-text").track_scroll(&self.form_scroll).border_1().border_color(rgb(if ed.all{BLUE}else{GOLD})).rounded(px(7.)).p(px(12.)).bg(rgb(if ed.all{0x203854}else{CODE})).min_h(px(76.)).max_h(px(210.)).overflow_y_scroll().line_height(px(20.)).child(text))
                .child(row().child(label("⇧ ↵ 换行    ⌘ A 全选    Esc 取消",MUTED,11.)).child(grow()).child(self.primary("field-ok","确认  ↵",Act::Submit,cx)));
            }
            Dialog::Profiles=>body=body.child(self.profile_panel(cx)),
            Dialog::Branch(kind)=>body=body.child(self.branch_panel(kind,cx)),
            Dialog::Quick=>body=body.child(self.launch_ring(cx)),
            Dialog::AddProfile=>body=body.child(self.single_field("账号别名，例如 Work")).child(paragraph("使用独立 HOME、配置和日志目录。请勿在此输入密钥。".into())).child(self.primary("add-p","创建并选用",Act::Submit,cx)),
            Dialog::Address=>body=body.child(self.single_field("localhost:3000 或项目内路径")).child(paragraph("仅访问本机回环地址和项目内的预览文件。".into())).child(self.primary("browse","打开预览",Act::Submit,cx)),
            Dialog::Budget(id)=>body=body.child(paragraph(format!("{} · 依次输入 5 小时及 7 天的 Token 上限，空格分隔，0 表示关闭。仅在 CLI 未上报配额时按每个 Agent 单独统计，顶栏以 * 标记。",self.profile_label(*id)))).child(self.single_field("50000 400000")).child(self.primary("save-cap","保存预算",Act::Submit,cx)),
            Dialog::Programs => {
                body=body.child(paragraph("默认从系统路径查找。也可选择本机已安装、可信的 CLI 程序。更改只影响之后新开的会话。".into()));
                for p in &PRESETS[..10] {
                    let path = self.launchers.get(p.id);
                    let ready = self.available.contains(&p.id);
                    body = body.child(
                        row()
                            .gap(px(9.))
                            .h(px(39.))
                            .flex_shrink_0()
                            .child(icon(p.id, p.color, 17.))
                            .child(
                                col()
                                    .min_w_0()
                                    .flex_1()
                                    .child(label(p.name, MAIN, 13.))
                                    .child(
                                        mono(
                                            path.map_or_else(
                                                || {
                                                    format!(
                                                        "{} · {}",
                                                        p.id,
                                                        if ready {
                                                            "已检测到"
                                                        } else {
                                                            "未检测到"
                                                        }
                                                    )
                                                },
                                                |v| v.to_string_lossy().into_owned(),
                                            ),
                                            if ready { SUB } else { MUTED },
                                            11.,
                                        )
                                        .truncate(),
                                    ),
                            )
                            .when(path.is_some(), |d| {
                                d.child(
                                    self.button(
                                        SharedString::from(format!("reset-{}", p.id)),
                                        Act::Reset(p.id),
                                        cx,
                                    )
                                    .child(label("重置", SUB, 12.)),
                                )
                            })
                            .child(
                                self.button(p.id, Act::Pick(p.id), cx)
                                    .bg(rgb(RAISED))
                                    .child(label("选择程序", BLUE, 12.)),
                            ),
                    );
                }
                body = body.child(self.primary("done", "完成", Act::Dismiss, cx));
            }
            Dialog::Trees => {
                if let Some(p) = &self.project
                    && p.is_git
                {
                    for (i, t) in p.worktrees.iter().enumerate() {
                        body = body.child(
                            self.button(("wt", i), Act::Inspect(t.path.clone()), cx)
                                .h(px(47.))
                                .child(icon(
                                    "branch",
                                    if t.path == p.root { GOLD } else { SUB },
                                    15.,
                                ))
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(label(t.branch.clone(), MAIN, 13.).truncate())
                                        .child(
                                            label(
                                                t.path.to_string_lossy().into_owned(),
                                                MUTED,
                                                11.,
                                            )
                                            .truncate(),
                                        ),
                                )
                                .when(t.path == p.root, |d| d.child(icon("check", GREEN, 14.))),
                        );
                    }
                    body = body.child(self.primary(
                        "create",
                        "新建工作树",
                        Act::Modal(Dialog::Create),
                        cx,
                    ));
                } else {
                    body = body.child(paragraph(
                        "此目录没有 Git 工作树，请打开已提交过的 Git 仓库。".into(),
                    ));
                }
                body = body.child(
                    self.button("add-proj", Act::Open, cx)
                        .child(icon("folder", SUB, 14.))
                        .child("打开其他项目"),
                );
            }
            Dialog::Create => {
                body = body
                    .child(paragraph(
                        "从当前 HEAD 创建独立目录，未提交的修改保留在原工作区。".into(),
                    ))
                    .child(self.single_field("名称，例如 auth-refactor"))
                    .child(mono(format!("wt/{}", cut(&self.query, 42)), GOLD, 12.))
                    .child(label("可用英文字母、数字、连字符和下划线", MUTED, 11.))
                    .child(
                        row()
                            .justify_end()
                            .gap(px(8.))
                            .child(cancel())
                            .child(self.primary("submit", "创建并打开", Act::Submit, cx)),
                    );
            }
            Dialog::Jump => {
                body = body.child(self.single_field("搜索主机、项目、会话、星使、任务或命令…"));
                let results = self.results();
                if results.is_empty() {
                    body = body.child(label("没有匹配结果", SUB, 13.));
                }
                let mut list = col().gap(px(3.));
                let count=results.len();
                let offset=self.index.saturating_sub(4).min(count.saturating_sub(9));
                for (n, (name, act)) in results.into_iter().enumerate().skip(offset).take(9) {
                    list = list.child(
                        self.button(("result", n), act, cx)
                            .when(n == self.index, |d| d.bg(rgb(RAISED)))
                            .child(
                                label(name, if n == self.index { GOLD } else { SUB }, 13.)
                                    .truncate(),
                            ),
                    );
                }
                body = body.child(list).child(row().gap(px(8.)).child(self.button("jump-filter",Act::JumpFilter,cx).child(tag("Tab")).child(label(if self.query.starts_with('@'){"Bots"}else{FILTERS[self.jump_filter]},GOLD,12.))).child(mono(count.to_string(),SUB,11.)).child(grow()).child(mono("↵ Open    Esc Close    ↑↓ Move    @ Bots",SUB,11.)));
            }
            Dialog::Info => {
                body=body.child(paragraph("Rust  ·  GPUI  ·  Ghostty VT".into()))
                    .child(paragraph("会话直接启动本机 CLI。SQLite 保存本地项目、批注、用量、编排任务、Bot 计划与工作摘要。休眠记录重新启动进程，历史对话由各 CLI 管理。".into()));
                for (title, key) in [
                    ("Terminal ↔ Chat", "⇧J"),("阶段交接", "⇧H"),("跨 Agent 审查","⇧R"),
                    ("星阵编排","M"),("左右分屏","⇧D"),("上下分屏","⌥⇧D"),("移至独立窗口","⇧W"),("新建会话", "N"),
                    ("打开项目", "O"),
                    ("打开 Shell", "T"),
                    ("切换活跃会话", "."),
                    ("快速跳转", "K"),
                    ("项目侧栏", "\\"),
                    ("文件与变更", "D"),
                    ("关闭当前会话", "W"),
                ] {
                    body = body.child(
                        row()
                            .justify_between()
                            .child(label(title, SUB, 13.))
                            .child(tag(format!("{MOD}{key}"))),
                    );
                }
            }
            Dialog::Metrics => {
                if let Some(s) = self.active() {
                    let m = &s.metrics;
                    body=body.child(row().child(label(self.profile_label(s.link.profile),GOLD,13.)).child(grow()).child(self.quota_strip()))
                    .child(self.button("switch-account",Act::Modal(Dialog::Profiles),cx).child(label("设置新会话账号与预算",BLUE,12.)));
                    if !m.effort.is_empty(){body=body.child(label(format!("推理档位 · {}",m.effort),SUB,12.));}
                    body = body.child(
                        label(
                            format!("{}   ·   {}", preset(&s.agent).name, m.model),
                            MAIN,
                            14.,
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
                        body = body.child(row().justify_between().child(label(k, SUB, 13.)).child(
                            mono(
                                if m.tokens == 0 {
                                    "—".into()
                                } else {
                                    v.to_string()
                                },
                                MAIN,
                                13.,
                            ),
                        ));
                    }
                    if let Some(ctx) = m.context_pct {
                        body = body.child(label(
                            format!("上下文占用  {ctx:.1}%"),
                            if ctx >= 80. { GOLD } else { SUB },
                            13.,
                        ));
                    }
                    if let Some(code) = m.exit_code {
                        body = body.child(label(format!("上条命令退出码   {code}"), SUB, 12.));
                    }
                }
                body = body.child(self.button("go-dashboard",Act::Dashboard,cx).bg(rgb(RAISED)).child(label("打开观星台",BLUE,13.))).child(paragraph(
                    "配额来自 CLI 或标 * 的本地预算。未提供的数据以横线表示。".into(),
                ));
            }
            Dialog::Remove(root) => {
                body = body
                    .child(paragraph(format!(
                        "将移除 {} 的本地项目和会话索引。磁盘文件、分支和工作树均保留。",
                        name(root)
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
            } => {
                if !ports.is_empty() {
                    body = body.child(
                        mono(
                            ports
                                .iter()
                                .map(|p| format!(":{p}"))
                                .collect::<Vec<_>>()
                                .join("   "),
                            GOLD,
                            15.,
                        )
                        .truncate(),
                    );
                }
                if *unknown {
                    body = body.child(paragraph("无法完全检查子进程的监听端口。".into()));
                }
                body = body
                    .child(paragraph(if target.is_none() {
                        format!(
                            "退出会终止 {} 个会话及其子进程。可最小化窗口，让任务继续运行。",
                            self.running()
                        )
                    } else {
                        "终止后无法恢复进程。保留运行可在侧栏重新进入会话。".into()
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
                    .child(paragraph(format!(
                        "剪贴板含 {} 行，粘贴可能直接执行命令。",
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
}
