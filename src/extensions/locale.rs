//! Only translatable UI strings are looked up. Terminal text, drafts, file
//! names, diffs and user messages are never supplied as language-pack keys.
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    fmt::{Display, Write},
    sync::LazyLock,
};

pub use crate::languages::{LANGUAGES, Language};

impl Language {
    // Accept both the target language's endonym and its name in any UI language.
    pub fn matches(&self, lower: &str) -> bool {
        self.code.to_lowercase().contains(lower)
            || self.native.to_lowercase().contains(lower)
            || (self.code == "fr" && "francais".contains(lower))
            || DICTIONARY
                .get(self.name_key)
                .is_some_and(|row| row.iter().any(|name| name.to_lowercase().contains(lower)))
    }
}

pub fn index(language: &str) -> Option<usize> {
    LANGUAGES.iter().position(|entry| entry.code == language)
}

// Store a stable tag, never the position of a language in the picker.
pub(super) mod preference {
    use super::{LANGUAGES, index};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(language: &usize, serializer: S) -> Result<S::Ok, S::Error> {
        let item = LANGUAGES
            .get(*language)
            .ok_or_else(|| serde::ser::Error::custom("invalid language"))?;
        serializer.serialize_str(item.code)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Code(String),
            Position(usize),
        }
        let tag = match Stored::deserialize(deserializer)? {
            Stored::Code(code) => {
                return index(&code).ok_or_else(|| serde::de::Error::custom("invalid language"));
            }
            // The retired slot at position 1 must not turn into French.
            Stored::Position(0 | 1) => "zh-CN",
            Stored::Position(2) => "en",
            Stored::Position(3) => "ja",
            Stored::Position(4) => "ko",
            Stored::Position(5) => "de",
            Stored::Position(_) => return Err(serde::de::Error::custom("invalid language")),
        };
        Ok(index(tag).unwrap_or_default())
    }
}

fn preferred_language(tag: &str) -> Option<usize> {
    let primary = tag.split(['.', '@', '-', '_']).next()?.to_ascii_lowercase();
    index(if primary == "zh" { "zh-CN" } else { &primary })
}

pub fn system_language() -> usize {
    sys_locale::get_locales()
        .find_map(|tag| preferred_language(&tag))
        .unwrap_or_else(|| index("en").expect("English is bundled"))
}

// Installed language packs keep their original manifest and digest.
// Resolve navigation overrides only when building the in-memory locale.
const RENAMED_LABELS: &[(&str, &str)] = &[
    ("观星台", "用量与监控"),
    ("星使", "任务助手"),
    ("Files", "文件"),
    ("Diff", "变更"),
    ("Prompts", "提示词历史"),
    ("Browser", "浏览器"),
    ("运行记录", "执行记录"),
];

pub fn customizable(source: &str) -> bool {
    // A community translation cannot change permission, approval, command
    // or destructive-action wording. Those always use the built-in locale.
    matches!(
        source,
        "项目"
            | "会话"
            | "主题"
            | "语言"
            | "插件市场"
            | "已安装"
            | "概览"
            | "工具适配器"
            | "检视面板"
            | "终端"
            | "输入"
            | "输出"
            | "费用"
            | "消息"
            | "预览"
            | "历史对话"
            | "本地设备"
            | "活跃会话"
            | "工作区"
            | "缓存读"
            | "缓存写"
            | "日历"
            | "账号与配额"
            | "名称"
            | "进度"
            | "默认"
    ) || RENAMED_LABELS
        .iter()
        .any(|&(old, new)| source == old || source == new)
}
type Text = Cow<'static, str>;
type Table = HashMap<Text, [Text; LANGUAGES.len()]>;
static DICTIONARY: LazyLock<Table> = LazyLock::new(|| {
    include_str!("../../assets/extensions/locales.tsv")
        .lines()
        .chain(include_str!("../../assets/extensions/workspaces.tsv").lines())
        .chain(include_str!("../../assets/extensions/home.tsv").lines())
        .chain(include_str!("../../assets/extensions/launch-environment.tsv").lines())
        .chain(include_str!("../../assets/extensions/kanban.tsv").lines())
        .chain(include_str!("../../assets/extensions/project-chat.tsv").lines())
        .chain(include_str!("../../assets/extensions/project-details.tsv").lines())
        .chain(include_str!("../../assets/extensions/bot-runtime-model.tsv").lines())
        .chain(include_str!("../../assets/extensions/assistants.tsv").lines())
        .chain(include_str!("../../assets/extensions/environments.tsv").lines())
        .filter(|row| !row.is_empty())
        .map(|row| {
            let columns: [&str; LANGUAGES.len()] = row
                .split('\t')
                .collect::<Vec<_>>()
                .try_into()
                .expect("one translation per built-in language");
            let values = columns.map(|value| {
                if value.contains("\\n") {
                    Cow::Owned(value.replace("\\n", "\n"))
                } else {
                    Cow::Borrowed(value)
                }
            });
            (values[0].clone(), values)
        })
        .collect()
});

