use super::*;
use crate::extensions::themes::{NAV_ACCENT, NAV_ICON};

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
    fn new(width: Pixels, compact: bool) -> Self {
        let cells = |n| Role::Number.width_for(n);
        let left = px(LEADING + 68.) + Role::Body.width_for(6);
        let mut right = px(105.); // Three glyphs, two gaps and an edge inset.
        let detailed = width >= px(950.);
        let model = if detailed {
            (Role::Body.width_for(17) + px(20.)).clamp(px(158.), px(204.))
        } else {
            px(96.)
        };
        // Pill padding, divider and inter-item gaps.
        let mut pill = px(45.) + model + cells(TOKENS) + cells(RATE);
        if detailed {
            pill += cells(COST) + px(8.);
        }
        let strip = panels::quota_width() + px(8.);
        let quota = width >= px(1260.) && width >= left + pill + strip + right;
        if quota {
            pill += strip;
        }
        let meters = cells(CPU) + cells(MEMORY) + px(93.);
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
        let (agent, tint, symbol) = if let Some(s) = current {
            let a = preset(&s.agent);
            (
                SharedString::from(a.name),
                a.color,
                a.icon(14.).into_any_element(),
            )
        } else {
            (
                "本机".ui_text(),
                NAV_ACCENT,
                icon("logo", NAV_ACCENT, 14.).into_any_element(),
            )
        };
        let agent = agent.as_str();
        let m = current.map(|s| &s.metrics);
        let model = m.map_or("", |m| m.model.as_str());
        let tokens = compact(m.map_or(0, |m| m.tokens));
        let cost = m
            .and_then(|m| m.cost_usd)
            .map_or("$ —".into(), |v| format!("${v:.2}"));
        let rate = m
            .and_then(|m| m.tps)
            .map_or("—".into(), |v| format!("{v:.1}"));
        let fit = HeaderFit::new(px(width), self.layout.compact);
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
            let room = fit.model - px(20.);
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
        let left = row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap(px(5.))
            .pl(px(LEADING))
            .child(self.nav_glyph("toggle-left", "sidebar", Act::ToggleSide, cx))
            .child(
                self.button("root-menu", Act::Modal(Dialog::Trees), cx)
                    .min_w_0()
                    .flex_shrink()
                    .gap(px(6.))
                    .child(
                        label(
                            p.map_or_else(|| "项目".ui_text().to_string(), |p| name(&p.root)),
                            MAIN,
                            Role::Emphasis,
                        )
                        .min_w_0()
                        .truncate(),
                    )
                    .when(fit.branch, |d| {
                        d.child(icon("branch", NAV_ICON, 13.)).child(
                            label(
                                p.map_or("—".into(), |p| cut(&p.branch, 20)),
                                SUB,
                                Role::Code,
                            )
                            .min_w_0()
                            .truncate(),
                        )
                    })
                    .child(icon("down", NAV_ICON, 12.)),
            );
        let center = self
            .button("usage", Act::Modal(Dialog::Metrics), cx)
            .debug_selector(|| "telemetry-pill".into())
            .h((Role::Body.line_height() + px(8.)).max(px(28.)))
            .px(px(9.))
            .gap(px(8.))
            .rounded(px(7.))
            .bg(rgb(RAISED))
            .border_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap(px(6.))
                    .overflow_hidden()
                    .w(fit.model)
                    .flex_shrink_0()
                    .child(symbol)
                    .child(label(caption, tint, Role::Body).min_w_0().truncate()),
            )
            .when(fit.quota, |d| d.child(self.quota_strip()))
            .child(div().w(px(1.)).h(Role::Number.size()).bg(rgb(LINE)))
            .child(counter(format!("{tokens} tok"), SUB, TOKENS))
            .when(fit.detailed, |b| b.child(counter(cost, SUB, COST)))
            .child(counter(format!("{rate} t/s"), BLUE, RATE));
        let (cpu, mem) = self.health.last().copied().unwrap_or_default();
        let right = row()
            .debug_selector(|| "telemetry-tools".into())
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(px(6.))
            .pr(px(12.))
            .when(fit.health, |r| {
                r.child(counter(format!("CPU {cpu:>3.0}%"), SUB, CPU))
                    .child(spark(
                        self.health.iter().map(|(c, _)| *c / 100.).collect(),
                        GREEN,
                    ))
                    .child(counter(format!("MEM {mem:>5.1}G"), SUB, MEMORY).ml(px(7.)))
                    .child(spark(
                        self.health
                            .iter()
                            .map(|(_, m)| (*m / (mem * 1.7).max(1.)) as f32)
                            .collect(),
                        0x818cf8,
                    ))
            })
            .child(
                self.nav_glyph("open-settings", "gear", settings::open(), cx)
                    .debug_selector(|| "open-settings".into())
                    .tooltip(navigation::hint("设置".ui_text(), Some(format!("{MOD},")))),
            )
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
            .bg(rgb(SIDE))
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
