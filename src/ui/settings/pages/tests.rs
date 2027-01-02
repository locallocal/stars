//! Exercise the same actions used by the settings controls on GPUI's test platform.
use super::{Action, Page, more};
use crate::{
    ledger::{Limits, Profile},
    remote::Request,
    session::Quota,
    terminal_settings::CursorShape,
    ui::{
        Act, Cmd, Dialog, extensions as market, settings,
        tests::{act, fixture},
    },
};
use gpui::{
    Bounds, ClipboardItem, EntityInputHandler, Modifiers, TestAppContext, VisualTestContext, px,
    size,
};

fn open(page: Page) -> Act {
    Act::Settings(settings::Action::Open(page))
}

#[gpui::test]
fn terminal_preferences_and_program_arguments_leave_the_live_pty_alone(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    act(&view, cx, open(Page::Terminal));
    act(&view, cx, more(Action::Cursor(CursorShape::Block)));
    act(&view, cx, more(Action::CopySelection));
    act(&view, cx, more(Action::ScrollOnInput));
    act(&view, cx, more(Action::Scrollback));
    assert!(view.read_with(cx, |w, _| matches!(
        w.dialog.active,
        Some(Dialog::Field(..))
    )));
    view.update(cx, |w, cx| {
        w.settings_field(Action::Scrollback, "257".into(), cx)
    });
    assert_eq!(
        view.read_with(cx, |w, _| w.settings.prefs.terminal.scrollback_mb),
        10
    );
    act(&view, cx, Act::Dismiss);
    act(&view, cx, more(Action::Scrollback));
    view.update(cx, |w, _| {
        w.dialog.form = Default::default();
        w.dialog.form.insert("32");
    });
    act(&view, cx, Act::Submit);
    assert!(view.read_with(cx, |w, _| {
        let t = &w.settings.prefs.terminal;
        t.cursor == CursorShape::Block
            && t.copy_on_select
            && !t.scroll_on_input
            && t.scrollback_mb == 32
    }));
    act(&view, cx, open(Page::Agents));
    act(&view, cx, more(Action::Expand("claude")));
    act(&view, cx, more(Action::DefaultAgent("claude")));
    act(&view, cx, more(Action::DefaultAgent("shell")));
    assert_eq!(
        view.read_with(cx, |w, _| w.settings.prefs.default_agent.clone()),
        "claude"
    );
    act(&view, cx, more(Action::Arguments("claude")));
    cx.simulate_input(r#"["--model", "two words"]"#);
    act(&view, cx, Act::Submit);
    view.update(cx, |w, cx| {
        assert_eq!(
            w.settings.prefs.terminal.agent_args["claude"],
            ["--model", "two words"]
        );
        w.settings_field(Action::Arguments("claude"), "invalid".into(), cx);
        assert_eq!(
            w.settings.prefs.terminal.agent_args["claude"],
            ["--model", "two words"]
        );
        assert!(matches!(w.dialog.active, Some(Dialog::Field(..))));
    });
    act(&view, cx, Act::Dismiss);
    view.update(cx, |w, cx| {
        w.settings_field(Action::Arguments("claude"), String::new(), cx);
        assert!(!w.settings.prefs.terminal.agent_args.contains_key("claude"));
    });
    assert!(!rx.try_iter().any(|cmd| matches!(
        cmd,
        Cmd::Start(..) | Cmd::Input(..) | Cmd::Deliver(..) | Cmd::Close(..)
    )));
}

#[gpui::test]
fn profile_and_privacy_actions_use_the_selected_ids(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    view.update(cx, |w, _| {
        w.profiles = vec![Profile {
            id: 4,
            label: "Studio".into(),
            short: 100_000,
            long: 1_000_000,
        }];
        w.limits = vec![Limits {
            profile: 4,
            agent: "claude".into(),
            spent: [108_000, 584_600],
            local: [true, false],
            five: Some(Quota {
                used_pct: 108.,
                resets_at: 0,
            }),
            ..Default::default()
        }];
    });
    act(&view, cx, open(Page::Accounts));
    act(&view, cx, Act::Account(4));
    assert!(rx.try_iter().any(|c| matches!(c, Cmd::Profile(4))));
    view.update(cx, |w, _| w.profile = 4);
    act(&view, cx, Act::Modal(Dialog::Budget(4)));
    assert_eq!(
        view.read_with(cx, |w, _| w.dialog.budget.active().text.clone()),
        "100000"
    );
    cx.simulate_keystrokes("tab");
    assert_eq!(
        view.read_with(cx, |w, _| w.dialog.budget.active().text.clone()),
        "1000000"
    );
    act(&view, cx, Act::Dismiss);
    act(&view, cx, open(Page::Privacy));
    assert!(!view.read_with(cx, |w, _| w.settings.pages.show_data_path));
    act(&view, cx, more(Action::NativeLogs));
    assert!(
        rx.try_iter()
            .any(|cmd| matches!(cmd,Cmd::TerminalSettings(p,_) if !p.native_logs))
    );
    act(&view, cx, more(Action::ShowPath));
    assert!(view.read_with(cx, |w, _| w.settings.pages.show_data_path));
    assert!(cx.debug_bounds("remote-power").is_none());
    assert!(cx.debug_bounds("paired-devices").is_none());
}

#[gpui::test]
fn device_revocation_requires_confirmation_for_the_same_id(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    view.update(cx, |w, _| {
        w.remote.devices = vec![(12, "Phone".into()), (15, "Tablet".into())];
    });
    act(&view, cx, open(Page::Remote));
    act(&view, cx, more(Action::ConfirmRevoke(Some(12))));
    act(&view, cx, more(Action::Revoke(15)));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, Cmd::Remote(Request::Revoke(_))))
    );
    act(&view, cx, more(Action::ConfirmRevoke(Some(15))));
    act(&view, cx, more(Action::Revoke(15)));
    act(&view, cx, more(Action::Revoke(15)));
    assert_eq!(
        rx.try_iter()
            .filter(|c| matches!(c, Cmd::Remote(Request::Revoke(15))))
            .count(),
        1
    );
}

