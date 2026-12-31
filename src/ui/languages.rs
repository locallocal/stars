//! Built-in languages and enabled language packs in General settings.
use super::*;
use crate::extensions::{
    Settings,
    locale::{self, LANGUAGES},
};

// Picker IDs below SYSTEM are built-in language indices. IDs above it
// address enabled language packs in stable key order, never persisted as IDs.
pub(super) const SYSTEM: usize = LANGUAGES.len();
const PACKS: usize = SYSTEM + 1;

pub(super) fn current(settings: &Settings) -> (String, usize) {
    if let Some(id) = &settings.custom_language
        && let Some((i, pack)) = settings
            .language_packs()
            .enumerate()
            .find(|(_, p)| p.id == *id)
    {
        return (pack.name.clone(), PACKS + i);
    }
    if settings.follow_system_language {
        let actual = LANGUAGES[locale::active_index()].native;
        return (format!("{} · {actual}", "跟随系统".ui_text()), SYSTEM);
    }
    (
        LANGUAGES[settings.language].native.to_owned(),
        settings.language,
    )
}

pub(super) fn options(settings: &Settings, query: &str) -> Vec<(usize, String)> {
    let mut items = Vec::new();
    let system = "跟随系统".ui_text();
    if ["跟随系统", "system", system.as_str()]
        .iter()
        .any(|s| s.to_lowercase().contains(query))
    {
        items.push((SYSTEM, system.to_string()));
    }
    for (i, language) in LANGUAGES.iter().enumerate() {
        if language.matches(query) {
            items.push((i, language.native.to_owned()));
        }
    }
    for (i, package) in settings.language_packs().enumerate() {
        if package.name.to_lowercase().contains(query) || package.id.to_lowercase().contains(query)
        {
            items.push((PACKS + i, package.name.clone()));
        }
    }
    items
}

pub(super) fn select(settings: &mut Settings, index: usize) {
    match index {
        SYSTEM => settings.choose_language(None),
        i if i < SYSTEM => settings.choose_language(Some(i)),
        _ => {
            let id = settings
                .language_packs()
                .nth(index - PACKS)
                .map(|p| p.id.clone());
            if let Some(id) = id {
                settings.custom_language = Some(id);
            }
        }
    }
}

pub(super) fn subtitle(item: &locale::Language) -> Option<SharedString> {
    let local = item.name_key.ui_text();
    (local.as_str() != item.native).then_some(local)
}

pub(super) fn option_label(id: usize, text: String, selected: bool) -> Div {
    row()
        .min_w_0()
        .flex_1()
        .gap(px(10.))
        .child(label(text, if selected { GOLD } else { MAIN }, Role::Emphasis).truncate())
        .when_some(LANGUAGES.get(id), |d, item| {
            d.when_some(subtitle(item), |d, local| {
                d.child(label(local, SUB, Role::Hint).min_w_0().truncate())
            })
            .child(grow())
            .child(label(item.code, SUB, Role::Key).flex_shrink_0())
        })
}

pub(super) fn mark(index: usize, height: f32) -> Div {
    let tile = row()
        .justify_center()
        .flex_none()
        .w(px(height * 1.5))
        .h(px(height));
    let Some(language) = LANGUAGES.get(index) else {
        return tile.child(icon(
            if index == SYSTEM {
                "globe"
            } else {
                "extensions"
            },
            SUB,
            height + 2.,
        ));
    };
    // img preserves the colours and needs no country-flag font on Windows.
    tile.child(
        img(ImageSource::Resource(Resource::Embedded(
            language.flag.into(),
        )))
        .size_full()
        .rounded(px(height * 0.15))
        .object_fit(ObjectFit::Contain),
    )
}
