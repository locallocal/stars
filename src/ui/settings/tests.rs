use super::{Action, Page, Role, open};
use crate::{
    extensions::{Settings, locale, themes},
    ui::{
        Act, Cmd, Deck, Dialog, Update,
        background::{Kind, Options},
        settings,
        tests::{act, fixture},
    },
};
use gpui::{
    Modifiers, MouseButton, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext,
    point, px, size,
};

#[gpui::test]
fn agent_search_accepts_cli_names_and_refreshes_on_open(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    for query in [
        "agy",
        "kimi-code",
        "qodercli",
        "qodercn",
        "qoderclicn",
        "qoder-cn",
        "traecli",
    ] {
        assert!(Page::Agents.matches(query), "{query}");
    }
    act(&view, cx, Act::Settings(Action::Open(Page::Agents)));
    assert!(rx.try_iter().any(|c| matches!(c, Cmd::Detect)));
}

#[gpui::test]
fn a_detection_refresh_changes_the_qoder_edition_without_adding_a_launcher(
    cx: &mut TestAppContext,
) {
    use crate::{agents::Discovery, ui::launcher::ProgramStatus};
    let (view, cx, commands) = fixture(cx);
    act(&view, cx, Act::Settings(Action::Open(Page::Agents)));
    act(
        &view,
        cx,
        Act::Settings(Action::More(super::pages::Action::Expand("qoder"))),
    );
    for international in [false, true, false] {
        let mut scan = Discovery::default();
        scan.qoder.global_desktop = true;
        scan.qoder.cn = Some("/tools/qoderclicn".into());
        let (path, edition) = if international {
            scan.qoder.global = Some("/tools/qodercli".into());
            ("/tools/qodercli", "国际版")
        } else {
            ("/tools/qoderclicn", "国内版")
        };
        scan.resolved.insert("qoder", path.into());
        let update = Update::Detected(vec!["qoder"], Default::default(), scan);
        cx.update(|window, app| view.update(app, |w, cx| w.update(update, window, cx)));
        cx.run_until_parked();
        view.read_with(cx, |w, _| {
            let [global, cn] = w.launcher.qoder_editions();
            assert_eq!(
                global.1,
                if international {
                    ProgramStatus::Ready
                } else {
                    ProgramStatus::DesktopOnly
                }
            );
            assert_eq!(cn.1, ProgramStatus::Ready);
            assert_eq!(w.launcher.qoder_choice("qoder"), Some(edition));
            assert!(w.launcher.program_hint("qoder").ends_with(path));
            assert_eq!(
                w.results()
                    .iter()
                    .filter(|(_, a)| matches!(a, Act::Start("qoder")))
                    .count(),
                1
            );
        });
    }
    assert!(
        !commands
            .try_iter()
            .any(|c| matches!(c, Cmd::Start(..) | Cmd::Close(..)))
    );
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("missing control {name}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn scroll_settings(cx: &mut VisualTestContext, distance: f32) {
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(575.), px(180.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-distance))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn mobile_search_opens_one_settings_page_without_changing_access(cx: &mut TestAppContext) {
    use crate::ui::UiText;
    let (view, cx, commands) = fixture(cx);
    act(&view, cx, open());
    for lang in 0..locale::LANGUAGES.len() {
        locale::activate(lang, Default::default());
        for term in ["手机", "配对码", "设备授权", "远程访问服务"] {
            let query = term.ui_text().to_lowercase();
            assert!(Page::Remote.matches(&query), "{query}");
            assert!(!Page::Privacy.matches(&query), "{query}");
        }
    }
    locale::activate(0, Default::default());
    act(&view, cx, Act::Settings(Action::Search));
    cx.simulate_input("配对");
    assert_eq!(
        view.read_with(cx, |w, _| w.settings.results()),
        vec![Page::Remote]
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(view.read_with(cx, |w, _| w.settings.page), Page::Remote);
    assert!(cx.debug_bounds("remote-power").is_some());
    assert!(cx.debug_bounds("new-code").is_none());
    assert!(!commands.try_iter().any(|cmd| matches!(cmd, Cmd::Remote(_))));
}

#[gpui::test]
fn mobile_controls_stay_above_a_scrolling_device_list(cx: &mut TestAppContext) {
    use crate::remote::{DEFAULT_ADDR, Request};
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(780.)));
    act(&view, cx, Act::Settings(Action::Open(Page::Remote)));
    click(cx, "remote-power");
    assert!(commands.try_iter().any(
        |cmd| matches!(cmd, Cmd::Remote(Request::Start(addr)) if addr.to_string() == DEFAULT_ADDR)
    ));
    view.update(cx, |w, cx| {
        w.remote.address = Some(DEFAULT_ADDR.into());
        w.remote.devices = (1..=24).map(|id| (id, format!("Device {id}"))).collect();
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "new-code");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Remote(Request::Pair)))
    );
    for code in [Some("01234567"), None] {
        view.update(cx, |w, cx| {
            w.remote.code = code.map(str::to_owned);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("pairing-code").is_some(), code.is_some());
    }
    let service = cx.debug_bounds("remote-service").unwrap();
    let power = cx.debug_bounds("remote-power").unwrap();
    scroll_settings(cx, 180.);
    assert!(cx.debug_bounds("remote-service").unwrap().top() < service.top());
    assert_eq!(cx.debug_bounds("remote-power").unwrap(), power);
    click(cx, "tool-refresh");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Remote(Request::Status)))
    );
    click(cx, "remote-power");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Remote(Request::Stop)))
    );
}

