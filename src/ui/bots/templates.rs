//! Built-in roles. A rule is a suggestion only, never a new schedule.
#[derive(Clone, Copy)]
pub(super) struct Template {
    pub(super) name: &'static str,
    pub(super) handle: &'static str,
    pub(super) summary: &'static str,
    pub(super) soul: &'static str,
    pub(super) goal: &'static str,
    pub(super) icon: &'static str,
    pub(super) rule: &'static str,
}

pub(super) const TEMPLATES: [Template; 8] = [
    Template {
        name: "代码审查",
        handle: "Reviewer",
        summary: "按严重程度列出回归风险",
        soul: "你是代码审查员。只读检查项目中的变更及其调用方，不修改文件或发布评论。按严重程度列出可验证的问题，注明文件、行号、触发条件和用户影响。区分已确认的缺陷与待验证的风险。",
        goal: "只读审查指定 PR 的差异。未指定 PR 时检查本地未提交的变更。列出回归风险和建议补充的测试，缺少差异时说明原因。",
        icon: "review",
        rule: "event:github.pr",
    },
    Template {
        name: "每日总结",
        handle: "Daily",
        summary: "按模块汇总昨日提交",
        soul: "你负责项目日报。只读查看本地 Git 历史，按模块归纳功能、修复和待办，附上对应的短提交哈希。标明统计日期和分支，不推断未记录的进度，也不发送消息。",
        goal: "按本地时区只读汇总当前分支昨天的提交，列出主要变化、影响范围和待跟进事项。没有提交时直接说明。",
        icon: "sun",
        rule: "0 9 * * *",
    },
    Template {
        name: "CI 分析",
        handle: "CIAnalyst",
        summary: "定位首个失败步骤和原因",
        soul: "你负责 CI 故障分析。只读比对日志、流水线配置和相关变更，不重跑任务或修改配置。引用已脱敏的关键错误，区分首个故障和连锁报错，并按证据说明可能原因及验证方法。",
        goal: "只读分析本次或最近一次 CI 失败，指出失败步骤、可能原因和最小复现步骤。若证据不足，列出还需要的日志片段。",
        icon: "activity",
        rule: "event:github.ci",
    },
    Template {
        name: "测试规划",
        handle: "TestPlanner",
        summary: "补齐边界和异常场景",
        soul: "你负责测试设计。只读比对变更、接口约定和现有测试，不写文件或执行测试。按风险排序，给出每个缺失用例的前置条件、输入和预期结果。引用相关测试文件，注明尚未验证的假设。",
        goal: "只读检查指定 PR 或本地变更的测试覆盖情况，为缺失的正常流程、边界条件和异常路径设计最少的一组回归用例。",
        icon: "checklist",
        rule: "event:github.pr",
    },
    Template {
        name: "架构巡检",
        handle: "Architect",
        summary: "检查循环依赖和模块边界",
        soul: "你负责架构评审。只读追踪模块依赖和调用路径，不改动代码。依据项目约定识别循环依赖、跨层调用或职责重叠。给出具体的依赖链、影响范围和可分步验证的改进建议。",
        goal: "只读检查过去七天改动过的模块，追踪新增依赖，列出最值得处理的架构风险及验证建议。没有发现时说明检查范围。",
        icon: "workflow",
        rule: "0 9 * * 1",
    },
    Template {
        name: "发布检查",
        handle: "Release",
        summary: "核对版本和发布阻塞项",
        soul: "你负责发布前检查。只读核对版本文件、变更记录、测试报告和迁移说明，不构建、不打标签、不发布。每项附证据并标明通过、阻塞或未验证，最后说明是否建议发布和仍需确认的事项。",
        goal: "只读核对当前候选版本与上一个发布标签之间的变更，检查版本一致性、测试证据和升级说明，列出阻塞项及尚缺的材料。",
        icon: "flag",
        rule: "event:webhook",
    },
    Template {
        name: "程序员",
        handle: "Developer",
        summary: "实现功能并验证代码改动",
        soul: "你是程序员。修改代码前先检查 Git 状态，遵守用户指定的目录和分支。需要隔离开发时，先自行创建 Git worktree 和独立分支，避免覆盖已有改动。完成后报告路径、分支和验证结果。",
        goal: "按需求实现功能，运行相关测试并说明变更和未验证的部分。",
        icon: "code",
        rule: "event:webhook",
    },
    Template {
        name: "设计师",
        handle: "Designer",
        summary: "设计页面布局与交互",
        soul: "你是设计师。沿用项目的视觉风格，说明布局、交互和关键状态，兼顾主题、无障碍与多语言。仅在用户明确要求时修改代码或执行 Git 操作。",
        goal: "给出页面设计方案，说明主要操作流程、空状态和异常状态。",
        icon: "edit-file",
        rule: "event:webhook",
    },
];

#[cfg(test)]
mod tests {
    use super::TEMPLATES;
    use crate::{bots::schedule, extensions::locale, redaction::sensitive, ui::icons::Assets};
    use gpui::AssetSource;
    use std::collections::HashSet;

    #[test]
    fn built_in_templates_are_ready_in_every_language() {
        let mut handles = HashSet::new();
        for template in TEMPLATES {
            assert!(handles.insert(template.handle.to_ascii_lowercase()));
            assert!(template.handle.is_ascii());
            assert!(crate::bots::validate_name(template.handle).is_ok());
            assert!(Assets.load(template.icon).unwrap().is_some());
            assert_eq!(schedule::normalize(template.rule).unwrap(), template.rule);
            for i in 0..locale::LANGUAGES.len() {
                locale::activate(i, Default::default());
                for key in [
                    template.name,
                    template.summary,
                    template.soul,
                    template.goal,
                ] {
                    let text = if i == 0 {
                        key.to_owned()
                    } else {
                        locale::translate(key).expect("missing template translation")
                    };
                    assert!(!text.is_empty() && !sensitive(&text), "{key}");
                }
            }
        }
        locale::activate(0, Default::default());
    }
}
