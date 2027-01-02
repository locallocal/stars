use super::{Action, Approval, Page};
use crate::{
    extensions::{locale, themes},
    ui::{
        Act, Cmd, Deck, Dialog, UiText, settings,
        tests::{act, fixture},
    },
};
use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("missing {name}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn switch_theme_language_and_keep_session_live(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1380.), px(830.)));
    act(&view, cx, settings::open());
    for i in 0..locale::LANGUAGES.len() {
        click(cx, "select-language");
        act(&view, cx, Act::Settings(settings::Action::Select(i)));
        assert_eq!(view.read_with(cx, |w, _| w.extensions.settings.language), i);
    }
    assert_eq!(
        locale::translate("新建会话").as_deref(),
        Some("Neue Sitzung")
    );
    assert_eq!("新建会话".ui_text().as_str(), "Neue Sitzung");
    assert_eq!("新建会话".to_owned().ui_text().as_str(), "新建会话");
    assert!(view.read_with(cx, |w, _| {
        w.results()
            .iter()
            .any(|(t, _)| t == "Neue temporäre Sitzung")
    }));
    act(&view, cx, Act::Settings(settings::Action::Mode(Some(true))));
    assert_eq!(themes::color(themes::CANVAS), 0xf4f6fa);
    assert!(view.read_with(cx, |w, _| {
        w.library
            .active()
            .is_some_and(|s| s.id == 7 && s.pid == Some(123))
    }));
    assert!(!rx.try_iter().any(|c| matches!(
        c,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Close(..) | Cmd::Start(..)
    )));
}

#[gpui::test]
fn consent_panel_disable_and_remove(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1440.), px(900.)));
    let id = "stars.change-dock";
    act(&view, cx, Act::Tab(crate::ui::InspectorTab::Diff));
    act(&view, cx, settings::open());
    click(cx, "settings-extensions");
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && w.extensions.page == Page::Installed));
    click(cx, "ext-open-market");
    click(cx, "ext-search");
    cx.simulate_input("Timeline");
    cx.run_until_parked();
    let filtered = cx.debug_bounds("ext-package-stars.history").unwrap();
    assert!(filtered.top() < px(240.));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    });
    cx.simulate_input("dock");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |w, _| w.extensions.query.text.clone()),
        "dock"
    );
    assert_eq!(
        view.read_with(cx, |w, _| w.extensions.filtered_packages().len()),
        1
    );
    click(cx, "ext-install-stars.change-dock");
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("ext-approval").is_some());
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && w.extensions.settings.installed.is_empty()));
    click(cx, "ext-install-stars.change-dock");
    click(cx, "ext-approve");
    click(cx, "ext-permissions-stars.change-dock");
    assert!(view.read_with(cx, |w, _| matches!(
        w.extensions.approval,
        Some(Approval::Permissions(_))
    )));
    click(cx, "ext-cancel");
    click(cx, "ext-use-stars.change-dock");
    assert!(view.read_with(cx, |w, _| w.inspector.tab
        == crate::ui::InspectorTab::Extension
        && w.deck.is_none()
        && w.extensions.active_panel.as_deref() == Some(id)));
    click(cx, "manage-extension");
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && w.extensions.page == Page::Installed));
    act(&view, cx, Act::ToggleDrawer);
    click(cx, "ext-toggle-stars.change-dock");
    assert!(
        view.read_with(cx, |w, _| w.inspector.tab == crate::ui::InspectorTab::Diff
            && w.layout.drawer == Some(false)
            && w.extensions.settings.enabled(id).is_none())
    );
    click(cx, "ext-remove-stars.change-dock");
    click(cx, "ext-approve");
    assert!(view.read_with(cx, |w, _| w.extensions.settings.installed.is_empty()));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn localized_decks_and_launcher_on_narrow_windows(cx: &mut TestAppContext) {
    use crate::ui::Role;
    let (view, cx, rx) = fixture(cx);
    for (width, height, lang, ui_size) in [
        (1280., 820., 2, 13),
        (770., 490., 5, 19),
        (720., 480., 1, 19),
        (720., 480., 4, 17),
        (760., 490., 3, 11),
        (720., 480., 0, 19),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = ui_size));
        assert_eq!(Role::Body.size(), px(f32::from(ui_size)));
        view.update(cx, |w, cx| {
            w.extensions.settings.choose_language(Some(lang));
            w.extensions.settings.choose_theme(8);
            w.apply_appearance(cx);
        });
        act(&view, cx, Act::Extensions(Action::Open(Page::Installed)));
        click(cx, "ext-market");
        for id in [
            "ext-search",
            "ext-market",
            "ext-installed",
            "ext-import",
            "ext-path",
            "ext-install-stars.change-dock",
        ] {
            let b = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id}"));
            assert!(
                b.left() >= px(0.) && b.right() <= px(width) && b.bottom() <= px(height),
                "{width} {id} {b:?}"
            );
        }
        click(cx, "ext-install-stars.change-dock");
        assert!(cx.debug_bounds("ext-approve").unwrap().bottom() <= px(height));
        click(cx, "ext-cancel");
        act(
            &view,
            cx,
            Act::Settings(settings::Action::Open(settings::Page::Remote)),
        );
        let toggle = cx.debug_bounds("remote-power").unwrap();
        assert!(toggle.is_contained_within(&cx.debug_bounds("settings-header").unwrap()));
        for deck in [
            Deck::Runs,
            Deck::Race,
            Deck::Bots,
            Deck::Issues,
            Deck::Hosts,
        ] {
            act(&view, cx, Act::Deck(Some(deck)));
        }
        act(&view, cx, Act::Deck(None));
        act(&view, cx, Act::Modal(Dialog::Jump));
        act(&view, cx, Act::Dismiss);
    }
    assert!(!rx.try_iter().any(|c| matches!(
        c,
        Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Close(..) | Cmd::Start(..)
    )));
}