#[gpui::test]
fn mobile_device_rows_support_cancel_and_confirm_while_service_is_off(cx: &mut TestAppContext) {
    use crate::remote::Request;
    let (view, cx, commands) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(900.)));
    view.update(cx, |w, cx| {
        w.change_prefs(cx, |p| p.ui_size = crate::ui::typography::MAX_SIZE);
        w.remote.devices = vec![(42, "Long phone name ".repeat(3))];
    });
    act(&view, cx, Act::Settings(Action::Open(Page::Remote)));
    click(cx, "prefs-revoke-42");
    let devices = cx.debug_bounds("paired-devices").unwrap();
    for control in ["prefs-cancel-revoke", "prefs-confirm-revoke"] {
        assert!(
            cx.debug_bounds(control)
                .unwrap()
                .is_contained_within(&devices)
        );
    }
    click(cx, "prefs-cancel-revoke");
    // A late confirm event must not revoke a device after cancellation.
    act(
        &view,
        cx,
        Act::Settings(Action::More(super::pages::Action::Revoke(42))),
    );
    click(cx, "prefs-revoke-42");
    assert!(!commands.try_iter().any(|cmd| matches!(cmd, Cmd::Remote(_))));
    click(cx, "prefs-confirm-revoke");
    assert!(
        commands
            .try_iter()
            .any(|cmd| matches!(cmd, Cmd::Remote(Request::Revoke(42))))
    );
}

#[gpui::test]
fn keyboard_search_and_escape_preserve_the_active_session(cx: &mut TestAppContext) {
    let (view, cx, commands) = fixture(cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    });
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Settings));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    });
    cx.simulate_input("快捷键");
    assert_eq!(
        view.read_with(cx, |w, _| w.settings.results()),
        vec![Page::Shortcuts]
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(view.read_with(cx, |w, _| w.settings.page), Page::Shortcuts);
    cx.simulate_input("echo do-not-run");
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.deck.is_none()
        && w.library.current == Some(7)
        && w.feed().unwrap().editor.text.is_empty()));
    assert!(!commands.try_iter().any(|c| matches!(
        c,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Start(..) | Cmd::Close(..)
    )));
}

