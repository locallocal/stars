//! Built-in language metadata and artwork shared by the desktop and companion.
pub struct Language {
    pub code: &'static str,
    pub native: &'static str,
    pub name_key: &'static str,
    pub flag: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! language {
    ($code:literal, $native:literal, $key:literal, $flag:literal) => {
        Language {
            code: $code,
            native: $native,
            name_key: $key,
            flag: concat!("flags/", $flag, ".svg"),
            bytes: include_bytes!(concat!("../mobile/web/flags/", $flag, ".svg")),
        }
    };
}

// Desktop translation columns and the preview helper share this order.
pub const LANGUAGES: &[Language] = &[
    language!("zh-CN", "简体中文", "简体中文", "cn"),
    language!("fr", "Français", "法语", "fr"),
    language!("en", "English", "英语", "us"),
    language!("ja", "日本語", "日语", "jp"),
    language!("ko", "한국어", "韩语", "kr"),
    language!("de", "Deutsch", "德语", "de"),
];

pub fn flag(path: &str) -> Option<&'static [u8]> {
    LANGUAGES
        .iter()
        .find(|lang| lang.flag == path)
        .map(|lang| lang.bytes)
}