#[gpui::test]
fn navigation_hides_local_paths_and_cancels_pending_revoke(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    let folder = tempfile::tempdir().unwrap();
    view.update(cx, |w, _| {
        w.settings.path = Some(folder.path().join("preferences.json"));
        w.remote.devices = vec![(31, "Phone".into())];
        assert_eq!(w.settings_directory(), Some(folder.path()));
    });
    act(&view, cx, open(Page::Privacy));
    act(&view, cx, more(Action::ShowPath));
    act(&view, cx, open(Page::Remote));
    assert!(!view.read_with(cx, |w, _| w.settings.pages.show_data_path));
    act(&view, cx, more(Action::ConfirmRevoke(Some(31))));
    act(&view, cx, open(Page::About));
    act(&view, cx, more(Action::Licenses));
    assert!(view.read_with(cx, |w, _| w.settings.pages.licenses));
    act(&view, cx, open(Page::Remote));
    assert!(view.read_with(cx, |w, _| {
        let state = &w.settings.pages;
        !state.show_data_path && state.pending_revoke.is_none() && !state.licenses
    }));
    act(&view, cx, more(Action::Revoke(31)));
    act(&view, cx, more(Action::ConfirmRevoke(Some(31))));
    view.update(cx, |w, _| w.remote.devices.clear());
    act(&view, cx, more(Action::Revoke(31)));
    assert!(!rx.try_iter().any(|c| matches!(c, Cmd::Remote(_))));
}