#[gpui::test]
fn general_pickers_update_the_active_theme_and_language(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(860.)));
    act(&view, cx, open());
    click(cx, "select-language");
    click(cx, "option-2");
    assert_eq!(locale::translate("设置").as_deref(), Some("Settings"));
    click(cx, "theme-dark");
    cx.simulate_keystrokes("down enter");
    assert_eq!(view.read_with(cx, |w, _| w.extensions.settings.theme), 1);
    act(&view, cx, Act::Settings(Action::Mode(None)));
    click(cx, "theme-light");
    click(cx, "option-9");
    click(cx, "theme-dark");
    click(cx, "option-2");
    view.read_with(cx, |w, _| {
        let s = &w.extensions.settings;
        assert!(s.follow_system);
        for (is_light, index) in [(true, 9), (false, 2)] {
            themes::set_system_light(is_light);
            s.apply();
            assert_eq!(themes::is_light(), is_light);
            assert_eq!(s.effective_theme(), index);
        }
    });
    act(&view, cx, Act::Settings(Action::Mode(Some(true))));
    act(&view, cx, Act::Settings(Action::Mode(Some(false))));
    assert_eq!(view.read_with(cx, |w, _| w.extensions.settings.theme), 2);
    act(&view, cx, Act::Settings(Action::Mode(Some(true))));
    click(cx, "theme-light");
    click(cx, "option-11");
    assert!(themes::is_light());
    assert_eq!(
        view.read_with(cx, |w, _| w.extensions.settings.palette_index(true)),
        11
    );
}

#[gpui::test]
fn fonts_save_reset_and_failures_are_scoped_to_preferences(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("preferences.json");
    view.update(cx, |w, cx| {
        w.settings.path = Some(path.clone());
        w.change_prefs(cx, |p| p.default_agent = "claude".into());
        w.settings.fonts = vec!["Menlo".into(), "Monaco".into()];
    });
    cx.simulate_resize(size(px(1360.), px(860.)));
    act(&view, cx, open());
    scroll_settings(cx, 420.);
    click(cx, "ui-font");
    cx.simulate_input("Men");
    cx.simulate_keystrokes("enter");
    let grow = Act::Settings(Action::Size {
        terminal: false,
        delta: 1,
    });
    act(&view, cx, grow.clone());
    act(
        &view,
        cx,
        Act::Settings(Action::Size {
            terminal: true,
            delta: 2,
        }),
    );
    let prefs = super::Preferences::load(&path).unwrap();
    assert_eq!(prefs.ui_font, "Menlo");
    assert_eq!((prefs.ui_size, prefs.terminal.font_size), (14, 15));
    assert_eq!(Role::Body.size(), px(14.));
    act(&view, cx, Act::Settings(Action::Reset));
    cx.simulate_keystrokes("escape");
    assert_eq!(Role::Body.size(), px(14.));
    act(&view, cx, Act::Settings(Action::Reset));
    cx.simulate_keystrokes("enter");
    let restored = super::Preferences::load(&path).unwrap();
    assert_eq!(restored.ui_size, 13);
    assert_eq!(restored.terminal.font_size, 13);
    assert_eq!(restored.default_agent, "claude");
    assert!(restored.ui_font.is_empty());
    view.update(cx, |w, _| {
        w.settings.path = Some(tmp.path().join("missing/prefs"))
    });
    act(&view, cx, grow);
    assert!(view.read_with(cx, |w, _| w.settings.failure.is_some()
        && w.settings.prefs.ui_size == 13));
    act(&view, cx, Act::Settings(Action::Back));
    act(&view, cx, Act::Modal(Dialog::Quick));
    assert!(
        view.read_with(cx, |w, _| crate::agents::AGENTS[w.dialog.index].id
            == "claude")
    );
}

#[gpui::test]
fn unreadable_preferences_and_extension_grants_are_preserved(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let tmp = tempfile::tempdir().unwrap();
    let prefs = tmp.path().join("preferences.json");
    let extensions = tmp.path().join("extensions.json");
    let original = b"{\"version\":";
    for path in [&prefs, &extensions] {
        std::fs::write(path, original).unwrap();
    }
    view.update(cx, |w, cx| {
        w.settings = settings::State::from_path(cx, Some(prefs.clone()));
        w.extensions = crate::ui::extensions::State::from_path(Some(extensions.clone()));
        assert!(!w.settings.prefs.terminal.native_logs);
        w.change_prefs(cx, |p| p.ui_size = 17);
        assert_eq!(w.settings.prefs.ui_size, 13);
        w.layout.drawer = Some(true);
        w.remember_layout();
    });
    act(&view, cx, open());
    act(&view, cx, Act::Settings(Action::Mode(Some(true))));
    assert!(view.read_with(cx, |w, _| w.error.is_some()));
    act(&view, cx, Act::Settings(Action::Reset));
    cx.simulate_keystrokes("enter");
    for path in [&prefs, &extensions] {
        assert_eq!(std::fs::read(path).unwrap(), original);
    }
}

