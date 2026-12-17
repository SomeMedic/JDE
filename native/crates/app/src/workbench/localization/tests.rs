use super::*;
#[cfg(feature = "jde-preview")]
use gpui::TestAppContext;

#[test]
fn translated_headers_keep_sentence_case_and_explicit_uppercase() {
    let _ru = crate::nls::test_pack::russian();
    assert_eq!(crate::workbench::header_case("Запуск и отладка", false, false), "Запуск и отладка");
    assert_eq!(crate::workbench::header_case("Запуск и отладка", true, false), "ЗАПУСК И ОТЛАДКА");
}

#[test]
fn language_picker_only_offers_built_in_languages_and_focuses_the_active_one() {
    for (current, active, placeholder, description) in [
        ("en", 0, "Select Display Language", "(en) (Current)"),
        ("ru", 1, "Выберите язык интерфейса", "(ru) (Текущий)"),
    ] {
        let mut input = language_picker(current);
        input.show();
        assert!(!input.busy);
        assert_eq!(input.placeholder.as_deref(), Some(placeholder));
        assert_eq!(input.active_handles(), [active]);
        assert_eq!(input.rows[active as usize].item.description.as_deref(), Some(description));
        assert!(input.rows.iter().all(|row| row.item.buttons.is_empty()));
        let choices: Vec<_> = input.rows.iter().map(|row| (LANGUAGES[row.item.handle as usize].locale, row.item.label.as_str())).collect();
        assert_eq!(choices, [("en", "English"), ("ru", "Русский")]);
    }
}

#[test]
fn language_picker_finds_the_other_language_in_the_current_ui_language() {
    for (current, query, target) in [("en", "Russian", 1), ("ru", "Английский", 0)] {
        let mut input = language_picker(current);
        input.show();
        input.set_value(query.into());
        assert_eq!(input.active_handles(), [target]);
    }
}

#[test]
fn language_restart_removes_locale_overrides_but_preserves_files_and_other_flags() {
    let args = ["--locale", "ru", "--new-window", "--locale=en-US", "project", "--", "--locale", "--locale=ru"];
    assert_eq!(restart_args(args.map(OsString::from)), ["--new-window", "project", "--", "--locale", "--locale=ru"]);
    let args = ["--locale", "--wait", "--locale-file", "--locale"];
    assert_eq!(restart_args(args.map(OsString::from)), ["--wait", "--locale-file"]);
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn preview_language_confirmation_keeps_the_window_and_preserves_argv(cx: &mut TestAppContext) {
    use config::registry::Registry;
    use config::service::Settings;
    use std::fs;
    use std::sync::{Arc, Mutex};

    let _reset = crate::nls::test_pack::russian();
    crate::nls::set_ui_russian(false);
    let (dir, workbench, cx) = crate::workbench::editor_groups::tests::workbench_with("live-language", &["source.txt"], cx);
    let user = dir.join("User");
    let argv = dir.join("argv.json");
    let initial = "{\n  // keep this comment\n  \"log-level\": \"warn\",\n  \"locale\": \"en\"\n}\n";
    fs::create_dir_all(&user).unwrap();
    fs::write(user.join("settings.json"), r#"{ "window.dialogStyle": "custom" }"#).unwrap();
    fs::write(&argv, initial).unwrap();
    workbench.update(cx, |workbench, _| {
        workbench.settings = Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), user, None)));
        workbench.skip_dialogs = false;
        workbench.set_command_palette_menu(crate::command_palette::menu(&[]));
        workbench.editors.editors[0].type_text("unsaved ");
    });
    let titles = |workbench: &Workbench| {
        workbench.quick_access.menu.iter().filter(|item| matches!(item.id.as_str(), "workbench.action.configureLocale" | "toggle.diff.renderSideBySide"))
            .map(|item| item.title.clone()).collect::<Vec<_>>()
    };
    let english = workbench.read_with(cx, |workbench, _| titles(workbench));
    assert!(english.iter().any(|title| title == "Configure Display Language"));
    for (locale, answer, expected) in [("ru", 1, "en"), ("ru", 0, "ru"), ("en", 0, "en")] {
        workbench.update_in(cx, |workbench, window, cx| workbench.set_locale(Some(locale), window, cx).unwrap());
        cx.run_until_parked();
        workbench.update(cx, |workbench, cx| {
            assert_eq!(workbench.dialogs.len(), 1);
            workbench.close_custom_dialog(answer, cx);
        });
        cx.run_until_parked();
        assert_eq!(current_language(), expected);
        assert_eq!(crate::nls::user_locale(None, &argv), expected);
        let content = fs::read_to_string(&argv).unwrap();
        assert!(content.contains("// keep this comment") && content.contains("\"warn\""));
        if answer == 1 {
            assert_eq!(content, initial);
        }
        workbench.read_with(cx, |workbench, _| {
            assert_eq!(workbench.editors.editors.len(), 1);
            assert!(workbench.editors.editors[0].is_dirty());
            assert_eq!(workbench.editors.editors[0].document().lines[0], "unsaved hello world");
            assert_eq!(titles(workbench) == english, expected == "en");
        });
    }

    for broken in [b"{\"log-level\": ".as_slice(), b"[]", b"\xff"] {
        fs::write(&argv, broken).unwrap();
        workbench.update_in(cx, |workbench, window, cx| assert!(workbench.apply_preview_locale(Some("ru"), window, cx).is_err()));
        assert_eq!(current_language(), "en");
        assert_eq!(fs::read(&argv).unwrap(), broken);
    }
    fs::write(&argv, initial).unwrap();
    assert!(write_preview_argv(&argv, Some("{}"), r#"{"locale":"ru"}"#).is_err());
    assert_eq!(fs::read_to_string(&argv).unwrap(), initial);
    workbench.update_in(cx, |workbench, window, cx| workbench.apply_preview_locale(None, window, cx).unwrap());
    assert_eq!(current_language(), crate::nls::system_language());
    let cleared = fs::read_to_string(&argv).unwrap();
    assert!(!cleared.contains("\"locale\""));
    workbench.update_in(cx, |workbench, window, cx| {
        workbench.open_file(argv.clone(), true, window, cx);
        workbench.editors.active_mut().unwrap().type_text("// pending\n");
        assert!(workbench.apply_preview_locale(Some("ru"), window, cx).is_err());
        assert!(workbench.editors.active_mut().unwrap().is_dirty());
    });
    assert_eq!(fs::read_to_string(&argv).unwrap(), cleared);
    let _ = fs::remove_dir_all(dir);
}
