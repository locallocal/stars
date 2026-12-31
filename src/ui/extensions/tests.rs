use super::{Action, Page};
use crate::{
    extensions::{locale, themes},
    ui::{
        Act, Cmd, Deck, UiText,
        tests::{act, fixture},
    },
};
use gpui::{TestAppContext, px, size};

#[gpui::test]
fn switch_theme_language_and_keep_session_live(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    for (w, h) in [(1380., 830.), (760., 490.)] {
        cx.simulate_resize(size(px(w), px(h)));
        act(&view, cx, Act::Deck(Some(Deck::Extensions)));
        for page in [Page::Market, Page::Installed, Page::Themes, Page::Languages] {
            act(&view, cx, Act::Extensions(Action::Page(page)));
        }
    }
    for i in 0..locale::LANGUAGES.len() {
        act(&view, cx, Act::Extensions(Action::Language(i)));
        assert_eq!(view.read_with(cx, |w, _| w.extensions.settings.language), i);
    }
    assert_eq!(
        locale::translate("新建会话").as_deref(),
        Some("Neue Sitzung")
    );
    assert_eq!("新建会话".ui_text().as_str(), "Neue Sitzung");
    assert_eq!("新建会话".to_owned().ui_text().as_str(), "新建会话");
    assert!(view.read_with(cx, |w, _| {
        w.results().iter().any(|(t, _)| t == "Neue Sitzung")
    }));
    act(&view, cx, Act::Extensions(Action::Page(Page::Themes)));
    act(&view, cx, Act::Extensions(Action::Theme(8)));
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
    act(&view, cx, Act::Deck(Some(Deck::Extensions)));
    let id = "stars.change-dock";
    let mut run = |a| act(&view, cx, Act::Extensions(a));
    run(Action::Page(Page::Market));
    run(Action::Install(id.into()));
    run(Action::Cancel);
    assert!(view.read_with(cx, |w, _| w.extensions.settings.installed.is_empty()));
    act(&view, cx, Act::Extensions(Action::Install(id.into())));
    act(&view, cx, Act::Extensions(Action::Confirm));
    act(&view, cx, Act::Tab(crate::ui::InspectorTab::Diff));
    act(&view, cx, Act::Extensions(Action::Use(id.into())));
    assert!(view.read_with(cx, |w, _| w.inspector.tab
        == crate::ui::InspectorTab::Extension
        && w.deck.is_none()
        && w.extensions.active_panel.as_deref() == Some(id)));
    act(&view, cx, Act::Deck(Some(Deck::Extensions)));
    act(&view, cx, Act::ToggleDrawer);
    act(&view, cx, Act::Extensions(Action::Disable(id.into())));
    assert!(
        view.read_with(cx, |w, _| w.inspector.tab == crate::ui::InspectorTab::Diff
            && w.layout.drawer == Some(false)
            && w.extensions.settings.enabled(id).is_none())
    );
    act(&view, cx, Act::Extensions(Action::Remove(id.into())));
    act(&view, cx, Act::Extensions(Action::Confirm));
    assert!(view.read_with(cx, |w, _| w.extensions.settings.installed.is_empty()));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Input(..) | Cmd::Deliver(..)))
    );
}

#[gpui::test]
fn localized_decks_and_launcher_on_narrow_windows(cx: &mut TestAppContext) {
    use crate::ui::{Dialog, Role};
    let (view, cx, rx) = fixture(cx);
    for (width, height, lang, ui_size) in [
        (1280., 820., 2, 13),
        (770., 490., 5, 19),
        (760., 490., 3, 11),
        (720., 480., 0, 19),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        view.update(cx, |w, cx| w.change_prefs(cx, |p| p.ui_size = ui_size));
        assert_eq!(Role::Body.size(), px(f32::from(ui_size)));
        act(&view, cx, Act::Extensions(Action::Language(lang)));
        act(&view, cx, Act::Extensions(Action::Theme(8)));
        for deck in [
            Deck::Runs,
            Deck::Race,
            Deck::Bots,
            Deck::Issues,
            Deck::Remote,
            Deck::Hosts,
            Deck::Extensions,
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
