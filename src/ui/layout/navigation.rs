//! Expanded navigation uses the same geometry in the workspace and settings.
use super::*;
use crate::extensions::themes::{self, NAV_ACCENT, NAV_ICON};

pub(super) const INSET: f32 = 14.;
pub(super) const GAP: f32 = 12.;
const GROUP: f32 = 16.;
pub(super) const ROW: f32 = 38.;
pub(super) const SPACE: f32 = 3.;
pub(super) const ICON: f32 = 17.;
pub(super) const GLYPH_BUTTON: f32 = 27.;
pub(super) const NAV_BUTTON: &str = "nav-button";

struct Hint {
    title: SharedString,
    key: Option<String>,
}

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .debug_selector(|| "navigation-hint".into())
            .gap(px(8.))
            .px(px(9.))
            .py(px(6.))
            .rounded(px(6.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(LINE))
            .shadow_md()
            .child(label(self.title.clone(), MAIN, Role::Hint))
            .when_some(self.key.clone(), |d, key| d.child(keycap(key)))
    }
}

pub(in crate::ui) fn hint(
    title: SharedString,
    key: Option<String>,
) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| {
        cx.new(|_| Hint {
            title: title.clone(),
            key: key.clone(),
        })
        .into()
    }
}

#[derive(Clone, Copy)]
pub(in crate::ui) struct Sidebar {
    pub(super) width: f32,
    pub(in crate::ui) compact: bool,
}

impl Workspace {
    // Both switches use the title-bar glyph. Selection and the tooltip tell
    // the user which of the two independent modes the button controls.
    pub(super) fn sidebar_switch(
        &self,
        id: &'static str,
        action: Act,
        active: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        // GPUI stores pending hover hints by element ID. Switching direction
        // must drop the previous hint even if the pointer hasn't moved.
        Sidebar::glyph(
            self.plain_button((id, usize::from(active)), action, cx),
            "sidebar",
            active,
        )
        .debug_selector(move || id.into())
        .when(active, |b| {
            b.border_1()
                .border_color(Hsla::from(rgb(NAV_ACCENT)).opacity(0.42))
        })
    }

    pub(in crate::ui) fn nav_glyph(
        &self,
        id: &'static str,
        symbol: &'static str,
        act: Act,
        cx: &Cx,
    ) -> Stateful<Div> {
        Sidebar::glyph(self.plain_button(id, act, cx), symbol, false)
    }

    pub(super) fn settings_button(&self, cx: &Cx) -> Stateful<Div> {
        self.nav_glyph("open-settings", "gear", settings::open(), cx)
            .debug_selector(|| "open-settings".into())
            .tooltip(hint("设置".ui_text(), Some(format!("{MOD},"))))
    }
}

impl Sidebar {
    pub(super) fn glyph(
        button: Stateful<Div>,
        symbol: &'static str,
        selected: bool,
    ) -> Stateful<Div> {
        Self::interactive(button, selected)
            .size(px(GLYPH_BUTTON))
            .px_0()
            .justify_center()
            .child(Self::symbol(symbol, selected, 15.))
    }

    pub(in crate::ui) fn new(width: f32) -> Self {
        Self {
            width,
            compact: px(width) < Role::Body.width_for(18) + px(80.),
        }
    }

    pub(in crate::ui) fn frame(self, settings: bool, background: background::Options) -> Div {
        // The workspace already has a title bar. Reserve its exact height on
        // the settings page so the logo and navigation never move on entry.
        col()
            .w(px(self.width))
            .h_full()
            .flex_shrink_0()
            .bg(background.surface(SIDE))
            .border_r_1()
            .border_color(rgb(BORDER))
            .px(px(INSET))
            .pt(px(if settings { HEADER } else { 0. }))
            .pb(px(13.))
            .gap(px(GROUP))
    }

    pub(in crate::ui) fn brand(self, title: &'static str, logo: &super::logo::Logo) -> Div {
        row()
            .debug_selector(|| "sidebar-logo".into())
            .h(px(40.))
            .w_full()
            .flex_shrink_0()
            .gap(px(10.))
            .pl(px(7.))
            .child(logo.mark(27.))
            .child(label("Stars", MAIN, Role::Page).flex_shrink_0())
            .when(!self.compact, |d| {
                d.child(div().w(px(1.)).h(px(16.)).mx(px(3.)).bg(rgb(LINE)))
                    .child(fitted_label(title, NAV_ICON, Role::Body))
            })
            .when(self.compact, |d| d.child(grow()))
    }

    pub(in crate::ui) fn section() -> Div {
        col().min_w_0().gap(px(SPACE))
    }

    pub(in crate::ui) fn divider() -> Div {
        div()
            .h(px(1.))
            .my(px(GROUP - SPACE))
            .bg(rgb(BORDER))
            .flex_shrink_0()
    }

    pub(super) fn control(button: Stateful<Div>) -> Stateful<Div> {
        button
            .w_full()
            .min_w_0()
            .h(px(ROW))
            .rounded(px(6.))
            .px(px(INSET))
            .gap(px(GAP))
            .overflow_hidden()
    }

