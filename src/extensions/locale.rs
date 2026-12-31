//! Only translatable UI strings are looked up. Terminal text, drafts, file
//! names, diffs and user messages are never supplied as language-pack keys.
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};
pub const LANGUAGES: [(&str, &str); 6] = [
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("de", "Deutsch"),
];
pub fn index(language: &str) -> Option<usize> {
    LANGUAGES.iter().position(|&(code, _)| code == language)
}
pub fn customizable(source: &str) -> bool {
    // A community translation cannot change permission, approval, command
    // or destructive-action wording. Those always use the built-in locale.
    matches!(
        source,
        "项目"
            | "会话"
            | "观星台"
            | "主题"
            | "语言"
            | "Files"
            | "Diff"
            | "Prompts"
            | "Browser"
            | "星阵编排"
            | "竞速"
            | "星使"
            | "任务"
            | "插件市场"
            | "已安装"
            | "概览"
            | "文件与变更"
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
            | "工作树"
            | "运行记录"
            | "默认"
    )
}
type Table = HashMap<&'static str, [&'static str; 6]>;
static DICTIONARY: LazyLock<Table> = LazyLock::new(|| {
    let mut table = Table::new();
    for row in include_str!("../../assets/extensions/locales.tsv")
        .lines()
        .filter(|s| !s.is_empty())
    {
        let columns: Vec<_> = row.split('\t').collect();
        if let Ok(record) = <[&str; 6]>::try_from(columns) {
            table.insert(record[0], record);
        }
    }
    table
});
#[derive(Default)]
struct Locale {
    language: usize,
    custom: BTreeMap<String, String>,
}
thread_local! { static CURRENT: RefCell<Locale>=RefCell::new(Locale::default()); }
pub fn activate(language: usize, custom: BTreeMap<String, String>) {
    CURRENT.with(|state| *state.borrow_mut() = Locale { language, custom });
}
pub fn translate(source: &str) -> Option<String> {
    CURRENT.with(|state| {
        let current = state.borrow();
        if let Some(text) = current.custom.get(source) {
            return Some(text.clone());
        }
        if current.language == 0 {
            return None;
        }
        let row = DICTIONARY.get(source)?;
        Some(row[current.language].into())
    })
}