#[gpui::test]
fn settings_navigate_to_approval_without_silently_granting_permissions(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    for (w, h) in [(1270., 840.), (760., 490.)] {
        cx.simulate_resize(size(px(w), px(h)));
        for p in [
            Page::Terminal,
            Page::Agents,
            Page::Accounts,
            Page::Remote,
            Page::Privacy,
            Page::About,
            Page::Extensions,
        ] {
            act(&view, cx, open(p));
        }
    }
    let id = "stars.change-dock";
    act(
        &view,
        cx,
        Act::Extensions(market::Action::Open(market::Page::Market)),
    );
    assert!(view.read_with(cx, |w, _| w.showing_extensions()));
    act(
        &view,
        cx,
        Act::Extensions(market::Action::Install(id.into())),
    );
    assert!(view.read_with(cx, |w, _| w.extensions.settings.installed.is_empty()));
    act(&view, cx, Act::Extensions(market::Action::Confirm));
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && w.extensions.settings.enabled(id).is_some()));
    act(
        &view,
        cx,
        Act::Extensions(market::Action::Disable(id.into())),
    );
    act(
        &view,
        cx,
        Act::Extensions(market::Action::Install(id.into())),
    );
    assert!(view.read_with(cx, |w, _| w.showing_extensions()
        && w.extensions.settings.enabled(id).is_none()));
    act(&view, cx, Act::Extensions(market::Action::Confirm));
    assert!(view.read_with(cx, |w, _| w.extensions.settings.enabled(id).is_some()));
    assert!(!rx.try_iter().any(|c| matches!(
        c,
        Cmd::Remote(Request::Start(_)) | Cmd::Start(..) | Cmd::Deliver(..)
    )));
}

fn test_profiles() -> Vec<Profile> {
    vec![
        Profile {
            id: 0,
            label: "默认".into(),
            short: 0,
            long: 0,
        },
        Profile {
            id: 4,
            label: "Studio".into(),
            short: 50000,
            long: 400000,
        },
    ]
}

fn click_account_control(cx: &mut VisualTestContext, id: &'static str) {
    let control = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing control {id}"));
    cx.simulate_click(control.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn account_deletion_requires_an_explicit_confirmation_for_the_same_nondefault_id(
    cx: &mut TestAppContext,
) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1280.), px(900.)));
    view.update(cx, |w, _| {
        w.profiles = test_profiles();
        w.profile = 4;
    });
    act(&view, cx, open(Page::Accounts));
    assert!(cx.debug_bounds("prefs-delete-profile-0").is_none());
    assert!(cx.debug_bounds("prefs-budget-0").is_some());
    for id in [0, 99] {
        act(&view, cx, Act::Modal(Dialog::DeleteProfile(id)));
        assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
        act(&view, cx, Act::DeleteProfile(id));
    }
    click_account_control(cx, "prefs-delete-profile-4");
    assert!(cx.debug_bounds("profile-delete-fallback").is_some());
    act(&view, cx, Act::DeleteProfile(0));
    cx.simulate_keystrokes("enter escape");
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
    assert!(!rx.try_iter().any(|c| matches!(c, Cmd::DeleteProfile(_))));

    click_account_control(cx, "prefs-delete-profile-4");
    click_account_control(cx, "confirm-delete-profile");
    act(&view, cx, Act::DeleteProfile(4));
    assert_eq!(
        rx.try_iter()
            .filter(|c| matches!(c, Cmd::DeleteProfile(4)))
            .count(),
        1
    );
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
    cx.update(|win, app| {
        view.update(app, |w, cx| {
            w.update(
                crate::ui::Update::Profiles(vec![test_profiles().remove(0)], 0),
                win,
                cx,
            );
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |w, _| w.profile == 0
        && w.profiles.iter().all(|p| p.id != 4)));
    act(&view, cx, Act::Modal(Dialog::DeleteProfile(4)));
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));
    click_account_control(cx, "prefs-add-profile");
    cx.simulate_input("new-account");
    cx.simulate_keystrokes("enter");
    assert!(
        rx.try_iter()
            .any(|c| matches!(c,Cmd::AddProfile(s) if s == "new-account"))
    );
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()
        && w.deck == Some(crate::ui::Deck::Settings)));
}