#[gpui::test]
fn resize_commits_both_panel_preferences_on_release(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("preferences.json");
    view.update(cx, |w, _| w.settings.path = Some(path.clone()));
    cx.simulate_resize(size(px(1440.), px(900.)));
    for (handle, delta) in [("resize-drawer", -220.), ("resize-sidebar", 48.)] {
        if handle == "resize-sidebar" {
            act(&view, cx, open());
        }
        let previous = super::Preferences::load(&path).unwrap();
        let from = cx.debug_bounds(handle).unwrap().center();
        let to = from + point(px(delta), px(0.));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        assert_eq!(super::Preferences::load(&path).unwrap(), previous);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        assert_ne!(super::Preferences::load(&path).unwrap(), previous);
    }
    view.update(cx, |w, cx| {
        w.layout = Default::default();
        w.settings.prefs = super::Preferences::load(&path).unwrap();
        w.init_settings(cx);
        assert_eq!(
            (w.layout.sidebar_width, w.layout.drawer_width),
            (308., 560.)
        );
    });
}

#[gpui::test]
fn layout_is_restored_only_when_enabled(cx: &mut TestAppContext) {
    use crate::ui::layout::SidebarMode::{Full, Immersive, Rail};
    let (view, cx, _rx) = fixture(cx);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("preferences.json");
    view.update(cx, |w, cx| {
        w.settings.path = Some(path.clone());
        for mode in [Rail, Full, Immersive] {
            w.layout.sidebar_mode = Some(mode);
            w.layout.drawer = Some(true);
            w.layout.sidebar_width = 332.;
            w.layout.drawer_width = 585.;
            w.remember_layout();
            w.layout = Default::default();
            w.settings.prefs = super::Preferences::load(&path).unwrap();
            w.init_settings(cx);
            assert_eq!(w.layout.sidebar_mode, Some(mode));
            assert_eq!(w.layout.drawer, Some(true));
            assert_eq!(w.layout.sidebar_width, 332.);
            assert_eq!(w.layout.drawer_width, 585.);
        }

        w.change_prefs(cx, |p| p.restore = false);
        w.remember_layout();
        w.layout = Default::default();
        w.settings.prefs = super::Preferences::load(&path).unwrap();
        w.init_settings(cx);
        assert_eq!(w.layout.sidebar_mode, None);
        assert_eq!(w.layout.drawer, None);
        assert_eq!(w.layout.sidebar_width, 0.);
        assert_eq!(w.layout.drawer_width, 0.);
    });
}

#[gpui::test]
fn shortcuts_scroll_at_the_window_edge_and_short_results_do_not(cx: &mut TestAppContext) {
    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(800.), px(480.)));
    act(&view, cx, Act::Settings(Action::Open(Page::Shortcuts)));
    let header = cx.debug_bounds("settings-header").unwrap();
    let content = cx.debug_bounds("settings-content").unwrap();
    let track = cx.debug_bounds("page-scrollbar").unwrap();
    assert_eq!(header.left(), content.left());
    assert_eq!(header.right(), content.right());
    assert_eq!(content.top(), header.bottom());
    assert!(content.bottom() > track.bottom());
    assert!(track.left() > content.right());
    assert_eq!(track.right(), px(800.));
    assert_eq!(track.top(), header.bottom());
    assert_eq!(track.bottom(), px(480.));

    let start = point(track.center().x, track.top() + px(5.));
    let end = point(track.center().x, track.bottom() - px(1.));
    scroll_settings(cx, 80.);
    assert!(cx.debug_bounds("settings-content").unwrap().top() < content.top());
    scroll_settings(cx, -80.);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_some()));
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
    assert_eq!(cx.debug_bounds("settings-header").unwrap(), header);
    let scrolled = cx.debug_bounds("settings-content").unwrap();
    assert!(
        (scrolled.bottom() - track.bottom()).abs() <= px(1.),
        "before {content:?}, after {scrolled:?}, track {track:?}"
    );

    act(&view, cx, Act::Settings(Action::Search));
    cx.simulate_input("no-matching-setting");
    let hits = cx.debug_bounds("settings-content").unwrap();
    assert_eq!(hits.top(), header.bottom());
    assert!(hits.bottom() < track.bottom());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
    assert_eq!(cx.debug_bounds("settings-content").unwrap(), hits);
}