#[derive(Default)]
struct Locale {
    language: usize,
    custom: BTreeMap<String, String>,
}
thread_local! { static CURRENT: RefCell<Locale>=RefCell::new(Locale::default()); }

pub fn activate(language: usize, mut custom: BTreeMap<String, String>) {
    if !custom.is_empty() {
        for &(old, new) in RENAMED_LABELS {
            if let Some(value) = custom.remove(old) {
                custom.entry(new.to_owned()).or_insert(value);
            }
        }
    }
    CURRENT.replace(Locale { language, custom });
}

pub fn active_index() -> usize {
    CURRENT.with_borrow(|state| state.language)
}

pub fn translate(source: &str) -> Option<String> {
    CURRENT.with_borrow(|current| {
        if let Some(text) = current.custom.get(source) {
            return Some(text.clone());
        }
        if current.language == 0 {
            return None;
        }
        Some(DICTIONARY.get(source)?.get(current.language)?.to_string())
    })
}

pub fn english(source: &'static str) -> Option<&'static str> {
    Some(DICTIONARY.get(source)?.get(index("en")?)?.as_ref())
}

/// The engine supplies fixed diagnostics, optionally followed by an opaque
/// path or tool error. Never let custom navigation labels rewrite errors.
pub fn diagnostic(text: &str) -> String {
    let language = active_index();
    if language != 0 {
        if !text.contains('{')
            && let Some(label) = DICTIONARY.get(text).and_then(|row| row.get(language))
        {
            return label.to_string();
        }
        let key = text.split_once(": ").map_or(text, |(key, _)| key);
        let key = key.split_once(" · ").map_or(key, |(key, _)| key);
        if key.len() < text.len()
            && !key.contains('{')
            && let Some(label) = DICTIONARY.get(key).and_then(|row| row.get(language))
        {
            return format!("{label}{}", &text[key.len()..]);
        }
    }
    text.to_owned()
}

/// Only format trusted built-in templates. Insertions are opaque: a path,
/// command or draft containing a literal "{1}" cannot become another slot.
pub fn message(source: &'static str, arguments: &[&dyn Display]) -> String {
    let mut text = DICTIONARY
        .get(source)
        .and_then(|row| row.get(active_index()))
        .map_or(source, |s| s.as_ref());
    let mut output = String::with_capacity(text.len());
    while let Some((prefix, rest)) = text.split_once('{') {
        let Some((slot, suffix)) = rest.split_once('}') else {
            break;
        };
        let Some(argument) = slot.parse::<usize>().ok().and_then(|i| arguments.get(i)) else {
            break;
        };
        output.push_str(prefix);
        write!(output, "{argument}").expect("writing to a String cannot fail");
        text = suffix;
    }
    output.push_str(text);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_overrides_survive_renaming_and_never_override_diagnostics() {
        for &(old, new) in RENAMED_LABELS {
            assert!(customizable(old) && customizable(new));
            assert!(DICTIONARY.contains_key(new), "{new}");
        }
        assert!(!customizable("人工审批"));
        activate(
            index("en").unwrap(),
            BTreeMap::from([
                ("星使".into(), "My bots".into()),
                ("Diff".into(), "Old".into()),
                ("变更".into(), "Overrides".into()),
            ]),
        );
        assert_eq!(translate("任务助手").as_deref(), Some("My bots"));
        assert_eq!(translate("变更").as_deref(), Some("Overrides"));
        assert_eq!(diagnostic("变更 · 任务助手/{0}"), "Diff · 任务助手/{0}");
        assert_eq!(diagnostic("Git: 找不到编排"), "Git: 找不到编排");
        activate(0, Default::default());
    }

    #[test]
    fn system_language_handles_regions_scripts_and_unknown_tags() {
        for (tag, code) in [
            ("fr_FR.UTF-8", "fr"),
            ("fr-CA", "fr"),
            ("de-DE", "de"),
            ("zh", "zh-CN"),
            ("zh-Hans-HK", "zh-CN"),
            ("zh-SG", "zh-CN"),
            ("ja-JP", "ja"),
            ("ko_KR", "ko"),
            ("de-AT", "de"),
            ("en-GB", "en"),
        ] {
            assert_eq!(preferred_language(tag), index(code), "{tag}");
        }
        assert_eq!(preferred_language("it-IT"), None);
        assert_eq!(preferred_language("C"), None);
        assert_eq!(index("en-CA"), None); // Extension manifests must use canonical codes.
    }

    #[test]
    fn templates_reorder_values_and_never_interpret_inserted_data() {
        activate(index("en").unwrap(), Default::default());
        assert_eq!(message("{0}年{1}月{2}日", &[&2026, &12, &31]), "12/31/2026");
        assert_eq!(message("打开 {0}", &[&"项目/{0}/{1}"]), "Open 项目/{0}/{1}");
        activate(0, Default::default());
    }
}
