use super::*;

/// IDs instead of cached prompts let us recheck project and workspace membership
/// at submission time, including after a draft has been parked in another workspace.
#[derive(PartialEq)]
pub(super) enum Reference {
    Task(i64),
    Assistant(i64),
    File(PathBuf),
}

#[derive(Default)]
pub(in crate::ui) struct ProjectDraft {
    pub(super) text: String,
    pub(super) references: Vec<Reference>,
}

impl Reference {
    pub(super) fn resolve(&self, bot: &Bot, state: &State) -> Option<String> {
        match self {
            Self::Assistant(id) => state
                .data
                .bot(*id)
                .filter(|member| {
                    !member.is_project() && member.workspace == bot.workspace && member.enabled
                })
                .map(|member| format!("@{}", member.name)),
            Self::Task(id) => state
                .project_tasks(&bot.root)
                .find(|job| job.id == *id)
                .map(|job| format!("#{id}  {}", line(&job.goal, 96))),
            Self::File(path) => {
                if bot.host.is_some() || !path.is_absolute() {
                    return None;
                }
                path.to_str().map(|value| format!("{value:?}"))
            }
        }
    }
}

impl Workspace {
    pub(in crate::ui::bots) fn project_reference_choices(
        &self,
        picker: Picker,
    ) -> Vec<dropdown::Choice> {
        let Some(bot) = self.home_coordinator() else {
            return vec![];
        };
        let refs = self
            .workspace
            .project_drafts
            .get(&bot.id)
            .map_or(&[][..], |draft| draft.references.as_slice());
        match picker {
            Picker::CiteTask => self
                .bots
                .project_tasks(&bot.root)
                .map(|job| {
                    dropdown::Choice::new(
                        format!("#{}  {}", job.id, line(&job.goal, 90)),
                        refs.contains(&Reference::Task(job.id)),
                        Act::Bots(Action::CiteTask(job.id)),
                    )
                })
                .collect(),
            Picker::MentionAssistant => self
                .bots
                .assistants()
                .filter(|member| member.enabled && member.workspace == bot.workspace)
                .map(|member| {
                    dropdown::Choice::new(
                        format!("@{}", member.name),
                        refs.contains(&Reference::Assistant(member.id)),
                        action(Chat::Mention(member.id)),
                    )
                })
                .collect(),
            _ => vec![],
        }
    }

    pub(super) fn add_project_reference(&mut self, id: i64, reference: Reference) {
        if self
            .home_coordinator()
            .is_none_or(|b| b.id != id || reference.resolve(b, &self.bots).is_none())
        {
            return;
        }
        let refs = &mut self
            .workspace
            .project_drafts
            .entry(id)
            .or_default()
            .references;
        if !refs.contains(&reference) {
            refs.push(reference);
        }
        if self.dialog.active.is_none() {
            self.begin_project_message(id);
        }
    }

    pub(super) fn pick_project_files(&mut self, id: i64, cx: &mut Cx) {
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("引用本机文件".ui_text()),
        });
        cx.spawn(async move |weak, cx| {
            let result = result.await;
            let _ = weak.update(cx, |w, cx| {
                if w.home_coordinator()
                    .is_none_or(|b| b.id != id || b.host.is_some())
                {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => {
                        for path in paths {
                            w.add_project_reference(id, Reference::File(path));
                        }
                    }
                    Ok(Err(e)) => w.error = Some(e.to_string()),
                    _ => (),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn project_chips(&self, bot: &Bot, refs: &[Reference], cx: &Cx) -> Stateful<Div> {
        let mut chips = row()
            .id(("project-references", bot.id as usize))
            .overflow_x_scroll()
            .flex_none()
            .gap(px(6.))
            .h(button_height());
        for (index, reference) in refs.iter().enumerate() {
            let title = reference.resolve(bot, &self.bots);
            let ink = if title.is_some() { SUB } else { RED };
            let title = title.map_or_else(|| "引用已失效".ui_text(), SharedString::from);
            let text = match reference {
                Reference::File(path) => name(path).into(),
                _ => title.clone(),
            };
            chips = chips.child(
                self.page_secondary(
                    ("project-reference", index),
                    action(Chat::Remove(index)),
                    cx,
                )
                .debug_selector(move || format!("project-reference-{index}"))
                .max_w(px(204.))
                .gap(px(5.))
                .px(px(6.))
                .child(icon(
                    match reference {
                        Reference::Task(_) => "checklist",
                        Reference::Assistant(_) => "bots",
                        Reference::File(_) => "paperclip",
                    },
                    ink,
                    14.,
                ))
                .child(label(text, ink, Role::Caption).min_w_0().truncate())
                .child(icon("x", ink, 13.))
                .tooltip(layout::hint(title, None)),
            );
        }
        chips
    }
}
