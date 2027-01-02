use super::*;
use crate::extensions::themes::{self, NAV_ACCENT, NAV_ICON};
use crate::ui::settings::shortcuts::Binding;

fn spark(values: Vec<f32>, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |a, _, window, _| {
            if values.len() < 2 {
                return;
            }
            let mut path = PathBuilder::stroke(px(1.25));
            for (i, v) in values.iter().enumerate() {
                let pos = point(
                    a.left() + a.size.width * (i as f32 / (values.len() - 1) as f32),
                    a.bottom() - a.size.height * v.clamp(0.04, 0.96),
                );
                if i == 0 {
                    path.move_to(pos);
                } else {
                    path.line_to(pos);
                }
            }
            if let Ok(p) = path.build() {
                window.paint_path(p, rgb(color));
            }
        },
    )
    .w(px(31.))
    .h(px(13.))
    .flex_shrink_0()
}

// Allocate the counter slots once from the type scale. A fresh sample must
// never push the adjacent controls or the model label sideways.
const TOKENS: usize = 11;
const RATE: usize = 10;
const COST: usize = 10;
const CPU: usize = 8;
const MEMORY: usize = 10;
const LEADING: f32 = if cfg!(target_os = "macos") { 82. } else { 12. };
const INDICATOR: f32 = 14.;
const MODEL_ICONS: f32 = INDICATOR + 14. + 2. * 6.;
const TOOL_GAP: f32 = 6.;
const TOOL_INSET: f32 = 12.;

struct HeaderFit {
    model: Pixels,
    left: Pixels,
    branch: bool,
    detailed: bool,
    quota: bool,
    health: bool,
    right: Pixels,
}

impl HeaderFit {
    fn new(width: Pixels, compact: bool, show_settings: bool) -> Self {
        let cells = |n| Role::Number.width_for(n);
        let left = px(LEADING + 68.) + Role::Body.width_for(6);
        let tools = if show_settings { 3. } else { 2. };
        let mut right = px(TOOL_INSET + tools * navigation::GLYPH_BUTTON + (tools - 1.) * TOOL_GAP);
        let detailed = width >= px(950.);
        let desired = if detailed {
            (Role::Body.width_for(18) + px(MODEL_ICONS)).clamp(px(182.), px(238.))
        } else {
            px(116.)
        };
        // Reserve both icons even when changing status. At maximum font size
        // only the caption yields space to the fixed-width counters and tools.
        let mut pill = px(49.) + cells(TOKENS) + cells(RATE);
        if detailed {
            pill += cells(COST) + px(8.);
        }
        let model = desired
            .min(width - left - right - pill)
            .max(px(MODEL_ICONS));
        pill += model;
        let strip = panels::quota_width() + px(8.);
        let quota = width >= px(1260.) && width >= left + pill + strip + right;
        if quota {
            pill += strip;
        }
        let meters = cells(CPU) + cells(MEMORY) + px(105.);
        let health = !compact && width >= left + pill + right + meters;
        if health {
            right += meters;
        }
        let available = width - pill;
        let branch =
            detailed && (available * 0.5).min(available - right) >= left + Role::Code.width_for(10);
        Self {
            model,
            left,
            branch,
            detailed,
            quota,
            health,
            right,
        }
    }
}

fn counter(value: String, ink: u32, cells: usize) -> Div {
    label(value, ink, Role::Number)
        .min_w(Role::Number.width_for(cells))
        .flex_none()
        .text_right()
}