#[gpui::test]
fn extension_scrollbar_uses_the_market_scroll_handle_below_the_search(cx: &mut TestAppContext) {
    use crate::ui::extensions::{Action as Extension, Page as ExtensionPage};

    let (view, cx, _rx) = fixture(cx);
    cx.simulate_resize(size(px(820.), px(520.)));
    act(
        &view,
        cx,
        Act::Extensions(Extension::Open(ExtensionPage::Market)),
    );
    let track = cx.debug_bounds("page-scrollbar").unwrap();
    let search = cx.debug_bounds("ext-search").unwrap();
    let scroll = view.read_with(cx, |w, _| w.extensions.scroll.clone());
    assert!(search.bottom() <= track.top());
    assert_eq!(scroll.bounds().right(), track.right());
    assert!(scroll.max_offset().height > px(0.));
    cx.simulate_click(track.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(scroll.offset().y < px(0.));
    assert!(view.read_with(cx, |w, _| w.layout.scrollbar.is_none()));
    assert_eq!(cx.debug_bounds("ext-search").unwrap(), search);
    act(&view, cx, Act::Extensions(Extension::ClearSearch));
    assert_eq!(scroll.offset().y, px(0.));
    assert_eq!(
        cx.debug_bounds("settings-content").unwrap().top(),
        track.top()
    );
}

#[gpui::test]
fn all_pages_render_at_minimum_size_without_sending_terminal_input(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(480.)));
    for lang in 0..locale::LANGUAGES.len() {
        locale::activate(lang, Default::default());
        for page in Page::ALL {
            act(&view, cx, Act::Settings(settings::Action::Open(page)));
            cx.simulate_input("text");
            assert_eq!(view.read_with(cx, |w, _| w.settings.page), page);
        }
    }
    locale::activate(0, Default::default());
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Start(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn quit_preference_respects_explicit_session_and_port_checks(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    act(&view, cx, open());
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.library.items.clear();
            w.update(Update::Guard(None, vec![], false, 2), window, cx);
            assert!(matches!(
                w.dialog.active,
                Some(Dialog::Confirm { running: 2, .. })
            ));
        })
    });
    act(&view, cx, Act::Dismiss);
    act(&view, cx, Act::Settings(Action::ConfirmQuit));
    for (target, ports, unknown) in [
        (Some(7), vec![], false),
        (None, vec![8080], false),
        (None, vec![], true),
    ] {
        cx.update(|window, app| {
            view.update(app, |w, cx| {
                w.update(Update::Guard(target, ports, unknown, 1), window, cx)
            })
        });
        assert!(view.read_with(cx, |w, _| matches!(
            w.dialog.active,
            Some(Dialog::Confirm { .. })
        )));
        act(&view, cx, Act::Dismiss);
    }
    assert!(!rx.try_iter().any(|c| matches!(c, Cmd::Close(..))));
    cx.update(|window, app| {
        view.update(app, |w, cx| {
            w.update(Update::Guard(None, vec![], false, 1), window, cx)
        })
    });
    assert!(rx.try_iter().any(|c| matches!(c, Cmd::Close(None))));
}

#[test]
fn system_theme_selection_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("extensions.json");
    let mut settings = Settings::default();
    settings.choose_theme(3);
    settings.choose_theme(10);
    settings.follow_system = true;
    settings.save(&path).unwrap();
    let restored = Settings::load(&path).unwrap();
    assert!(restored.follow_system);
    assert_eq!(restored.palette_index(true), 10);
    assert_eq!(restored.palette_index(false), 3);
    settings.night_theme = Some(13);
    assert!(settings.save(&path).is_err());
}

