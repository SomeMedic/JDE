use serde_json::json;

use super::*;

#[test]
fn index_maps_english_messages_to_the_pack() {
    let index = "vs/a\tinstalled\tInstalled\nvs/b\tinstalled\tInstalled\nvs/c\tquote\tSay \\\"hi\\\"\\n\n";
    let contents = json!({ "vs/b": { "installed": "Installé" }, "vs/c": { "quote": "Dis « salut »" } });
    let translations = translations_from(index, &contents);
    assert_eq!(translations["Installed"], "Installé", "vs/a has no translation, vs/b's counts");
    assert_eq!(translations["Say \"hi\"\n"], "Dis « salut »");
}

#[test]
fn a_palette_title_two_modules_translate_resolves_per_module() {
    let reference: Value = serde_json::from_str(include_str!("../command_palette/reference-commands.json")).unwrap();
    let contents = json!({
        "vs/workbench/electron-browser/actions/windowActions": { "zoomIn": "Vergrößern" },
        "vs/workbench/contrib/mediaPreview/browser/mediaPreviewActions": { "imagePreview.zoomIn": "Bild vergrößern" },
    });
    let mut titles: Vec<_> = reference["commandPalette"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["title"] == "Zoom In")
        .map(|item| (item["id"].as_str().unwrap(), keyed(&contents, item["titleKey"].as_str().expect("a titleKey"), "Zoom In").into_owned()))
        .collect();
    titles.sort();
    assert_eq!(titles, [("imagePreview.zoomIn", "Bild vergrößern".to_owned()), ("workbench.action.browser.zoomIn", "Zoom In".to_owned()), ("workbench.action.zoomIn", "Vergrößern".to_owned())]);
}

#[test]
fn menu_bar_items_and_view_titles_resolve_per_scope() {
    let contents = json!({
        "vs/workbench/browser/parts/titlebar/menubar.contribution": { "mTerminal": "&&Terminal-Menü" },
        "vs/workbench/contrib/terminal/browser/terminal.contribution": { "miToggleIntegratedTerminal": "&&Terminal-Ansicht" },
        "vs/workbench/contrib/scm/browser/scm.contribution": { "source control": "Quellcodeverwaltung", "source control view": "Quellcodeverwaltungsansicht" },
    });
    let view_menu = format!("{:?}", crate::menus::MenuId::MenubarViewMenu);
    assert_eq!(scoped(&contents, &view_menu, "&&Terminal"), "&&Terminal-Ansicht", "View > Terminal, not the Terminal menu");
    assert_eq!(scoped(&contents, "workbench.view.scm", "Source Control"), "Quellcodeverwaltung", "the container's title");
    assert_eq!(scoped(&contents, "workbench.scm", "Source Control"), "Quellcodeverwaltungsansicht", "the Changes view's merged title");
    assert_eq!(scoped(&contents, "workbench.explorer.fileView", "Source Control"), "Source Control", "a folder's name stays");
}

#[test]
fn the_build_index_holds_workbench_messages() {
    assert!(INDEX.lines().any(|line| line == "vs/workbench/contrib/localization/common/localizationsActions\tchooseLocale\tSelect Display Language"));
    assert!(INDEX.lines().any(|line| line == "vs/workbench/services/localization/electron-browser/localeService\trestart\t&&Restart"), "an object key with a comment");
    // The keys view_containers.rs names the view commands by.
    for line in ["vs/workbench/services/views/browser/viewsService\tshow view\tShow {0}", "vs/workbench/services/views/browser/viewsService\ttoggle view\tToggle {0}", "vs/workbench/services/views/browser/viewsService\tfocus view\tFocus on {0} View", "vs/platform/action/common/actionCommonCategories\tview\tView"] {
        assert!(INDEX.lines().any(|indexed| indexed == line), "{line}");
    }
}

#[test]
fn unescapes_typescript_literals() {
    assert_eq!(unescape(r"It\'s \u00e9t\u00e9\t\\"), "It's été\t\\");
}

#[test]
fn chinese_locales() {
    assert_eq!(process_zh_locale("zh-hans-cn"), "zh-cn");
    assert_eq!(process_zh_locale("zh-hant-tw"), "zh-tw");
    assert_eq!(process_zh_locale("fr-fr"), "fr-fr");
}