impl Workspace {
    pub(super) fn header(&self, width: f32, cx: &Cx) -> impl IntoElement {
        let p = self.project.as_ref();
        let current = self.library.active();
        let (agent, signal, symbol) = if let Some(s) = current {
            let a = preset(&s.agent);
            (
                SharedString::from(a.name),
                Some(self.session_activity(s).signal(a, s.id)),
                a.icon(14.).into_any_element(),
            )
        } else {
            (
                "本机".ui_text(),
                None,
                icon("logo", NAV_ACCENT, 14.).into_any_element(),
            )
        };
        let agent = agent.as_str();
        let tint = signal.map_or_else(|| Hsla::from(rgb(NAV_ACCENT)), |s| s.ink);
        let active = signal.is_some_and(|s| s.state.active());
        let light = themes::is_light();
        let m = current.map(|s| &s.metrics);
        let model = m.map_or("", |m| m.model.as_str());
        let tokens = compact(m.map_or(0, |m| m.tokens));
        let cost = m
            .and_then(|m| m.cost_usd)
            .map_or("$ —".into(), |v| format!("${v:.2}"));
        let rate = m
            .and_then(|m| m.tps)
            .map_or("—".into(), |v| format!("{v:.1}"));
        let immersive = self.layout.immersive();
        // The previous sidebar stays mounted until its closing slide finishes.
        let show_settings = self.layout.mode() != SidebarMode::Full && !self.layout.sliding();
        let fit = HeaderFit::new(px(width), self.layout.compact, show_settings);
        let host = current.and_then(|s| self.hosts.name(s.id));
        let caption = if fit.detailed {
            let account = host.unwrap_or_else(|| {
                self.profile_label(current.map_or(self.profile, |s| s.link.profile))
                    .into()
            });
            format!(
                "{account} · {}",
                if model.is_empty() { agent } else { model }
            )
        } else if let Some(s) = current {
            // The compact pill keeps the remote target or a short agent name.
            // The full account and model remain available on click.
            let room = fit.model - px(MODEL_ICONS);
            let short = if Role::Body.width_for(agent.len()) <= room {
                agent
            } else {
                s.agent.as_str()
            };
            let budget = (f32::from(room) / (f32::from(Role::Body.size()) * 0.64)) as usize;
            cut(host.as_ref().map_or(short, SharedString::as_str), budget)
        } else {
            agent.to_string()
        };
        let side_action = if immersive {
            "展开侧栏"
        } else {
            "进入沉浸模式"
        };
        let left = row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap(px(5.))
            .pl(px(LEADING))
            .child(
                self.sidebar_switch("toggle-left", Act::ToggleSide, immersive, cx)
                    .tooltip(navigation::hint(
                        side_action.ui_text(),
                        Some(self.shortcut_label(Binding::Side)),
                    )),
            )
            .child(
                self.dropdown_button(
                    "root-menu",
                    dropdown::Kind::Space(spaces::Picker::Workspaces),
                    cx,
                )
                .debug_selector(|| "workspace-switch".into())
                .min_w_0()
                .flex_shrink()
                .h(px(28.))
                .gap(px(5.))
                .child(
                    label(self.workspace.title(), MAIN, Role::Emphasis)
                        .min_w_0()
                        .truncate(),
                )
                .child(icon("down", NAV_ICON, 12.)),
            )
            .when_some(p.filter(|_| fit.branch), |d, p| {
                d.child(label("·", MUTED, Role::Hint)).child(
                    self.button("header-tree", Act::Modal(Dialog::Trees), cx)
                        .min_w_0()
                        .flex_shrink()
                        .gap(px(5.))
                        .px(px(4.))
                        .child(
                            label(
                                self.workspace
                                    .project_name(self.workspace.project_root(&p.root)),
                                MAIN,
                                Role::Body,
                            )
                            .min_w_0()
                            .truncate(),
                        )
                        .when(p.is_git, |d| {
                            d.child(icon("branch", NAV_ICON, 13.)).child(
                                label(cut(&p.branch, 16), SUB, Role::Code)
                                    .min_w_0()
                                    .truncate(),
                            )
                        }),
                )
            });
        let fill = Hsla::from(rgb(RAISED));
        let border = Hsla::from(rgb(LINE));
        let center = self
            .plain_button("usage", Act::Modal(Dialog::Metrics), cx)
            .debug_selector(|| "telemetry-pill".into())
            .h((Role::Body.line_height() + px(8.)).max(px(28.)))
            .px(px(11.))
            .gap(px(8.))
            .rounded_full()
            .bg(fill)
            .border_1()
            .border_color(border)
            .when(active, |d| {
                d.bg(fill.blend(tint.opacity(if light { 0.045 } else { 0.075 })))
                    .border_color(border.blend(tint.opacity(0.62)))
                    .shadow(vec![BoxShadow {
                        color: tint.opacity(if light { 0.07 } else { 0.16 }),
                        offset: Point::default(),
                        blur_radius: px(7.),
                        spread_radius: px(0.),
                    }])
            })
            .hover(move |d| d.border_color(tint).bg(fill.blend(tint.opacity(0.1))))
            .active(move |d| d.bg(fill.blend(tint.opacity(0.14))))
            .child(
                row()
                    .gap(px(6.))
                    .overflow_hidden()
                    .w(fit.model)
                    .flex_shrink_0()
                    .when_some(signal, |d, signal| {
                        d.child(
                            div()
                                .debug_selector(|| "header-activity".into())
                                .flex_none()
                                .child(signal.indicator(INDICATOR, &self.layout.motion)),
                        )
                    })
                    .child(symbol)
                    .child(
                        label(caption, MAIN, Role::Body)
                            .text_color(tint)
                            .min_w_0()
                            .truncate(),
                    ),
            )
            .when(fit.quota, |d| d.child(self.quota_strip()))
            .child(div().w(px(1.)).h(Role::Number.size()).bg(rgb(LINE)))
            .child(counter(format!("{tokens} tok"), MAIN, TOKENS))
            .when(fit.detailed, |b| b.child(counter(cost, SUB, COST)))
            .child(counter(format!("{rate} t/s"), BLUE, RATE));
        let latest = self.health.back();
        let cpu = latest.map_or(0., |s| s.cpu);
        let mem = latest.map_or(0., |s| s.memory_gb);
        let recent = self
            .health
            .iter()
            .skip(self.health.len().saturating_sub(24));
        let right = row()
            .debug_selector(|| "telemetry-tools".into())
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(px(TOOL_GAP))
            .pr(px(TOOL_INSET))
            .when(fit.health, |r| {
                r.pl(px(12.))
                    .child(counter(format!("CPU {cpu:>3.0}%"), SUB, CPU))
                    .child(spark(recent.clone().map(|s| s.cpu / 100.).collect(), GREEN))
                    .child(counter(format!("MEM {mem:>5.1}G"), SUB, MEMORY).ml(px(7.)))
                    .child(spark(
                        recent
                            .map(|s| (s.memory_gb / s.total_memory_gb.max(1.)) as f32)
                            .collect(),
                        BLUE,
                    ))
            })
            .when(show_settings, |r| r.child(self.settings_button(cx)))
            .child(self.nav_glyph("help", "info", Act::Modal(Dialog::Info), cx))
            .child(if self.on_workspace() {
                self.nav_glyph("toggle-right", "drawer", Act::ToggleDrawer, cx)
            } else {
                self.nav_glyph("back-workspace", "back", Act::Deck(None), cx)
                    .debug_selector(|| "back-workspace".into())
                    .tooltip(navigation::hint("返回".ui_text(), Some("Esc".into())))
            });
        row()
            .h(px(HEADER))
            .w_full()
            .flex_shrink_0()
            .bg(self.background_options().surface(SIDE))
            .border_b_1()
            .border_color(rgb(BORDER))
            .window_control_area(WindowControlArea::Drag)
            .child(row().flex_1().min_w(fit.left).child(left))
            .child(center)
            .child(row().flex_1().min_w(fit.right).child(right))
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::{Deck, tests::fixture};
    use gpui::{Modifiers, TestAppContext};
    use std::time::Duration;

    #[gpui::test]
    fn settings_gear_shows_hint_and_opens_settings(cx: &mut TestAppContext) {
        let (view, cx, _rx) = fixture(cx);
        let gear = cx.debug_bounds("open-settings").unwrap();
        cx.simulate_mouse_move(gear.center(), None, Modifiers::none());
        cx.run_until_parked();
        cx.cx
            .background_executor
            .advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        assert!(cx.debug_bounds("navigation-hint").is_some());
        cx.simulate_click(gear.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Settings));
    }
}
