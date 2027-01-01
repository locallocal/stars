//! Desktop startup. The headless daemon never links the GPUI window code.
use super::{OpenSettings, Quit, UiText, Workspace, background, icons::Assets, settings};
use crate::engine;
use gpui::{prelude::*, *};
use std::{env, path::PathBuf};

fn initial_project() -> Option<PathBuf> {
    // Finder supplies a process serial number. Never default to indexing / or HOME.
    env::args_os()
        .nth(1)
        .filter(|s| !s.to_string_lossy().starts_with("-psn_"))
        .map(PathBuf::from)
        .or_else(|| {
            env::current_dir()
                .ok()
                .filter(|path| path.parent().is_some() && Some(path) != env::home_dir().as_ref())
        })
}

fn minimum_size() -> Size<Pixels> {
    size(px(super::layout::MIN_WINDOW_WIDTH), px(480.))
}

fn window_size(available: Size<Pixels>, preference: Option<&str>) -> Size<Pixels> {
    let Some((width, height)) = preference.and_then(|value| value.split_once('x')) else {
        return available;
    };
    let (Ok(width), Ok(height)) = (width.parse::<u16>(), height.parse::<u16>()) else {
        return available;
    };
    let min = minimum_size();
    size(
        px(f32::from(width)).max(min.width).min(available.width),
        px(f32::from(height)).max(min.height).min(available.height),
    )
}

pub(crate) fn run() {
    // Resolve a pending directory change before even reading restore_recent.
    let migration = crate::store::location::Location::activate_pending();
    let (tx, events) = if settings::restore_recent() {
        engine::start(initial_project())
    } else {
        engine::start_with_restore(initial_project(), crate::remote::Mode::Desktop, false)
    };
    Application::new().with_assets(Assets).run(move |cx| {
        let available = cx.primary_display().map_or_else(
            || size(px(1360.), px(840.)),
            |display| {
                let area = display.bounds().size;
                size(
                    px((f32::from(area.width) - 56.).clamp(760., 1560.)),
                    px((f32::from(area.height) - 104.).clamp(520., 980.)),
                )
            },
        );
        let pref = env::var("STARS_WINDOW_SIZE").ok();
        let bounds = Bounds::centered(None, window_size(available, pref.as_deref()), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(minimum_size()),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Stars".into()),
                        appears_transparent: cfg!(target_os = "macos"),
                        traffic_light_position: Some(point(px(16.), px(15.))),
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let workspace = cx.new(|cx| {
                        let mut workspace = Workspace::new(tx, events, window, cx);
                        if let Err(err) = migration {
                            workspace.report_location_error(err);
                        }
                        workspace
                    });
                    cx.new(|cx| background::Desktop::new(workspace, window, cx))
                },
            )
            .expect("无法打开 Stars");
        let window = background::Handle(window);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let quit = if cfg!(target_os = "macos") {
            "cmd-q"
        } else {
            "ctrl-shift-q"
        };
        cx.on_action(move |_: &Quit, cx| {
            let _ = window.update(cx, |this, _, cx| {
                if !Keystroke::parse(quit).is_ok_and(|key| this.record_shortcut(&key, cx)) {
                    this.request_close(None, cx);
                }
            });
        });
        cx.on_action(move |_: &OpenSettings, cx| {
            let _ = window.update(cx, |this, win, cx| {
                if this.dialog.active.is_none() {
                    win.activate_window();
                    this.apply(settings::open(), win, cx);
                }
            });
        });
        cx.bind_keys([KeyBinding::new(quit, Quit, None)]);
        set_menus(cx);
        cx.activate(true);
    });
}

pub(super) fn set_menus(cx: &App) {
    cx.set_menus(vec![Menu {
        name: "Stars".into(),
        items: vec![
            MenuItem::action("设置…".ui_text(), OpenSettings),
            MenuItem::separator(),
            MenuItem::action("退出 Stars".ui_text(), Quit),
        ],
    }]);
}

#[cfg(test)]
mod tests {
    use super::window_size;
    use gpui::{px, size};

    #[test]
    fn window_size_respects_available_space_and_rejects_partial_dimensions() {
        let available = size(px(1050.), px(900.));
        assert_eq!(
            window_size(available, Some("1800x320")),
            size(px(1050.), px(480.))
        );
        assert_eq!(window_size(available, Some("810x")), available);
        assert_eq!(window_size(available, None), available);
    }
}
