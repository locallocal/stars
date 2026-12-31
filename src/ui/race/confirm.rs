use super::*;

impl Workspace {
    pub(super) fn race_create(&mut self) {
        let Some(project) = self.project.as_ref().filter(|p| p.is_git) else {
            self.error = Some("请先打开一个 Git 仓库".into());
            return;
        };
        if !(2..=5).contains(&self.race.selected.len())
            || self
                .race
                .selected
                .iter()
                .any(|a| !self.launcher.available.contains(&a.as_str()))
        {
            self.error = Some("请选择 2–5 个可用的 Agent".into());
            return;
        }
        if self.race.prompt.trim().is_empty() {
            self.race_edit_prompt();
            return;
        }
        let root = project.root.clone();
        let parent = self
            .library
            .active()
            .filter(|s| s.root == root)
            .map(|s| s.id);
        let agents = self.race.selected.clone();
        self.race.pending = Some(Confirmation {
            title: format!("并发启动 {} 个 Agent", agents.len()),
            description: format!(
                "从 {} 的 HEAD 创建独立工作树，执行已授权的项目配方，并向 {} 分别发送任务。原目录未提交的改动不会复制。",
                root.display(),
                agents
                    .iter()
                    .map(|a| preset(a).name)
                    .collect::<Vec<_>>()
                    .join("、")
            ),
            submit: "创建并发送",
            request: Request::New {
                root,
                agents,
                prompt: self.race.prompt.clone(),
                profile: self.profile,
                parent,
            },
        });
    }

    pub(super) fn race_check(&mut self) {
        let Some(b) = &self.race.board else { return };
        if b.checking {
            return;
        }
        let cmd = self.race.check.trim().to_owned();
        if cmd.is_empty() {
            self.race_edit_command();
            return;
        }
        self.race.pending = Some(Confirmation {
            title: "在各选手工作树执行本地测试".into(),
            description: format!(
                "命令「{}」将在每个工作树中独立运行，可能执行项目代码或写入文件。只运行你信任的命令。",
                cmd
            ),
            submit: "运行测试",
            request: Request::Check(b.summary.id, cmd),
        });
    }

    pub(super) fn race_choose(&mut self, key: i64, method: Method) {
        let Some(b) = &self.race.board else { return };
        let Some(card) = b.cards.iter().find(|c| c.entry.id == key) else {
            return;
        };
        let s = &b.summary;
        if s.winner.is_some() || b.checking {
            return;
        }
        if !card.review.problem.is_empty() || card.review.files == 0 {
            self.error = Some("请先刷新并核实变更".into());
            return;
        }
        let action = match method {
            Method::Merge => format!(
                "把当前快照合入 {}，保留选手提交历史并创建合并提交。预览仅显示最终差异，请另外核对历史提交。",
                s.branch
            ),
            Method::Squash => format!("把当前快照作为单个新提交写入 {}。", s.branch),
            Method::Pr => {
                let Some(repo) = &b.repo else {
                    self.error = Some("请先配置单一的 GitHub origin 远端及已登录的 gh".into());
                    return;
                };
                format!(
                    "将快照作为单个提交推送到 github.com/{repo} 的 stars/race-{}-{}，向 {} 创建 PR。可见范围跟随目标仓库。",
                    s.id, card.entry.agent, s.branch
                )
            }
        };
        let status = match &card.score {
            Some(score) if score.total == 0 && score.ok => "验证命令成功，未识别用例数。",
            Some(score) if score.ok => "测试通过。",
            Some(_) => "测试未通过。",
            None => "当前版本未经测试。",
        };
        self.race.pending = Some(Confirmation {
            title: format!(
                "{} · 采纳 {} 的 {} 个变更文件",
                method.name(),
                preset(&card.entry.agent).name,
                card.review.files
            ),
            description: format!(
                "{status}{action} 包含选手尚未提交的工作区内容。采纳后将移除其他已停止且干净的工作树，保留所有分支。"
            ),
            submit: if method == Method::Pr {
                "推送并创建 PR"
            } else {
                "确认采纳"
            },
            request: Request::Adopt(Approval {
                race: s.id,
                entry: key,
                method,
                revision: card.review.revision.clone(),
                repo: b.repo.clone(),
            }),
        });
    }

    pub(super) fn race_cleanup(&mut self) {
        let Some(b) = &self.race.board else { return };
        self.race.pending = Some(Confirmation {
                    title: format!("清理 Race #{} 的工作树",b.summary.id),
                    description: "仅移除本次竞速中已停止且干净的未采纳工作树。保留所有分支、运行中的会话以及含未跟踪、忽略或未提交文件的目录。".into(),
                    submit: "确认清理",
                    request: Request::Clean(b.summary.id),
                });
    }

    pub(super) fn race_confirm(&self, pending: &Confirmation, cx: &Cx) -> Stateful<Div> {
        deck_overlay("race-confirm").bg(rgba(0x04060cc0)).child(
            deck_card()
                .id("race-approve")
                .w(px(480.))
                .max_w(relative(0.94))
                .max_h(relative(0.94))
                .overflow_y_scroll()
                .p(px(20.))
                .gap(px(15.))
                .border_color(rgb(0x785832))
                .child(
                    row().gap(px(9.)).child(icon("shield", GOLD, 16.)).child(
                        label(pending.title.clone(), MAIN, 15.)
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
                )
                .child(
                    div()
                        .text_color(rgb(SUB))
                        .line_height(px(22.))
                        .child(pending.description.clone()),
                )
                .child(
                    row()
                        .justify_end()
                        .gap(px(7.))
                        .child(
                            self.button("race-cancel", Act::Race(Action::Cancel), cx)
                                .child(label("取消", SUB, 13.)),
                        )
                        .child(
                            self.button("race-adopt", Act::Race(Action::Confirm), cx)
                                .bg(rgb(0x463619))
                                .child(
                                    label(pending.submit, GOLD, 13.)
                                        .font_weight(FontWeight::SEMIBOLD),
                                ),
                        ),
                ),
        )
    }
}
