//! The strength slider previews a transient value in the active window.
//! A gesture persists once, on release, even outside the track.
use super::{Action, *};
use crate::extensions::themes::NAV_ACCENT;
use crate::ui::background::{Kind, Options};

#[derive(Default)]
pub(super) struct Slider {
    track: Rc<Cell<Bounds<Pixels>>>,
    draft: Option<u8>,
    focused: bool,
}

impl Slider {
    pub(super) fn clear(&mut self) {
        self.draft = None;
        self.focused = false;
    }

    fn value(&self, x: Pixels) -> u8 {
        let b = self.track.get();
        let unit = f32::from(x - b.left()) / f32::from(b.size.width).max(1.);
        (unit.clamp(0., 1.) * 100.).round() as u8
    }
}

impl Workspace {
    pub(in crate::ui) fn background_options(&self) -> Options {
        let mut options = self.settings.prefs.background;
        if let Some(level) = self.settings.effects.draft {
            options.intensity = level;
        }
        options
    }

    pub(in crate::ui) fn drag_background_intensity(&mut self, e: &MouseMoveEvent, cx: &mut Cx) {
        let slider = &mut self.settings.effects;
        let Some(old) = slider.draft else { return };
        if !e.dragging() {
            self.finish_background_intensity(cx);
            return;
        }
        let next = slider.value(e.position.x);
        if next != old {
            slider.draft = Some(next);
            cx.notify();
        }
    }

    pub(in crate::ui) fn finish_background_intensity(&mut self, cx: &mut Cx) -> bool {
        let Some(level) = self.settings.effects.draft.take() else {
            return false;
        };
        self.set_background_intensity(level, cx);
        cx.notify();
        true
    }

    fn set_background_intensity(&mut self, level: u8, cx: &mut Cx) {
        if level != self.settings.prefs.background.intensity {
            self.error = None;
            self.change_prefs(cx, |p| p.background.intensity = level);
        }
    }

    pub(super) fn background_intensity_key(&mut self, key: &str, cx: &mut Cx) -> bool {
        let slider = &mut self.settings.effects;
        if !slider.focused {
            return false;
        }
        if slider.draft.is_some() {
            if key == "escape" {
                slider.clear();
            }
            return true;
        }
        let current = self.settings.prefs.background.intensity;
        let level = match key {
            "left" => current.saturating_sub(1),
            "right" => (current + 1).min(100),
            "home" => 0,
            "end" => 100,
            _ => return false,
        };
        self.set_background_intensity(level, cx);
        true
    }