#[gpui::test]
fn language_search_persists_without_changing_running_sessions(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("extensions.json");
    view.update(cx, |w, _| {
        w.extensions = crate::ui::extensions::State::from_path(Some(path.clone()));
    });
    cx.simulate_resize(size(px(1360.), px(860.)));
    act(&view, cx, open());
    for (query, code) in [
        ("deutsch", "de"),
        ("英语", "en"),
        ("Korean", "ko"),
        ("日本語", "ja"),
        ("français", "fr"),
        ("简体中文", "zh-CN"),
    ] {
        click(cx, "select-language");
        cx.simulate_input(query);
        cx.simulate_keystrokes("enter");
        let expected = locale::index(code).unwrap();
        assert_eq!(locale::active_index(), expected, "{query}");
        let saved = Settings::load(&path).unwrap();
        assert_eq!(saved.language, expected);
        assert!(!saved.follow_system_language);
        assert!(saved.custom_language.is_none());
    }
    click(cx, "select-language");
    cx.simulate_input("unknown");
    cx.simulate_keystrokes("down enter escape");
    assert_eq!(locale::active_index(), 0);
    click(cx, "select-language");
    click(cx, "option-6");
    let saved = Settings::load(&path).unwrap();
    assert!(saved.follow_system_language);
    assert_eq!(locale::active_index(), locale::system_language());
    assert!(view.read_with(cx, |w, _| {
        w.library.active().is_some_and(|s| s.pid == Some(123))
    }));
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Start(..) | Cmd::Close(..)
    )));
    locale::activate(0, Default::default());
}

#[gpui::test]
fn installed_language_packs_can_be_reselected_and_disabled(cx: &mut TestAppContext) {
    use crate::ui::extensions::{Action as Extension, Page as ExtensionPage};
    let (view, cx, _rx) = fixture(cx);
    let id = "stars.fr-nav";
    act(
        &view,
        cx,
        Act::Extensions(Extension::Open(ExtensionPage::Market)),
    );
    act(&view, cx, Act::Extensions(Extension::Install(id.into())));
    act(&view, cx, Act::Extensions(Extension::Confirm));
    cx.simulate_resize(size(px(1360.), px(860.)));
    act(&view, cx, open());
    click(cx, "select-language");
    click(cx, "option-3");
    assert_eq!(locale::active_index(), 3);
    click(cx, "select-language");
    cx.simulate_input("fr-nav");
    cx.simulate_keystrokes("enter");
    assert_eq!(locale::translate("任务助手").as_deref(), Some("Assistants"));
    assert_eq!(locale::translate("设置").as_deref(), Some("Réglages"));
    act(
        &view,
        cx,
        Act::Extensions(Extension::Open(ExtensionPage::Installed)),
    );
    act(&view, cx, Act::Extensions(Extension::Disable(id.into())));
    assert_eq!(locale::active_index(), 3);
    act(&view, cx, open());
    click(cx, "select-language");
    cx.simulate_input("fr-nav");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |w, _| {
        assert!(w.settings.menu.is_some());
        assert!(crate::ui::languages::options(&w.extensions.settings, "fr-nav").is_empty());
        assert!(w.extensions.settings.custom_language.is_none());
    });
    assert_eq!(locale::active_index(), 3);
    locale::activate(0, Default::default());
}

#[gpui::test]
fn terminal_settings_link_returns_from_the_shared_fleet_without_losing_a_draft(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(980.)));
    act(&view, cx, open());
    act(&view, cx, Act::Settings(Action::Search));
    cx.simulate_input("SSH");
    assert_eq!(
        view.read_with(cx, |w, _| w.settings.results()),
        vec![Page::Terminal]
    );
    cx.simulate_keystrokes("enter");
    click(cx, "prefs-hosts");
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Hosts));
    click(cx, "host-new");
    cx.simulate_input("preview");
    click(cx, "back-workspace");
    view.read_with(cx, |w, _| {
        assert_eq!(w.deck, Some(Deck::Settings));
        assert_eq!(w.settings.page, Page::Terminal);
    });
    click(cx, "prefs-hosts");
    assert!(view.read_with(cx, |w, _| w.host_editor_active()));
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |w, _| w.deck), Some(Deck::Settings));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::OpenHost(..) | Cmd::Input(..) | Cmd::Start(..)))
    );
}