#[gpui::test]
fn budget_windows_edit_validate_and_save_independently(cx: &mut TestAppContext) {
    let (view, cx, rx) = fixture(cx);
    cx.simulate_resize(size(px(1000.), px(650.)));
    view.update(cx, |w, _| w.profiles = test_profiles());
    act(&view, cx, open(Page::Accounts));
    click_account_control(cx, "prefs-budget-4");
    let caret = |cx: &mut VisualTestContext, id: &'static str| {
        let field = cx.debug_bounds(id).unwrap();
        let caret = cx.update(|win, app| {
            view.update(app, |w, cx| {
                w.bounds_for_range(0..0, Bounds::default(), win, cx)
                    .unwrap()
            })
        });
        assert!(field.contains(&caret.center()), "{id}");
    };
    caret(cx, "budget-five-hours");
    cx.write_to_clipboard(ClipboardItem::new_string("50000 400000".into()));
    cx.simulate_keystrokes("secondary-v enter");
    assert!(cx.debug_bounds("budget-five-hours-error").is_some());
    assert!(cx.debug_bounds("budget-seven-days-error").is_none());
    cx.simulate_input("0");
    assert_eq!(
        view.read_with(cx, |w, _| w.dialog.budget.active().text.clone()),
        "0"
    );
    cx.simulate_keystrokes("tab");
    caret(cx, "budget-seven-days");
    assert_eq!(
        view.read_with(cx, |w, _| w.dialog.budget.active().text.clone()),
        "400000"
    );
    for invalid in ["-1", "1.5", "1000000000001", "3\n4", ""] {
        cx.simulate_keystrokes("secondary-a backspace");
        if !invalid.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(invalid.into()));
            cx.simulate_keystrokes("secondary-v");
        }
        cx.simulate_keystrokes("enter");
        assert!(
            cx.debug_bounds("budget-seven-days-error").is_some(),
            "{invalid:?}"
        );
        caret(cx, "budget-seven-days");
        assert_eq!(
            view.read_with(cx, |w, _| w.dialog.budget.active().text.clone()),
            invalid.replace('\n', " ")
        );
        assert!(!rx.try_iter().any(|c| matches!(c, Cmd::Budget(..))));
    }
    cx.simulate_input("1000000000000");
    cx.simulate_keystrokes("shift-tab");
    caret(cx, "budget-five-hours");
    assert_eq!(
        view.read_with(cx, |w, _| w.dialog.budget.active().text.clone()),
        "0"
    );
    click_account_control(cx, "budget-seven-days");
    caret(cx, "budget-seven-days");
    click_account_control(cx, "save-cap");
    assert!(
        rx.try_iter()
            .any(|c| matches!(c, Cmd::Budget(4, 0, 1_000_000_000_000)))
    );
    assert!(view.read_with(cx, |w, _| w.dialog.active.is_none()));

    click_account_control(cx, "prefs-budget-0");
    cx.simulate_input("1200");
    cx.simulate_keystrokes("enter");
    assert!(rx.try_iter().any(|c| matches!(c, Cmd::Budget(0, 1200, 0))));
}

#[gpui::test]
fn account_controls_fit_narrow_settings_in_all_languages(cx: &mut TestAppContext) {
    use crate::extensions::locale;
    let (view, cx, _) = fixture(cx);
    cx.simulate_resize(size(px(720.), px(900.)));
    view.update(cx, |w, cx| {
        w.profiles = test_profiles();
        w.profiles[1].label = "很长的工作账号".repeat(3);
        w.change_prefs(cx, |p| p.ui_size = crate::ui::typography::MAX_SIZE);
    });
    for (lang, item) in locale::LANGUAGES.iter().enumerate() {
        locale::activate(lang, Default::default());
        act(&view, cx, open(Page::Accounts));
        let body = cx.debug_bounds("settings-content").unwrap();
        for key in [
            "prefs-add-profile",
            "prefs-budget-0",
            "prefs-budget-4",
            "prefs-choose-profile-4",
            "prefs-delete-profile-4",
        ] {
            let bounds = cx
                .debug_bounds(key)
                .unwrap_or_else(|| panic!("{} {key}", item.code));
            assert!(
                bounds.left() >= body.left() && bounds.right() <= body.right(),
                "{} {key} {bounds:?} outside {body:?}",
                item.code
            );
        }
        let edit = cx.debug_bounds("prefs-budget-4").unwrap();
        let delete = cx.debug_bounds("prefs-delete-profile-4").unwrap();
        assert!(edit.right() < delete.left() || edit.bottom() < delete.top());
        click_account_control(cx, "prefs-budget-4");
        let five = cx.debug_bounds("budget-five-hours").unwrap();
        let seven = cx.debug_bounds("budget-seven-days").unwrap();
        let save = cx.debug_bounds("save-cap").unwrap();
        assert!(five.bottom() < seven.top() && seven.bottom() < save.top());
        assert_eq!(five.size, seven.size);
        act(&view, cx, Act::Dismiss);
    }
    locale::activate(0, Default::default());
}
