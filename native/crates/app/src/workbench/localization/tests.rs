use super::*;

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