#[gpui::test]
fn import_and_update_require_review_of_the_exact_manifest(cx: &mut TestAppContext) {
    let (view, cx, _) = fixture(cx);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("community.json");
    let mut package = crate::extensions::catalog().remove(0);
    let id = "community.example";
    package.id = id.to_string();
    std::fs::write(&file, serde_json::to_vec(&package).unwrap()).unwrap();
    cx.simulate_resize(size(px(1200.), px(800.)));
    act(&view, cx, Act::Extensions(Action::Open(Page::Installed)));
    click(cx, "ext-path");
    cx.simulate_input(file.to_str().unwrap());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |w, _| {
        assert!(w.showing_extensions(), "{:?}", w.error);
        assert_eq!(w.extensions.page, Page::Market, "{:?}", w.error);
        assert_eq!(w.extensions.catalog[0], package);
        assert!(w.extensions.settings.installed.is_empty());
    });
    click(cx, "ext-install-community.example");
    click(cx, "ext-approve");
    click(cx, "ext-toggle-community.example");
    view.update(cx, |w, _| w.extensions.catalog[0].version = "2.0.0".into());
    click(cx, "ext-toggle-community.example");
    click(cx, "ext-approve");
    assert!(view.read_with(cx, |w, _| w.extensions.settings.enabled(id)
        == Some(&package)));
    click(cx, "ext-market");
    click(cx, "ext-install-community.example");
    view.update(cx, |w, _| w.extensions.catalog[0].version = "3.0.0".into());
    click(cx, "ext-approve");
    assert!(view.read_with(cx, |w, _| w.error.is_some()
        && w.extensions.settings.enabled(id) == Some(&package)));
    click(cx, "ext-install-community.example");
    click(cx, "ext-approve");
    assert!(view.read_with(
        cx,
        |w, _| w.extensions.settings.enabled(id).unwrap().version == "3.0.0"
    ));
}

#[cfg(unix)]
#[gpui::test]
fn tool_jump_requires_separate_confirmation_and_keeps_settings_open(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    view.update(cx, |w, _| {
        std::sync::Arc::make_mut(w.project.as_mut().unwrap()).root =
            dir.path().canonicalize().unwrap();
    });
    cx.simulate_resize(size(px(1230.), px(790.)));
    act(&view, cx, Act::Extensions(Action::Open(Page::Market)));
    act(
        &view,
        cx,
        Act::Extensions(Action::Install("stars.history".into())),
    );
    click(cx, "ext-approve");
    assert!(view.read_with(cx, |w, _| w.extensions.approval.is_none()
        && !w.extensions.working));
    cx.simulate_keystrokes("escape");
    act(&view, cx, Act::Modal(Dialog::Jump));
    cx.simulate_input("Git Timeline");
    cx.simulate_keystrokes("enter");
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && matches!(w.extensions.approval, Some(Approval::Run(..)))
        && !w.extensions.working));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && w.extensions.approval.is_none()
        && !w.extensions.working
        && w.library.current == Some(7)));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn sidebar_search_and_local_filter_have_independent_focus(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1060.), px(690.)));
    act(&view, cx, Act::Extensions(Action::Open(Page::Market)));
    click(cx, "ext-search");
    cx.simulate_input("检视面板");
    cx.run_until_parked();
    click(cx, "sidebar-search");
    cx.simulate_input("字体");
    assert!(view.read_with(cx, |w, _| !w.showing_extensions()
        && !w.extensions.searching));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && w.extensions.query.text == "检视面板"));
    click(cx, "ext-clear");
    cx.simulate_input("no-such-extension");
    cx.run_until_parked();
    click(cx, "ext-clear-filter");
    assert!(view.read_with(cx, |w, _| w.extensions.query.text.is_empty()
        && w.extensions.searching));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| !w.extensions.searching && w.showing_extensions()));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |w, _| w.on_workspace() && w.library.current == Some(7)));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}