    fn intensity_slider(&self, value: u8, cx: &Cx) -> Stateful<Div> {
        let slider = &self.settings.effects;
        let track = slider.track.clone();
        let focused = slider.focused;
        row()
            .id("background-intensity")
            .debug_selector(|| "background-intensity".into())
            .min_w_0()
            .flex_1()
            .h(px(32.))
            .px(px(9.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|w, e: &MouseDownEvent, window, cx| {
                    w.focus.focus(window);
                    w.marked.clear();
                    w.settings.searching = false;
                    let slider = &mut w.settings.effects;
                    slider.focused = true;
                    slider.draft = Some(slider.value(e.position.x));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .when(focused, |d| {
                d.on_mouse_down_out(cx.listener(|w, _, _, cx| {
                    w.settings.effects.clear();
                    cx.notify();
                }))
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        track.set(b);
                        let ink = rgb(NAV_ACCENT);
                        let mut fill_to = b;
                        fill_to.size.width = b.size.width * (value as f32 / 100.);
                        window.paint_quad(fill(b, rgb(LINE)).corner_radii(px(3.)));
                        if value > 0 {
                            window.paint_quad(fill(fill_to, ink).corner_radii(px(3.)));
                        }
                        let center = point(fill_to.right(), b.center().y);
                        let disc = |r| Bounds::centered_at(center, size(px(r), px(r)));
                        if focused {
                            window.paint_quad(fill(disc(19.), ink).corner_radii(px(10.)));
                        }
                        window.paint_quad(fill(disc(15.), rgb(CANVAS)).corner_radii(px(8.)));
                        window.paint_quad(fill(disc(13.), rgb(MAIN)).corner_radii(px(7.)));
                    },
                )
                .w_full()
                .h(px(5.)),
            )
    }

    fn effect_tile(&self, kind: Kind, selected: bool, height: f32, cx: &Cx) -> Stateful<Div> {
        let id = SharedString::from(format!("background-{kind:?}").to_lowercase());
        let title = kind.label();
        let frame = div()
            .relative()
            .w_full()
            .h(px(height))
            .rounded(px(9.))
            .overflow_hidden()
            .bg(rgb(CANVAS))
            .child(background::preview(kind))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(9.))
                    .when(selected, |d| d.border_2().border_color(rgb(NAV_ACCENT)))
                    .when(!selected, |d| {
                        d.border_1()
                            .border_color(rgb(LINE))
                            .group_hover("effect", |s| s.border_color(rgb(NAV_ACCENT)))
                    }),
            )
            .when(selected, |d| {
                d.child(
                    row()
                        .absolute()
                        .top(px(7.))
                        .right(px(7.))
                        .size(px(21.))
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(NAV_ACCENT))
                        .child(icon("check", CANVAS, 14.)),
                )
            });
        self.plain_button(id.clone(), act(Action::BackgroundKind(kind)), cx)
            .debug_selector(move || id.to_string())
            .tooltip(layout::hint(title.ui_text(), None))
            .group("effect")
            .flex_col()
            .min_w_0()
            .h_auto()
            .px_0()
            .gap(px(7.))
            .child(frame)
            .child(
                label(
                    title,
                    if selected { NAV_ACCENT } else { MAIN },
                    if selected { Role::Emphasis } else { Role::Body },
                )
                .w_full()
                .text_center()
                .whitespace_normal(),
            )
    }

    pub(super) fn background_settings(
        &self,
        group: Div,
        width: f32,
        height: f32,
        col_w: f32,
        cx: &Cx,
    ) -> Div {
        let options = self.background_options();
        let group = group.child(
            row().justify_between().child(section("背景效果")).child(
                self.pref_switch(
                    "background-enabled",
                    options.enabled,
                    act(Action::ToggleBackground),
                    cx,
                )
                .debug_selector(|| "background-enabled".into()),
            ),
        );
        if !options.enabled {
            return group;
        }

        let wide = px(width) >= Role::Body.width_for(72).max(px(610.));
        let cols = if wide { 3 } else { 2 };
        let gap = if wide { 18. } else { 12. };
        let tile_width = (width + gap) / f32::from(cols) - gap;
        let tile_height = (tile_width * 0.38).min(height * 0.11).clamp(70., 126.);
        let grid = div()
            .grid()
            .w_full()
            .grid_cols(cols)
            .gap_x(px(gap))
            .gap_y(px(14.))
            .children(
                Kind::ALL
                    .into_iter()
                    .map(|kind| self.effect_tile(kind, options.kind == kind, tile_height, cx)),
            );

        group
            .child(grid)
            .child(
                row()
                    .min_h(px(44.))
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        label("效果强度", MAIN, Role::Body)
                            .w(px(col_w))
                            .whitespace_normal(),
                    )
                    .child(self.intensity_slider(options.intensity, cx))
                    .child(grow().max_w(px((width * 0.19 - 80.).max(0.))))
                    .child(
                        label(format!("{}%", options.intensity), MAIN, Role::Number)
                            .w(Role::Number.width_for(5))
                            .text_right(),
                    ),
            )
            .child(
                row()
                    .min_h(px(28.))
                    .gap(px(12.))
                    .child(
                        label("减少动态效果", MAIN, Role::Body)
                            .flex_1()
                            .whitespace_normal(),
                    )
                    .child(
                        self.pref_switch(
                            "background-reduce",
                            options.reduced_motion,
                            act(Action::ReduceMotion),
                            cx,
                        )
                        .debug_selector(|| "background-reduce".into()),
                    ),
            )
    }
}