    pub(in crate::ui) fn interactive(button: Stateful<Div>, selected: bool) -> Stateful<Div> {
        let colors = themes::navigation();
        let button = button.group(NAV_BUTTON);
        if selected {
            button
                .bg(Self::selection())
                .hover(|d| d.bg(gpui::rgb(colors.selected_hover)))
                .active(|d| d.bg(gpui::rgb(colors.selected_pressed)))
        } else {
            button
                .hover(|d| d.bg(gpui::rgb(colors.hover)))
                .active(|d| d.bg(gpui::rgb(colors.pressed)))
        }
    }

    pub(in crate::ui) fn symbol(name: &'static str, selected: bool, size: f32) -> Svg {
        icon(name, if selected { NAV_ACCENT } else { NAV_ICON }, size)
            .group_hover(NAV_BUTTON, |d| d.text_color(rgb(NAV_ACCENT)))
    }

    pub(in crate::ui) fn search(
        button: Stateful<Div>,
        text: SharedString,
        active: bool,
    ) -> Stateful<Div> {
        Self::search_field(button, active).child(fitted_label(
            text,
            if active { MAIN } else { NAV_ICON },
            Role::Body,
        ))
    }

    pub(in crate::ui) fn search_field(button: Stateful<Div>, active: bool) -> Stateful<Div> {
        Self::interactive(Self::control(button), false)
            .debug_selector(|| "sidebar-search".into())
            .border_1()
            .border_color(rgb(if active { NAV_ACCENT } else { LINE }))
            .bg(rgb(SURFACE))
            .child(Self::symbol("search", active, ICON))
    }

    pub(in crate::ui) fn item(
        button: Stateful<Div>,
        symbol: &'static str,
        title: &'static str,
        active: bool,
    ) -> Stateful<Div> {
        let title = title.ui_text();
        Self::interactive(Self::control(button), active)
            .tooltip(hint(title.clone(), None))
            .child(Self::symbol(symbol, active, ICON))
            .child(fitted_label(
                title,
                if active { NAV_ACCENT } else { MAIN },
                if active { Role::Emphasis } else { Role::Body },
            ))
    }

    pub(super) fn rail_item(
        button: Stateful<Div>,
        symbol: &'static str,
        title: &'static str,
        selected: bool,
    ) -> Stateful<Div> {
        Self::interactive(button, selected)
            .tooltip(hint(title.ui_text(), None))
            .size(px(ROW))
            .px_0()
            .justify_center()
            .child(Self::symbol(symbol, selected, ICON))
    }

    pub(super) fn selection() -> Rgba {
        gpui::rgb(themes::navigation().selected)
    }

    pub(in crate::ui) fn footer(button: Stateful<Div>) -> Stateful<Div> {
        Self::interactive(Self::control(button), false).debug_selector(|| "sidebar-footer".into())
    }

    pub(in crate::ui) fn with_shortcut(
        self,
        item: Stateful<Div>,
        shortcut: String,
    ) -> Stateful<Div> {
        item.when(
            !self.compact && Role::Key.width_for(shortcut.chars().count()) < px(self.width * 0.25),
            |d| d.child(keycap(shortcut).flex_shrink_0()),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::tests::fixture;
    use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, point, px, size};
    use std::time::Duration;

    #[gpui::test]
    fn sidebar_controls_and_workspace_sections_show_hints(cx: &mut TestAppContext) {
        let (_view, cx, _rx) = fixture(cx);
        for (width, control) in [
            (1280., "toggle-left"),
            (1280., "nav-observatory"),
            (1280., "open-settings"),
            (1280., "toggle-rail"),
            (800., "nav-observatory"),
            (800., "open-settings"),
            (800., "toggle-rail"),
            (800., "nav-folder"),
            (800., "nav-bots"),
            (800., "nav-hosts"),
        ] {
            cx.simulate_resize(size(px(width), px(880.)));
            let target = cx.debug_bounds(control).unwrap();
            cx.simulate_mouse_move(target.center(), None, Modifiers::none());
            cx.cx
                .background_executor
                .advance_clock(Duration::from_millis(600));
            cx.run_until_parked();
            assert!(
                cx.debug_bounds("navigation-hint").is_some(),
                "{width} {control}"
            );
            cx.simulate_mouse_move(point(px(490.), px(270.)), None, Modifiers::none());
        }
    }

    #[gpui::test]
    fn compact_sections_remain_visible_at_minimum_window_height(cx: &mut TestAppContext) {
        let (_view, cx, _rx) = fixture(cx);
        cx.simulate_resize(size(px(720.), px(480.)));
        let controls = [
            "nav-folder",
            "nav-bots",
            "nav-hosts",
            "nav-observatory",
            "open-settings",
            "toggle-rail",
        ];
        let rail = cx.debug_bounds("compact-nav").unwrap();
        let before = controls.map(|id| cx.debug_bounds(id).unwrap());
        assert!(
            before
                .windows(2)
                .all(|pair| pair[0].bottom() < pair[1].top())
        );
        assert!(before.iter().all(|rect| rect.is_contained_within(&rail)));
        cx.simulate_event(ScrollWheelEvent {
            position: point(px(26.), px(180.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-420.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(controls.map(|id| cx.debug_bounds(id).unwrap()), before);
        assert!(
            cx.debug_bounds("sidebar-footer")
                .unwrap()
                .is_contained_within(&rail)
        );
    }
}