#[gpui::test]
fn all_background_presets_persist_and_switches_preserve_selection(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    view.update(cx, |w, _| w.settings.path = Some(path.clone()));
    cx.simulate_resize(size(px(1360.), px(1040.)));
    act(&view, cx, open());
    assert_eq!(
        view.read_with(cx, |w, _| w.background_options()),
        Options::default()
    );
    for (id, kind) in [
        ("background-dots", Kind::Dots),
        ("background-meteors", Kind::Meteors),
        ("background-stars", Kind::Stars),
        ("background-rain", Kind::Rain),
        ("background-orbits", Kind::Orbits),
        ("background-fireflies", Kind::Fireflies),
        ("background-bokeh", Kind::Bokeh),
        ("background-aurora", Kind::Aurora),
        ("background-noise", Kind::Noise),
    ] {
        click(cx, id);
        assert_eq!(view.read_with(cx, |w, _| w.background_options().kind), kind);
        assert_eq!(
            super::Preferences::load(&path).unwrap().background.kind,
            kind
        );
    }
    click(cx, "background-reduce");
    click(cx, "background-enabled");
    let hidden = super::Preferences::load(&path).unwrap().background;
    assert!(!hidden.enabled && hidden.reduced_motion && hidden.kind == Kind::Noise);
    click(cx, "background-enabled");
    assert_eq!(
        view.read_with(cx, |w, _| w.background_options()),
        Options {
            enabled: true,
            ..hidden
        }
    );
    act(&view, cx, Act::Settings(Action::Reset));
    cx.simulate_keystrokes("enter");
    assert_eq!(
        super::Preferences::load(&path).unwrap().background,
        Options::default()
    );
    assert!(view.read_with(cx, |w, _| w.library.current == Some(7)));
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Close(..) | Cmd::Start(..)
    )));
}

#[gpui::test]
fn background_intensity_previews_then_commits_or_cancels(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    view.update(cx, |w, _| w.settings.path = Some(path.clone()));
    cx.simulate_resize(size(px(1360.), px(1040.)));
    act(&view, cx, open());
    let slider = cx.debug_bounds("background-intensity").unwrap();
    let from = slider.center();
    let end = point(slider.right() + px(24.), from.y);
    let saved = || {
        super::Preferences::load(&path)
            .unwrap()
            .background
            .intensity
    };
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    assert_eq!(
        view.read_with(cx, |w, _| w.background_options().intensity),
        50
    );
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    assert_eq!(
        view.read_with(cx, |w, _| w.background_options().intensity),
        100
    );
    assert!(!path.exists());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    assert_eq!(saved(), 100);
    cx.simulate_keystrokes("left");
    assert_eq!(saved(), 99);
    cx.simulate_keystrokes("home left");
    assert_eq!(saved(), 0);
    cx.simulate_keystrokes("end right");
    assert_eq!(saved(), 100);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
    assert!(view.read_with(cx, |w, _| w.deck == Some(Deck::Settings)
        && w.background_options().intensity == 100));
    assert_eq!(saved(), 100);
    view.update(cx, |w, _| {
        w.settings.path = Some(dir.path().join("missing/prefs"))
    });
    click(cx, "background-intensity");
    assert!(view.read_with(cx, |w, _| w.settings.failure.is_some()
        && w.background_options().intensity == 100));
}

#[gpui::test]
fn desktop_background_grid_places_noise_in_the_third_row_and_column(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(1360.), px(1040.)));
    act(&view, cx, open());
    let stars = cx.debug_bounds("background-stars").unwrap();
    let fireflies = cx.debug_bounds("background-fireflies").unwrap();
    let bokeh = cx.debug_bounds("background-bokeh").unwrap();
    let noise = cx.debug_bounds("background-noise").unwrap();
    assert_eq!(stars.left(), fireflies.left());
    assert_eq!(fireflies.left(), noise.left());
    assert!(stars.bottom() < fireflies.top() && fireflies.bottom() < noise.top());
    assert_eq!(bokeh.top(), noise.top());
    assert!(noise.bottom() < cx.debug_bounds("background-intensity").unwrap().top());
}

