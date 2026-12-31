use super::{Action, *};

// Direct dependencies from the resolved Cargo metadata. Keep the notice local
// so the About page can be opened without contacting a registry.
const DEPENDENCIES: &str = include_str!("licenses.tsv");

impl Workspace {
    pub(super) fn dependency_licenses(&self, cx: &Cx) -> Div {
        let expanded = self.settings.pages.licenses;
        let summary = setting_row("开源许可", "查看直接依赖的版本、许可和项目链接。").child(
            self.pref_button(
                "prefs-licenses",
                if expanded { "收起" } else { "展开" },
                more(Action::Licenses),
                cx,
            ),
        );
        if !expanded {
            return summary;
        }
        let mut list = card();
        for (i, line) in DEPENDENCIES.lines().enumerate() {
            let mut fields = line.split('\t');
            let (Some(name), Some(version), Some(license), Some(repo)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if i > 0 {
                list = list.child(divider());
            }
            let mut links = col().items_end().gap(px(6.)).child(
                self.pref_button(
                    ("prefs-dependency", i),
                    "项目仓库",
                    more(Action::Dependency(repo)),
                    cx,
                )
                .child(icon("open", SUB, 12.)),
            );
            if name == "two-face" {
                // The embedded grammars have separate, version-specific notices.
                links = links.child(
                    self.pref_button(
                        "prefs-two-face-licenses",
                        "开源许可",
                        more(Action::Dependency(two_face::acknowledgement::url())),
                        cx,
                    )
                    .child(icon("open", SUB, 12.)),
                );
            }
            list = list.child(
                item()
                    .child(detail(format!("{name}  ·  {version}"), license))
                    .child(links),
            );
        }
        col()
            .w_full()
            .gap(px(8.))
            .flex_shrink_0()
            .child(summary)
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::DEPENDENCIES;

    #[test]
    fn license_notices_match_locked_dependencies() {
        let lock = include_str!("../../../../Cargo.lock").replace("\r\n", "\n");
        let mut missing = lock
            .split("[[package]]")
            .find(|p| p.trim_start().starts_with("name = \"stars\""))
            .expect("Stars package")
            .lines()
            .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
            .collect::<std::collections::BTreeSet<_>>();
        for line in DEPENDENCIES.lines() {
            let fields = line.split('\t').collect::<Vec<_>>();
            let [name, version, license, url] = fields.as_slice() else {
                panic!("Malformed dependency notice: {line}");
            };
            assert!(
                missing.remove(name) || missing.remove(format!("{name} {version}").as_str()),
                "Not a direct dependency or duplicate: {line}"
            );
            assert!(
                lock.contains(&format!("name = \"{name}\"\nversion = \"{version}\"")),
                "{line}"
            );
            assert!(!license.is_empty() && url.starts_with("https://"));
        }
        assert!(missing.is_empty(), "Missing license notices: {missing:?}");
    }
}