#[test]
fn argv_locale_is_written_and_cleared() {
    let file = std::env::temp_dir().join(format!("rscode-argv-locale-{}/argv.json", std::process::id()));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
    let options = |_: &str| FormattingOptions { tab_size: 4, insert_spaces: false, eol: "\n".into() };
    write_argv_locale(&file, Some("fr"), options).unwrap();
    assert_eq!(user_locale(None, &file), "fr");
    assert_eq!(user_locale(Some("DE"), &file), "de", "--locale wins");
    write_argv_locale(&file, None, options).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("locale"));
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// Chromium's locale on Windows is a BCP 47 tag of the UI language (`en-US`, `pl-PL`).
#[cfg(target_os = "windows")]
#[test]
fn the_windows_ui_language_is_the_os_locale() {
    let locale = os_locale();
    assert!(locale.len() >= 2 && locale.chars().all(|char| char.is_ascii_alphanumeric() || char == '-'), "{locale}");
}

#[test]
fn russian_commands_and_scoped_labels_are_available_without_a_profile() {
    let _ru = test_pack::russian();
    let reference = &crate::command_palette::REFERENCE;
    let mut missing = std::collections::BTreeSet::new();
    let mut check = |key: Option<&str>, english: &str| {
        if key.and_then(|key| lookup(KEYS, key)).is_none() && lookup(MESSAGES, english).is_none() && english.chars().any(|c| c.is_ascii_alphabetic()) {
            missing.insert(english.to_owned());
        }
    };
    for item in reference["commandPalette"].as_array().unwrap() {
        for field in ["title", "category", "description"] {
            if let Some(english) = item[field].as_str() {
                check(item[format!("{field}Key")].as_str(), english);
            }
        }
    }
    for scope in reference["nlsKeys"].as_object().unwrap().values() {
        for (english, key) in scope.as_object().unwrap() {
            check(key.as_str(), english);
        }
    }
    assert!(missing.is_empty(), "Missing Russian translations: {missing:?}");
    assert_eq!(tr("Show All Commands"), "Показать все команды");
    assert_eq!(localize_in("workbench.explorer.fileView", "Source Control"), "Source Control");
    let items = crate::command_palette::menu(&[]);
    let language = items.iter().find(|item| item.id == "workbench.action.configureLocale").unwrap();
    assert_eq!(language.title, "Выбрать язык интерфейса");
    assert!(language.description.as_deref().unwrap().contains("JDE"));
}

#[test]
fn russian_core_setting_descriptions_have_translations() {
    let settings: Value = serde_json::from_str(include_str!("../../../config/core-settings.json")).unwrap();
    let mut missing = Vec::new();
    for (id, setting) in settings.as_object().unwrap() {
        let Some(description) = setting["markdownDescription"].as_str().or_else(|| setting["description"].as_str()) else { continue };
        if !description.is_empty() && lookup(MESSAGES, description).is_none_or(|value| value == description) {
            missing.push(id);
        }
    }
    assert!(missing.is_empty(), "Missing Russian setting descriptions: {missing:?}");
}

#[test]
fn russian_overrides_preserve_argument_indices() {
    // Translations may reorder or repeat an argument. Missing or invented indices
    // lose user data or leave an unresolved placeholder on screen.
    let indices = |s: &str| {
        s.split('{').skip(1).filter_map(|part| part.split_once('}')?.0.parse::<usize>().ok()).collect::<std::collections::BTreeSet<_>>()
    };
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if !path.to_string_lossy().ends_with(".ru.json") {
            continue;
        }
        let catalog: std::collections::BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for (original, translated) in catalog {
            if !original.starts_with("vs/") || !original.contains('#') {
                assert_eq!(indices(&original), indices(&translated), "{original} → {translated}");
            }
        }
    }
}

#[test]
fn russian_format_preserves_opaque_user_text_and_english_is_reversible() {
    let original = "Command '{0}' resulted in an error";
    assert_eq!(tr(original), original);
    {
        let _ru = test_pack::russian();
        assert_eq!(super::format(original, &["файл {0} {1}", "other"]), "Произошла ошибка при выполнении команды «файл {0} {1}»");
        assert_eq!(text("проект.rs"), "проект.rs");
    }
    assert_eq!(tr(original), original);
}