#[gpui::test]
fn background_grid_wraps_at_narrow_width_and_presets_are_searchable(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(480.)));
    view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = 19));
    act(&view, cx, open());
    scroll_settings(cx, 360.);
    let dots = cx.debug_bounds("background-dots").unwrap();
    let meteors = cx.debug_bounds("background-meteors").unwrap();
    let stars = cx.debug_bounds("background-stars").unwrap();
    assert!(dots.right() < meteors.left() && dots.top() == meteors.top());
    assert!(dots.left() == stars.left() && stars.top() > dots.bottom());
    assert!(dots.left() >= px(260.) && meteors.right() <= px(720.));
    scroll_settings(cx, 320.);
    let noise = cx.debug_bounds("background-noise").unwrap();
    assert_eq!(noise.left(), dots.left());
    assert_eq!(noise.right(), dots.right());
    click(cx, "background-noise");
    assert_eq!(
        view.read_with(cx, |w, _| w.background_options().kind),
        Kind::Noise
    );
    for lang in 0..locale::LANGUAGES.len() {
        locale::activate(lang, Default::default());
        for kind in Kind::ALL {
            use crate::ui::UiText;
            assert!(Page::General.matches(&kind.label().ui_text().to_lowercase()));
        }
    }
    locale::activate(0, Default::default());
}

#[gpui::test]
fn data_directory_change_requires_confirmation_and_supports_undo(cx: &mut TestAppContext) {
    use crate::store::location::Location;
    use crate::ui::UiText;
    let (view, cx, _) = fixture(cx);
    let base = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let base_path = base.path().canonicalize().unwrap();
    let next = dest.path().canonicalize().unwrap();
    cx.simulate_resize(size(px(900.), px(620.)));
    view.update(cx, |w, _| {
        w.settings.path = Some(base_path.join("preferences.json"));
        w.settings.storage.location = Some(Location::load(&base_path).unwrap());
    });
    act(&view, cx, open());
    for lang in 0..locale::LANGUAGES.len() {
        locale::activate(lang, Default::default());
        assert!(Page::General.matches(&"应用数据目录".ui_text().to_lowercase()));
    }
    locale::activate(0, Default::default());
    scroll_settings(cx, 3200.);
    click(cx, "data-copy");
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        base_path.to_string_lossy()
    );
    assert!(cx.debug_bounds("data-browse").is_some());
    for (button, save) in [("data-cancel", false), ("data-confirm", true)] {
        view.update(cx, |w, cx| {
            w.review_data_directory(next.clone());
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds(button).unwrap().bottom() <= px(620.));
        assert!(cx.debug_bounds("data-new").is_some());
        assert!(Location::load(&base_path).unwrap().pending.is_none());
        click(cx, button);
        assert_eq!(
            Location::load(&base_path).unwrap().pending,
            save.then(|| next.clone())
        );
        view.read_with(cx, |w, _| {
            assert_eq!(w.settings_directory(), Some(base_path.as_path()));
            assert!(w.settings.storage.review.is_none());
        });
    }
    act(&view, cx, Act::Settings(Action::Open(Page::Privacy)));
    act(&view, cx, open());
    scroll_settings(cx, 3200.);
    assert!(cx.debug_bounds("data-pending").is_some());
    let pending_height = cx.debug_bounds("settings-content").unwrap().size.height;
    click(cx, "data-undo");
    assert!(Location::load(&base_path).unwrap().pending.is_none());
    view.read_with(cx, |w, _| {
        let state = &w.settings.storage;
        assert!(state.error.is_none(), "{:?}", state.error);
        assert!(state.location.as_ref().unwrap().pending.is_none());
    });
    assert!(cx.debug_bounds("settings-content").unwrap().size.height < pending_height);
}

#[gpui::test]
fn environment_controlled_data_directory_stays_read_only_at_narrow_width(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(760.), px(490.)));
    view.update(cx, |w, _| {
        let long = std::path::PathBuf::from("应用配置/".repeat(60));
        w.settings.path = Some(long.join("preferences.json"));
        w.settings.storage.location = None;
    });
    act(&view, cx, open());
    scroll_settings(cx, 3200.);
    let panel = cx.debug_bounds("settings-content").unwrap();
    let path = cx.debug_bounds("data-current").unwrap();
    let copy = cx.debug_bounds("data-copy").unwrap();
    assert!(path.left() >= panel.left() && path.right() <= copy.left());
    assert!(copy.right() <= panel.right());
    assert!(cx.debug_bounds("data-open").is_some());
    assert!(cx.debug_bounds("data-browse").is_none());
    assert!(cx.debug_bounds("data-undo").is_none());
}
