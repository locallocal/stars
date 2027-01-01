use super::*;

fn swatches(i: usize) -> Div {
    let colors = THEMES[i].1.colors;
    row().gap(px(4.)).children(
        [10, 11, 12, 13]
            .into_iter()
            .map(|n| div().size(px(11.)).rounded(px(3.)).bg(gpui::rgb(colors[n]))),
    )
}
impl Workspace {
    fn default_ui_font(&self) -> String {
        match typography::auto_ui(&self.settings.fonts) {
            ".SystemUIFont" => "系统默认".ui_text().to_string(),
            family => format!("{} · {family}", "自动".ui_text()),
        }
    }

    fn selected_item(&self, kind: MenuKind) -> (String, Option<usize>) {
        let s = &self.extensions.settings;
        match kind {
            MenuKind::Theme(light) => {
                let index = s.palette_index(light);
                let name = s.custom_theme.as_deref().and_then(|id| s.enabled(id));
                match name {
                    Some(package) => (package.name.clone(), None),
                    None => (THEMES[index].0.to_owned(), Some(index)),
                }
            }
            MenuKind::Language => {
                let (name, id) = languages::current(s);
                (name, Some(id))
            }
            MenuKind::UiFont | MenuKind::TerminalFont => {
                let terminal = kind == MenuKind::TerminalFont;
                let font = if terminal {
                    &self.settings.prefs.terminal.font_family
                } else {
                    &self.settings.prefs.ui_font
                };
                let i = self
                    .settings
                    .fonts
                    .iter()
                    .position(|f| f == font)
                    .map_or(0, |i| i + 1);
                if i == 0 {
                    (
                        if terminal {
                            format!("{} · {}", "自动".ui_text(), self.terminal.font)
                        } else {
                            self.default_ui_font()
                        },
                        Some(0),
                    )
                } else {
                    (font.clone(), Some(i))
                }
            }
        }
    }
    fn menu_items(&self, kind: MenuKind, filter: &str) -> Vec<(usize, String)> {
        let q = filter.trim().to_lowercase();
        let mut items = Vec::new();
        let mut push = |index: usize, name: &str| {
            if q.is_empty() || name.to_lowercase().contains(&q) {
                items.push((index, name.to_string()));
            }
        };
        match kind {
            MenuKind::Theme(light) => {
                for (i, (name, p)) in THEMES.iter().enumerate() {
                    if light == p.light {
                        push(i, name);
                    }
                }
            }
            MenuKind::Language => return languages::options(&self.extensions.settings, &q),
            MenuKind::UiFont | MenuKind::TerminalFont => {
                let default = if kind == MenuKind::UiFont {
                    self.default_ui_font()
                } else {
                    "自动".ui_text().to_string()
                };
                push(0, &default);
                for (i, name) in self.settings.fonts.iter().enumerate() {
                    push(i + 1, name);
                }
            }
        }
        items
    }
    pub(super) fn selector(&self, kind: MenuKind, width: f32, cx: &Cx) -> Stateful<Div> {
        let (value, index) = self.selected_item(kind);
        let name = match kind {
            MenuKind::Theme(true) => "theme-light",
            MenuKind::Theme(false) => "theme-dark",
            MenuKind::Language => "select-language",
            MenuKind::UiFont => "ui-font",
            MenuKind::TerminalFont => "term-font",
        };
        let active = self.settings.menu.as_ref().is_some_and(|m| m.kind == kind);
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measurement = bounds.clone();
        row()
            .id(name)
            .debug_selector(|| name.into())
            .relative()
            .w(px(width))
            .min_w_0()
            .h(px(35.))
            .px(px(12.))
            .gap(px(10.))
            .cursor_pointer()
            .border_1()
            .border_color(rgb(if active { GOLD } else { LINE }))
            .bg(rgb(SURFACE))
            .rounded(px(6.))
            .hover(|d| d.border_color(rgb(MUTED)))
            .child(
                canvas(|_, _, _| (), move |b, _, _, _| measurement.set(b))
                    .absolute()
                    .inset_0(),
            )
            .when_some(
                index.filter(|_| matches!(kind, MenuKind::Theme(_)) && width > 322.),
                |d, i| d.child(swatches(i)),
            )
            .when_some(index.filter(|_| kind == MenuKind::Language), |d, i| {
                let flag = if i == languages::SYSTEM {
                    crate::extensions::locale::active_index()
                } else {
                    i
                };
                d.child(languages::mark(flag, 16.))
            })
            .child(fitted_label(value, MAIN, Role::Body))
            .when_some(
                index
                    .filter(|_| kind == MenuKind::Language && width >= 300.)
                    .and_then(|i| LANGUAGES.get(i)),
                |d, language| d.child(label(language.code, SUB, Role::Key)),
            )
            .child(icon("down", SUB, 14.))
            .on_click(cx.listener(move |w, _, _, cx| {
                cx.stop_propagation();
                w.settings.searching = false;
                w.marked.clear();
                let items = w.menu_items(kind, "");
                let offset = items
                    .iter()
                    .position(|(i, _)| Some(*i) == index)
                    .unwrap_or_default();
                let scroll = ScrollHandle::new();
                scroll.scroll_to_item(offset);
                w.settings.menu = Some(Picker {
                    kind,
                    index: offset,
                    filter: Default::default(),
                    origin: bounds.get().bottom_left() + point(px(0.), px(4.)),
                    scroll,
                });
                cx.notify();
            }))
    }
    pub(in crate::ui::settings) fn navigate_menu(&mut self, key: &str) -> Option<Action> {
        let menu = self.settings.menu.as_ref()?;
        let items = self.menu_items(menu.kind, &menu.filter.text);
        let menu = self.settings.menu.as_mut()?;
        if key == "enter" {
            return items.get(menu.index).map(|(i, _)| Action::Select(*i));
        }
        menu.index = step_index(menu.index, items.len(), key == "up");
        menu.scroll.scroll_to_item(menu.index);
        None
    }
    pub(in crate::ui::settings) fn select_preference(&mut self, index: usize, cx: &mut Cx) {
        let Some(menu) = self.settings.menu.take() else {
            return;
        };
        match menu.kind {
            MenuKind::Theme(light) if THEMES.get(index).is_some_and(|t| t.1.light == light) => self
                .update_appearance(cx, |s| {
                    if s.follow_system {
                        s.remember_theme(index)
                    } else {
                        s.choose_theme(index)
                    }
                }),
            MenuKind::Language => self.update_appearance(cx, |s| languages::select(s, index)),
            MenuKind::TerminalFont | MenuKind::UiFont if index <= self.settings.fonts.len() => {
                let font = if index == 0 {
                    String::new()
                } else {
                    self.settings.fonts[index - 1].clone()
                };
                self.change_prefs(cx, |p| {
                    if menu.kind == MenuKind::UiFont {
                        p.ui_font = font
                    } else {
                        p.terminal.font_family = font
                    }
                });
            }
            _ => {}
        }
    }
    pub(in crate::ui::settings) fn preference_menu(&self, menu: &Picker, cx: &Cx) -> Stateful<Div> {
        let items = self.menu_items(menu.kind, &menu.filter.text);
        let (_, active) = self.selected_item(menu.kind);
        let language = menu.kind == MenuKind::Language;
        let search = language || matches!(menu.kind, MenuKind::UiFont | MenuKind::TerminalFont);
        let mut panel = deck_card()
            .p(px(6.))
            .gap(px(4.))
            .border_color(rgb(LINE))
            .rounded(px(9.))
            .shadow_lg()
            .w(if language {
                Role::Body.width_for(40).max(px(404.))
            } else {
                px(340.)
            })
            .id("settings-menu")
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation());
        if search || !menu.filter.text.is_empty() || !self.marked.is_empty() {
            let placeholder = if language {
                "搜索语言"
            } else {
                "搜索字体"
            };
            let (line, index) =
                menu.filter
                    .single_line(Some(&self.marked), placeholder.ui_text(), None);
            panel = panel.child(
                row()
                    .debug_selector(|| "preference-search".into())
                    .gap(px(8.))
                    .h(px(34.))
                    .px(px(8.))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                            w.focus.focus(win);
                            w.marked.clear();
                            if let Some(menu) = &mut w.settings.menu {
                                menu.filter.click_at(index(e.position.x), e.click_count);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .child(icon("search", SUB, 15.))
                    .child(line),
            );
        }
        let options = col()
            .id("settings-options")
            .overflow_y_scroll()
            .max_h(px(278.))
            .track_scroll(&menu.scroll)
            .when(items.is_empty(), |d| {
                d.child(label("没有匹配结果", MUTED, Role::Hint).m(px(10.)))
            })
            .children(items.into_iter().enumerate().map(|(n, (i, text))| {
                self.button(("option", i), act(Action::Select(i)), cx)
                    .debug_selector(|| format!("option-{i}"))
                    .h(px(if language { 39. } else { 33. }))
                    .when(n == menu.index, |d| d.bg(rgb(RAISED)))
                    .when(language, |d| d.gap(px(11.)).child(languages::mark(i, 16.)))
                    .when(matches!(menu.kind, MenuKind::Theme(_)), |d| {
                        d.child(swatches(i))
                    })
                    .child(if language {
                        languages::option_label(i, text, Some(i) == active)
                    } else {
                        label(text, MAIN, Role::Body).truncate().flex_1()
                    })
                    .when(language || Some(i) == active, |d| {
                        d.child(
                            row()
                                .size(px(16.))
                                .flex_none()
                                .when(Some(i) == active, |d| d.child(icon("check", GOLD, 15.))),
                        )
                    })
            }));
        div()
            .id("settings-picker-layer")
            .absolute()
            .inset_0()
            .occlude()
            .on_click(cx.listener(|w, _, _, cx| {
                w.settings.menu = None;
                w.marked.clear();
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                anchored()
                    .position(menu.origin)
                    .snap_to_window_with_margin(px(12.))
                    .child(panel.child(options)),
            )
    }
}
