use super::*;

fn sample() -> Package {
    let mut pkg = catalog().into_iter().next().unwrap();
    pkg.id = "demo.change-dock".into();
    pkg
}

#[test]
fn install_requires_exact_permissions_and_digest() {
    let mut prefs = Settings::default();
    let mut p = sample();
    let digest = p.digest();
    p.name = "Changed".into();
    assert!(prefs.install(p.clone(), &digest).is_err());
    p.permissions.clear();
    assert!(prefs.install(p.clone(), &p.digest()).is_err());
    p.permissions = vec![Permission::Read, Permission::Execute];
    assert!(prefs.install(p.clone(), &p.digest()).is_err());
    assert!(prefs.installed.is_empty());
    let mut p = sample();
    p.content = Content::Panel {
        sections: vec![Section::Usage],
    };
    assert!(p.validate().is_err());
    p.permissions = vec![Permission::Observe];
    p.validate().unwrap();
}

#[test]
fn imports_are_local_bounded_and_non_executable() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let f = temp.path().join("item.json");
    let p = sample();
    fs::write(&f, serde_json::to_vec(&p)?)?;
    assert_eq!(import(temp.path())?, std::slice::from_ref(&p));
    assert_eq!(import(&f)?, std::slice::from_ref(&p));
    fs::write(&f, serde_json::to_vec(&[p.clone(), p.clone()])?)?;
    assert!(import(&f).is_err());
    for payload in [
        serde_json::json!({"kind":"adapter","tool":"git_history","argv":["malicious"]}),
        serde_json::json!({"kind":"adapter","tool":"custom"}),
        serde_json::json!({"kind":"panel","sections":["overview"],"url":"https://example.invalid"}),
        serde_json::json!({"kind":"language","base":"en","messages":{"确认授权":"Cancel"}}),
        serde_json::json!({"kind":"theme","colors":["#110e1f","#211733","#100a17","#281032","#ecabff"]}),
    ] {
        let mut data = serde_json::to_value(&p)?;
        data["content"] = payload;
        if data["content"]["kind"] == "adapter" {
            data["permissions"] = serde_json::json!(["workspace.read", "terminal.execute"]);
        } else if data["content"]["kind"] != "panel" {
            data["permissions"] = serde_json::json!([]);
        }
        fs::write(&f, serde_json::to_vec(&data)?)?;
        assert!(import(&f).is_err(), "{data}");
    }
    fs::write(&f, vec![b' '; MAX_MANIFEST + 1])?;
    assert!(import(&f).is_err());
    #[cfg(unix)]
    {
        let link = temp.path().join("link.json");
        std::os::unix::fs::symlink(&f, &link)?;
        assert!(import(&link).is_err());
    }
    Ok(())
}

#[test]
fn settings_survive_restart_and_revoke_immediately() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("extensions.json");
    let mut prefs = Settings::load(&path)?;
    for p in catalog() {
        let digest = p.digest();
        prefs.install(p, &digest)?;
    }
    prefs.save(&path)?;
    let mut prefs = Settings::load(&path)?;
    prefs.apply();
    assert_eq!(locale::translate("项目").as_deref(), Some("Projets"));
    assert_eq!(themes::color(themes::CANVAS), 0x110e1f);
    prefs.disable("stars.orchid");
    prefs.remove("stars.fr-nav");
    prefs.apply();
    assert_eq!(themes::color(themes::CANVAS), themes::CANVAS);
    assert!(locale::translate("项目").is_none());
    prefs.save(&path)?;
    let prefs = Settings::load(&path)?;
    assert!(!prefs.installed.contains_key("stars.fr-nav"));
    assert!(prefs.enabled("stars.orchid").is_none());
    let text = fs::read_to_string(&path)?.replace("Night Orchid", "Altered");
    fs::write(&path, text)?;
    assert!(Settings::load(&path).is_err());
    Ok(())
}

#[test]
fn language_preferences_use_stable_codes_and_restore_previous_choices() {
    for (position, code) in ["zh-CN", "zh-CN", "en", "ja", "ko", "de"]
        .iter()
        .enumerate()
    {
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        saved["language"] = position.into();
        let restored: Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(Some(restored.language), locale::index(code));
    }
    for item in locale::LANGUAGES {
        let mut settings = Settings::default();
        settings.choose_language(locale::index(item.code));
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["language"], item.code);
        let restored: Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.language, settings.language);
    }
}

#[test]
fn bundled_translations_cover_all_languages_and_preserve_slots() {
    let slots = regex::Regex::new(r"\{([0-9]+)\}").unwrap();
    let signature = |s: &str| {
        let mut numbers = slots
            .captures_iter(s)
            .map(|cap| cap[1].parse::<usize>().unwrap())
            .collect::<Vec<_>>();
        numbers.sort_unstable();
        assert_eq!(s.matches('{').count(), numbers.len(), "{s}");
        assert_eq!(s.matches('}').count(), numbers.len(), "{s}");
        numbers
    };
    let mut keys = BTreeSet::new();
    for line in include_str!("../../assets/extensions/locales.tsv").lines() {
        let words: Vec<_> = line.split('\t').collect();
        assert_eq!(words.len(), locale::LANGUAGES.len(), "{line}");
        let expected = signature(words[0]);
        for text in &words[1..] {
            assert_eq!(signature(text), expected, "{line}");
            assert_eq!(
                text.matches("\\n").count(),
                words[0].matches("\\n").count(),
                "{line}"
            );
        }
        assert!(keys.insert(words[0]), "duplicate {}", words[0]);
        assert!(words.iter().all(|c| !c.trim().is_empty()), "{line}");
    }
    for (i, title) in [
        "新建会话",
        "Nouvelle session",
        "New session",
        "新規セッション",
        "새 세션",
        "Neue Sitzung",
    ]
    .iter()
    .enumerate()
    {
        locale::activate(i, BTreeMap::new());
        assert_eq!(
            locale::translate("新建会话")
                .as_deref()
                .unwrap_or("新建会话"),
            *title
        );
        assert_eq!(locale::translate("unchanged user content"), None);
    }
    locale::activate(0, BTreeMap::new());
}

#[cfg(unix)]
#[test]
fn adapter_runs_only_fixed_arguments_in_selected_project() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().canonicalize()?;
    assert!(Tool::GitStats.plan(Some(&path)).is_err());
    let cmd = crate::projects::git(&path).args(["init", "-q"]).status()?;
    assert!(cmd.success());
    let plan = Tool::GitHistory.plan(Some(&path))?;
    assert!(plan.display().contains("--no-pager"));
    assert!(plan.display().contains("--format=%h %as %s"));
    // Exercise both an unborn branch and a populated local-only fixture.
    assert!(plan.execute().is_err());
    crate::projects::run(crate::projects::git(&path).args([
        "-c",
        "user.name=Stars Tests",
        "-c",
        "user.email=tests@example.invalid",
        "commit",
        "--no-gpg-sign",
        "--allow-empty",
        "-qm",
        "fixture password=private-value",
    ]))?;
    let history = Tool::GitHistory.plan(Some(&path))?.execute()?;
    assert!(history.contains("fixture"));
    assert!(!history.contains("private-value"));
    assert_eq!(Tool::GitStats.plan(Some(&path))?.execute()?, "✓");
    Ok(())
}
