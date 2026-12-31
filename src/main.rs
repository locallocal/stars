#![cfg_attr(not(feature = "desktop"), allow(dead_code, unused_imports))]
mod bots;
mod cli;
mod collaboration;
mod context;
mod engine;
#[cfg(feature = "desktop")]
mod extensions;
mod hosts;
mod integrations;
mod jobs;
mod ledger;
mod notes;
mod preview;
mod projects;
mod pty;
mod race;
mod recipe;
mod remote;
mod runs;
mod store;
mod telemetry;
mod transcript;
#[cfg(feature = "desktop")]
mod ui;
mod vt;

#[cfg(feature = "desktop")]
use gpui::{prelude::*, *};

fn main() {
    if let Some(result) = cli::entry() {
        match result {
            Ok(out) => println!("{out}"),
            Err(e) => {
                eprintln!("stars · {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    #[cfg(feature = "desktop")]
    desktop();
    #[cfg(not(feature = "desktop"))]
    {
        eprintln!("请使用 stars daemon 或 stars --help");
        std::process::exit(2);
    }
}
#[cfg(feature = "desktop")]
fn desktop() {
    // With no arguments a Finder launch restores the last visited project.
    // Never index the filesystem root or the entire home directory by default.
    let project = std::env::args_os()
        .nth(1)
        .filter(|s| !s.to_string_lossy().starts_with("-psn_"))
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .filter(|p| p.parent().is_some() && Some(p) != std::env::home_dir().as_ref())
        });
    let (tx, events) = engine::start(project);
    Application::new().with_assets(ui::Assets).run(move |cx| {
        let size = if let Some(display) = cx.primary_display() {
            let area = display.bounds().size;
            size(
                px((f32::from(area.width) - 56.).clamp(760., 1560.)),
                px((f32::from(area.height) - 104.).clamp(520., 980.)),
            )
        } else {
            size(px(1360.), px(840.))
        };
        let size = std::env::var("STARS_WINDOW_SIZE")
            .ok()
            .and_then(|value| {
                let (w, h) = value.split_once('x')?;
                Some(gpui::size(
                    px(w.parse::<u16>().ok()?.max(720) as f32).min(size.width),
                    px(h.parse::<u16>().ok()?.max(480) as f32).min(size.height),
                ))
            })
            .unwrap_or(size);
        let bounds = Bounds::centered(None, size, cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(gpui::size(px(720.), px(480.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Stars".into()),
                        appears_transparent: cfg!(target_os = "macos"),
                        traffic_light_position: Some(point(px(16.), px(15.))),
                    }),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| ui::Workspace::new(tx, events, window, cx)),
            )
            .expect("无法打开 Stars");
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.on_action(move |_: &ui::Quit, cx| {
            let _ = window.update(cx, |this, _, cx| this.request_close(None, cx));
        });
        cx.bind_keys([KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-q"
            } else {
                "ctrl-shift-q"
            },
            ui::Quit,
            None,
        )]);
        cx.set_menus(vec![Menu {
            name: "Stars".into(),
            items: vec![MenuItem::action("退出 Stars", ui::Quit)],
        }]);
        cx.activate(true);
    });
}
