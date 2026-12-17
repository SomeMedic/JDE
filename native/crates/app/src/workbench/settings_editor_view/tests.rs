use serde_json::json;

use super::*;
use std::path::Path;
use std::sync::{Arc, Mutex};

use config::registry::Registry;
use config::service::Settings;
use exthost::scan::scan_extension;
use gpui::{TestAppContext, VisualTestContext};

use crate::host_sync::HostSync;
use crate::languages::Languages;
use crate::theme::load_theme;

pub(super) fn settings_editor_window(cx: &mut TestAppContext) -> (gpui::Entity<Workbench>, &mut VisualTestContext) {
    settings_window_with_assets(cx, Path::new(env!("VSCODE_SRC")), "theme-defaults", "Dark Modern")
}

fn settings_window_with_assets<'a>(cx: &'a mut TestAppContext, root: &Path, extension: &str, id: &str) -> (gpui::Entity<Workbench>, &'a mut VisualTestContext) {
    let app_root = root.to_path_buf();
    let themes = scan_extension(&app_root.join("extensions").join(extension), true).unwrap();
    let theme = load_theme(&[themes], id).unwrap();
    let dir = std::env::temp_dir().join(format!("code-gpui-settings-editor-{}-{}", std::process::id(), crate::test_name()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("User")).unwrap();
    let settings = Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), dir.join("User"), None)));
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        let mut workbench = Workbench::new(theme, app_root.clone(), None, Languages::new(&[]), settings, HostSync::new(std::sync::mpsc::channel().0), cx);
        workbench.load_keybindings(crate::keybindings::default_keybindings(&[]), dir.join("User/keybindings.json"));
        workbench
    });
    workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command("workbench.action.openSettings2", Vec::new(), window, cx)));
    cx.run_until_parked();
    (workbench, cx)
}

#[gpui::test]
fn unreadable_settings_report_the_error_and_allow_retry(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update(cx, |workbench, cx| {
        let path = workbench.settings.lock().unwrap().user_files().settings.clone();
        let original = b"{\"previous\":\"\xff\"}";
        std::fs::write(&path, original).unwrap();
        let index = workbench.settings_editor.model.index_of("editor.fontSize").unwrap();
        workbench.write_setting_value(index, Some(json!(27)), false, cx);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let error = workbench.notifications.model.items.iter().find(|item| item.message.raw.contains("editor.fontSize")).expect("a visible write error");
        assert!(error.message.raw.contains("settings.json"));
        assert_eq!(error.primary[0].id, "workbench.action.openSettingsJson");
        std::fs::write(&path, r#"{"previous":true}"#).unwrap();
        workbench.write_setting_value(index, Some(json!(27)), false, cx);
        let updated: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(updated, json!({"previous": true, "editor.fontSize": 27}));
    });
}

/// listView.ts measures a dynamic row with `offsetHeight`: the next row starts a whole pixel count below.
#[gpui::test]
fn rows_advance_by_their_rounded_heights(cx: &mut TestAppContext) {
    let (_workbench, cx) = settings_editor_window(cx);
    #[cfg(feature = "jde-ui")]
    {
        _workbench.update_in(cx, |w, window, cx| w.open_advanced_settings(window, cx));
        cx.run_until_parked();
    }
    let [first, second] = ["setting-item-1", "setting-item-2"].map(|name| cx.debug_bounds(name).unwrap());
    assert_eq!(second.origin.y - first.origin.y, first.size.height.round());
}

/// The search box is a code editor with simpleEditorOptions.ts's `cursorBlinking`: "solid" keeps its caret through the
/// off half of the blink, where a native input's caret hides.
#[gpui::test]
fn a_solid_cursor_blinking_keeps_the_search_caret(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    let carets = workbench.update(cx, |workbench, _| {
        workbench.update_user_setting("editor.cursorBlinking", json!("solid"));
        let off_phase = std::time::Duration::from_millis(600);
        (workbench.input_caret_on(InputId::SettingsSearch, off_phase), workbench.input_caret_on(InputId::Find, off_phase))
    });
    assert_eq!(carets, (true, false));
}

#[gpui::test]
fn typed_at_opens_the_search_suggestions_and_enter_inserts_the_selected_one(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    let search = |workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext| workbench.read_with(cx, |workbench, _| workbench.settings_editor.search.value.clone());
    let suggest_open = |workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext| workbench.read_with(cx, |workbench, _| workbench.settings_editor.suggest.is_some());
    cx.simulate_input("font ");
    assert!(!suggest_open(&workbench, cx));
    cx.simulate_input("@");
    assert_eq!(search(&workbench, cx), "font @");
    assert!(suggest_open(&workbench, cx));
    cx.simulate_keystrokes("down enter");
    assert_eq!(search(&workbench, cx), "font @feature:chat ");
    assert!(!suggest_open(&workbench, cx), "accepting does not reopen the widget");

    for char in ["@", "x", "y", "z"] {
        cx.simulate_input(char);
    }
    assert!(!suggest_open(&workbench, cx), "no suggestion matches the word");
    cx.simulate_keystrokes("backspace backspace backspace");
    assert!(!suggest_open(&workbench, cx), "deleting back to the trigger does not reopen it");
    cx.simulate_input(":");
    assert!(suggest_open(&workbench, cx));
    cx.simulate_keystrokes("escape");
    assert!(!suggest_open(&workbench, cx));
    assert_eq!(search(&workbench, cx), "font @feature:chat @:", "escape closes the widget before it clears the search");
}

/// settingsWidgets.ts rows use `setupDelayedHover`: Cmd+K Cmd+I on the focused row shows its hover focused, without
/// trapFocus, so Tab hides it and Escape leaves the focus nowhere. The command runs directly: modalEditorPart.ts
/// keeps its key from a modal editor unless `workbench.editor.useModal` is `all`.
#[gpui::test]
fn show_hover_on_a_focused_list_row_shows_its_delayed_hover(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    cx.simulate_input("files.exclude");
    cx.executor().advance_clock(SEARCH_DELAY);
    cx.run_until_parked();
    workbench.update_in(cx, |workbench, window, cx| {
        let index = workbench.settings_editor.model.settings.iter().position(|setting| setting.key == "files.exclude").expect("the setting");
        workbench.focus_list_widget(index, window, cx);
    });
    cx.run_until_parked();
    let state = |cx: &mut VisualTestContext| workbench.update_in(cx, |workbench, window, _| (workbench.hovers.shown_text().map(str::to_owned), workbench.workbench_hover_focus.is_focused(window)));
    let show_hover = |cx: &mut VisualTestContext| workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command("workbench.action.showHover", Vec::new(), window, cx)));
    show_hover(cx);
    assert_eq!(state(cx), (Some("Exclude files matching `**/.git`".to_owned()), true));
    cx.simulate_keystrokes("tab");
    assert_eq!(state(cx), (None, false), "no trapFocus: Tab hides the hover");
    workbench.update_in(cx, |workbench, window, cx| window.focus(&workbench.settings_editor.list.focus.clone(), cx));
    show_hover(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(state(cx), (None, false));
    assert!(workbench.update_in(cx, |_, window, cx| window.focused(cx).is_none()), "no lastFocusedElementBeforeOpen without trapFocus");
}

/// Several settings match "cursorStyle", including the terminal and overtype cursors. The inspector
/// shows one control, so select the matching editor result as a user would before opening the list.
fn open_cursor_style_dropdown(_workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext) {
    cx.simulate_input("cursorStyle");
    cx.executor().advance_clock(SEARCH_DELAY);
    cx.run_until_parked();
    #[cfg(feature = "jde-ui")]
    {
        let row = _workbench.read_with(cx, |w, _| {
            let editor = &w.settings_editor;
            let index = editor.model.index_of("editor.cursorStyle").expect("registered cursor style");
            editor.rows.iter().position(|row| matches!(row, Row::Setting(found, _) if *found == index)).expect("search result for editor.cursorStyle")
        });
        let selector = format!("setting-item-{row}");
        let (_, result) = cx.all_debug_bounds().into_iter().find(|(id, _)| id == &selector).expect("cursor style in the visible search results");
        cx.simulate_click(result.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(_workbench.read_with(cx, |w, _| w.settings_editor.preview.selected.clone()).as_deref(), Some("editor.cursorStyle"));
    }
    let select = cx.debug_bounds("setting-enum-editor.cursorStyle").expect("the select box");
    cx.simulate_click(select.center(), gpui::Modifiers::none());
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_auto_save_hover_repaints_the_highlight_without_rebuilding_the_status_bar(cx: &mut TestAppContext) {
    use crate::workbench::part_view::CachedPart;
    let (w, cx) = settings_editor_window(cx);
    // Measure pointer movement after the modal's entrance has finished. The
    // service animation uses a real time track, independent of the GPUI executor.
    w.update(cx, |w, cx| {
        w.part_grid.motion.seek_ms(Some(250));
        cx.notify();
    });
    cx.run_until_parked();
    let select = cx.debug_bounds("setting-enum-files.autoSave").unwrap();
    cx.simulate_click(select.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let renders = |cx: &mut VisualTestContext| w.read_with(cx, |w, cx| w.part_view_entity(CachedPart::StatusBar).unwrap().read(cx).renders);
    let first = cx.debug_bounds("setting-enum-option-off").unwrap();
    cx.simulate_mouse_move(first.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let before = renders(cx);
    for selector in ["setting-enum-option-onFocusChange", "setting-enum-option-onWindowChange", "setting-enum-option-afterDelay"] {
        let row = cx.debug_bounds(selector).unwrap();
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(row.contains(&cx.debug_bounds("settings-dropdown-highlight").unwrap().center()), "{selector}");
        assert_eq!(cx.debug_bounds("setting-enum-option-off").unwrap(), first);
        assert_eq!(renders(cx), before);
    }
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("jde-select-files.autoSaveDelay").is_some());
    w.read_with(cx, |w, _| assert_eq!(w.setting("files.autoSave"), "afterDelay"));
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn basic_version_stays_below_the_scrolling_controls(cx: &mut TestAppContext) {
    let (_workbench, cx) = settings_editor_window(cx);
    let viewport = cx.debug_bounds("jde-basic-viewport").unwrap();
    let footer = cx.debug_bounds("jde-basic-version").unwrap();
    assert!(footer.top() >= viewport.bottom() && footer.size.height > gpui::px(0.));
    assert!(footer.left() >= viewport.left() && footer.right() <= viewport.right());
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_basic_toggle_reuses_the_catalog_and_refreshes_concurrent_settings(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update(cx, |w, cx| {
        let catalog = w.settings_editor.model.settings.as_ptr();
        let index = w.settings_editor.model.index_of("editor.formatOnSave").unwrap();
        w.write_setting(index, Some(json!(true)), false, cx);
        assert_eq!(w.settings_editor.model.settings.as_ptr(), catalog);
        assert_eq!(w.settings_editor.inspections[index].value, true);
        assert!(w.settings_editor.inspections[index].is_configured);

        // Simulate another editor writing the file before the user's next click.
        let path = w.settings.lock().unwrap().user_files().settings.clone();
        std::fs::write(&path, r#"{"editor.formatOnSave":true,"editor.fontSize":22}"#).unwrap();
        w.write_setting(index, Some(json!(false)), false, cx);
        for (key, value) in [("editor.formatOnSave", json!(false)), ("editor.fontSize", json!(22))] {
            let id = w.settings_editor.model.index_of(key).unwrap();
            assert_eq!(w.settings_editor.inspections[id].value, value);
        }
    });
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_dropdown_keeps_the_check_on_the_saved_value_during_navigation(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    open_cursor_style_dropdown(&workbench, cx);
    let line = cx.debug_bounds("setting-enum-option-line").expect("default cursor style");
    let block = cx.debug_bounds("setting-enum-option-block").expect("second cursor style");
    let check = |cx: &mut VisualTestContext| cx.debug_bounds("settings-dropdown-check").expect("saved value marker").center();
    assert!(line.contains(&check(cx)));
    cx.simulate_mouse_move(block.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(line.contains(&check(cx)));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-dropdown-check").is_none());
    workbench.read_with(cx, |w, _| {
        assert!(w.settings_editor.open);
        assert_eq!(w.settings_editor.search.value, "cursorStyle");
    });
}

#[cfg(all(feature = "jde-ui", target_os = "macos"))]
#[gpui::test]
fn preview_capture_opens_the_cursor_style_menu_from_a_search(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update_in(cx, |w, window, cx| {
        w.open_settings_editor(Some("editor.cursorStyle".into()), None, window, cx);
        w.capture_cursor_dropdown(window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("setting-enum-option-block").is_some());
    assert!(cx.debug_bounds("workbench.action.moveModalEditorToMain").is_none());
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_enum_dismisses_one_layer_without_clicking_through(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    let field = cx.debug_bounds("setting-enum-workbench.colorTheme").expect("theme selector");
    let select = field.center();
    let backdrop = point(px(4.), px(100.));
    for outside in [select, backdrop, cx.debug_bounds("workbench.action.closeModalEditor").unwrap().center()] {
        cx.simulate_click(select, gpui::Modifiers::none());
        cx.run_until_parked();
        let menu = cx.debug_bounds("settings-dropdown-list").expect("the list below the theme field");
        assert!(menu.top() >= field.bottom() && menu.top() <= field.bottom() + px(12.), "{field:?} {menu:?}");
        assert!(menu.right() <= field.right() + px(1.), "{field:?} {menu:?}");
        workbench.read_with(cx, |w, _| {
            let e = &w.settings_editor;
            let index = e.focused_setting().expect("active setting");
            assert_eq!(e.model.settings[index].key, "workbench.colorTheme");
            assert!(e.dropdown.is_some());
        });
        for (id, _) in crate::theme::JDE_THEMES {
            assert!(cx.all_debug_bounds().iter().any(|(name, _)| name == &format!("setting-enum-option-{id}")), "{id}");
        }
        cx.simulate_click(outside, gpui::Modifiers::none());
        cx.run_until_parked();
        workbench.read_with(cx, |w, _| {
            assert!(w.settings_editor.open && w.settings_editor.dropdown.is_none());
        });
    }
    cx.simulate_click(backdrop, gpui::Modifiers::none());
    cx.run_until_parked();
    workbench.read_with(cx, |w, _| assert!(!w.settings_editor.open));
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_invalid_saved_theme_uses_jde_defaults_without_rewriting_the_profile(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update(cx, |w, _| {
        let old = json!("Light Modern");
        w.theme.settings_id = "JDE Eclipse".into();
        let current = w.settings_editor.preview.theme_key;
        for key in config::registry::JDE_THEME_KEYS {
            let index = w.settings_editor.model.index_of(key).unwrap();
            let inspection = &mut w.settings_editor.inspections[index];
            inspection.value = old.clone();
            inspection.default_value = json!("JDE Frost");
            assert_eq!(w.enum_value(index), if key == current { "JDE Eclipse" } else { "JDE Frost" }, "{key}");
            assert_eq!(w.settings_editor.inspections[index].value, old);
        }
    });
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_long_enum_scrolls_and_keyboard_keeps_the_highlight_visible(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update_in(cx, |w, window, cx| w.reveal_setting_link("files.encoding", window, cx));
    cx.run_until_parked();
    let select = cx.debug_bounds("setting-enum-files.encoding").expect("encoding selector").center();
    cx.simulate_click(select, gpui::Modifiers::none());
    cx.run_until_parked();
    let menu = cx.debug_bounds("settings-dropdown-list").expect("bounded viewport");
    cx.simulate_event(gpui::ScrollEvent { position: menu.center(), delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100.))), ..Default::default() });
    cx.run_until_parked();
    workbench.read_with(cx, |w, _| assert!(w.settings_editor.dropdown_scroll.offset().y < px(0.)));
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    workbench.read_with(cx, |w, _| {
        let e = &w.settings_editor;
        let last = e.model.settings[e.focused_setting().unwrap()].enum_values.as_ref().unwrap().len() - 1;
        assert_eq!(e.dropdown, Some(last));
        assert_eq!(e.dropdown_scroll.bottom_item(), last);
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-dropdown-list").is_none());
    workbench.read_with(cx, |w, _| assert_eq!(w.settings_editor.search.value, "@id:files.encoding"));
}

/// selectBoxCustom.ts `onPointerUp` on an option of the open list: the click selects it, applies the value and closes
/// the list; the setting rows under the list do not take the mouse-down.
#[gpui::test]
fn clicking_an_enum_option_applies_it_and_closes_the_list(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    open_cursor_style_dropdown(&workbench, cx);
    let block = cx.debug_bounds("setting-enum-option-block").expect("the open list's Block option");
    cx.simulate_click(block.center(), gpui::Modifiers::none());
    let (value, dropdown) = workbench.read_with(cx, |workbench, _| {
        let editor = &workbench.settings_editor;
        let index = editor.model.index_of("editor.cursorStyle").expect("the setting");
        (editor.inspections[index].value.clone(), editor.dropdown)
    });
    assert_eq!((value, dropdown), (json!("block"), None));
}

/// selectBoxCustom.ts `selectList.onMouseOver` focuses the option under the mouse; the open list covers the rows
/// below it, which do not take the hover.
#[gpui::test]
fn hovering_an_enum_option_highlights_it_and_not_the_rows_below(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    open_cursor_style_dropdown(&workbench, cx);
    let last = cx.debug_bounds("setting-enum-option-underline-thin").expect("the open list's last option");
    cx.simulate_mouse_move(last.center(), None, gpui::Modifiers::none());
    let (dropdown, hovered, index) = workbench.read_with(cx, |workbench, _| {
        let editor = &workbench.settings_editor;
        (editor.dropdown, editor.hovered, editor.model.index_of("editor.cursorStyle").expect("the setting"))
    });
    assert_eq!(dropdown, Some(5), "the hovered option is the highlighted one");
    assert!(hovered.is_none_or(|hovered| hovered == index), "no row under the list is hovered, got {hovered:?}");
}

/// settingsTree.ts `selectBox.setEnabled(!hasPolicyValue)`: Focus Setting Control and Space leave a policy setting's
/// select closed; the policy indicator's hover action "View policy settings" puts `@hasPolicy` before the query.
#[gpui::test]
fn a_policy_setting_disables_its_select_and_its_hover_applies_the_policy_filter(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update(cx, |workbench, cx| {
        let before = workbench.model_creation_options();
        let change = workbench.settings.lock().unwrap().set_policy_values([("UpdateMode".to_string(), json!("none"))].into());
        workbench.configuration_changed(&change, before, cx);
    });
    cx.simulate_input("update.mode");
    cx.executor().advance_clock(SEARCH_DELAY);
    cx.run_until_parked();
    workbench.update_in(cx, |workbench, window, cx| {
        let editor = &workbench.settings_editor;
        let index = editor.model.settings.iter().position(|setting| setting.key == "update.mode").expect("the setting");
        let row = editor.rows.iter().position(|row| matches!(row, Row::Setting(setting, _) if *setting == index));
        workbench.focus_settings_tree(row, window, cx);
        workbench.focus_setting_control(window, cx);
        let space = gpui::KeyDownEvent { keystroke: gpui::Keystroke::parse("space").unwrap(), is_held: false, prefer_character_input: false };
        workbench.setting_control_key(&space, window, cx);
    });
    assert_eq!(workbench.read_with(cx, |workbench, _| workbench.settings_editor.dropdown), None, "a disabled select stays closed");
    let indicator = cx.debug_bounds("setting-policy-update.mode").expect("the policy indicator");
    cx.simulate_mouse_move(indicator.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(1500));
    cx.run_until_parked();
    let shown = workbench.read_with(cx, |workbench, _| workbench.hovers.shown_text().map(str::to_owned));
    assert_eq!(shown.as_deref(), Some("This setting is managed by your organization and its actual value cannot be changed."));
    let action = cx.debug_bounds("hover-policy-action").expect("the hover's action");
    cx.simulate_mouse_move(action.center(), None, gpui::Modifiers::none());
    cx.simulate_click(action.center(), gpui::Modifiers::none());
    cx.executor().advance_clock(SEARCH_DELAY);
    cx.run_until_parked();
    assert_eq!(workbench.read_with(cx, |workbench, _| workbench.settings_editor.search.value.clone()), "@hasPolicy update.mode");
}

#[test]
fn russian_filter_titles_and_validation_leave_queries_and_typed_values_alone() {
    let _ru = crate::nls::test_pack::russian();
    assert_eq!(filter_title("Preview"), "Предварительная версия");
    assert_eq!(apply_filter_action("", "previewSettingsSearch"), "@tag:preview");
    let integer = json!({ "type": "integer", "minimum": 1 });
    assert_eq!(parse_typed_value(&integer, ValueType::Integer, "0"), Err("Значение должно быть не меньше 1.".to_string()));
    assert_eq!(parse_typed_value(&json!({ "type": "string" }), ValueType::String, "Settings"), Ok(json!("Settings")));
}

#[test]
fn filter_toggles_add_and_remove_their_word() {
    assert_eq!(apply_filter_action("", "modifiedSettingsSearch"), "@modified");
    assert_eq!(apply_filter_action("editor", "modifiedSettingsSearch"), "editor @modified");
    assert_eq!(apply_filter_action("editor @modified", "modifiedSettingsSearch"), "editor");
    assert_eq!(apply_filter_action("editor ", "extSettingsSearch"), "editor @ext:");
}

#[test]
fn stable_preview_and_experimental_exclude_each_other() {
    assert_eq!(apply_filter_action("font @tag:preview", "stableSettingsSearch"), "font @stable");
    assert_eq!(apply_filter_action("@stable", "experimentalSettingsSearch"), "@tag:experimental");
}

#[test]
fn filter_menu_checks_the_toggles_in_the_query() {
    let checked: Vec<String> = filter_menu_actions("@modified @tag:advanced")
        .into_iter()
        .filter_map(|action| match action {
            MenuAction::Command { id, checked: true, .. } => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(checked, ["modifiedSettingsSearch", "advancedSettingsSearch"]);
}

#[test]
fn typed_values_are_validated_by_the_schema_before_they_parse() {
    let integer = json!({ "type": "integer", "minimum": 1 });
    assert_eq!(parse_typed_value(&integer, ValueType::Integer, " 12 "), Ok(json!(12)));
    assert_eq!(parse_typed_value(&integer, ValueType::Integer, "1.5"), Err("Value must be an integer.".to_string()));
    assert_eq!(parse_typed_value(&integer, ValueType::Integer, "0"), Err("Value must be greater than or equal to 1.".to_string()));
    assert_eq!(parse_typed_value(&json!({ "type": "number" }), ValueType::Number, "1.5"), Ok(json!(1.5)));
    assert_eq!(parse_typed_value(&json!({ "type": ["number", "null"] }), ValueType::NullableNumber, ""), Ok(json!(null)));
    assert_eq!(parse_typed_value(&json!({ "type": "string" }), ValueType::String, " a "), Ok(json!(" a ")));
    assert_eq!(parse_typed_value(&json!({ "type": "string", "maxLength": 1 }), ValueType::String, "ab"), Err("Value must be 1 or fewer characters long.".to_string()));
}

#[test]
fn setting_as_json_indents_by_two_spaces() {
    assert_eq!(setting_as_json("editor.fontSize", &json!(14)), "\"editor.fontSize\": 14");
    assert_eq!(setting_as_json("files.exclude", &json!({ "**/.git": true })), "\"files.exclude\": {\n  \"**/.git\": true\n}");
}

#[gpui::test]
fn dragging_the_toc_sash_resizes_the_toc_and_stores_its_width(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, point, px};
    let (workbench, cx) = settings_editor_window(cx);
    #[cfg(feature = "jde-ui")]
    {
        workbench.update_in(cx, |w, window, cx| w.open_advanced_settings(window, cx));
        cx.run_until_parked();
    }
    let stored = |workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext| {
        workbench.read_with(cx, |workbench, _| workbench.profile_storage.lock().unwrap().get(SPLIT_VIEW_WIDTH_KEY).map(|raw| raw.to_string()))
    };
    let toc_width = |workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext| workbench.read_with(cx, |workbench, _| workbench.settings_editor.split.as_ref().unwrap().sizes()[0]);
    assert_eq!(toc_width(&workbench, cx), TOC_RESET_WIDTH);
    assert_eq!(stored(&workbench, cx), None);

    let sash = cx.debug_bounds("settings-sash").unwrap().center();
    cx.simulate_mouse_down(sash, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(sash + point(px(60.), px(0.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(sash + point(px(60.), px(0.)), MouseButton::Left, Modifiers::none());
    assert_eq!(toc_width(&workbench, cx), TOC_RESET_WIDTH + 60.);
    assert_eq!(stored(&workbench, cx).as_deref(), Some("260"));

    let sash = cx.debug_bounds("settings-sash").unwrap().center();
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: sash, modifiers: Modifiers::none(), click_count: 2, first_mouse: false });
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: sash, modifiers: Modifiers::none(), click_count: 2 });
    assert_eq!(toc_width(&workbench, cx), TOC_RESET_WIDTH, "a double click resets the TOC width");
    assert_eq!(stored(&workbench, cx).as_deref(), Some("200"));

    workbench.update_in(cx, |workbench, window, cx| {
        workbench.profile_storage.lock().unwrap().set(SPLIT_VIEW_WIDTH_KEY, "150".to_string());
        #[cfg(feature = "jde-ui")]
        workbench.close_advanced_settings(window, cx);
        drop(workbench.execute_command("workbench.action.closeModalEditor", Vec::new(), window, cx));
    });
    cx.run_until_parked();
    workbench.update_in(cx, |workbench, window, cx| {
        drop(workbench.execute_command("workbench.action.openSettings2", Vec::new(), window, cx));
        #[cfg(feature = "jde-ui")]
        workbench.open_advanced_settings(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(toc_width(&workbench, cx), 150., "reopening starts at the stored width");
}

#[test]
fn russian_enum_labels_do_not_change_settings_values_or_extension_data() {
    let value = serde_json::json!("afterDelay");
    assert_eq!(super::enum_label(&value, true), "afterDelay");
    let _ru = crate::nls::test_pack::russian();
    assert_eq!(super::enum_label(&value, true), "После задержки");
    assert_eq!(super::enum_label(&value, false), "afterDelay");
    assert_eq!(super::text_of(&value), "afterDelay");
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_navigator_keeps_every_registered_setting_and_virtualizes_the_rows(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update_in(cx, |w, window, cx| {
        let editor = &w.settings_editor;
        let selected = editor.focused_setting().expect("selected setting");
        assert_eq!(editor.model.settings[selected].key, "editor.fontSize");
        for index in 0..editor.toc.len() {
            w.focus_toc_row(index, window, cx);
            assert!(w.settings_editor.rows.len() < 80);
        }
        let all = w.settings_editor.toc.iter().position(|row| row.id == "all").unwrap();
        w.focus_toc_row(all, window, cx);
        let editor = &w.settings_editor;
        assert!((7..=10).contains(&editor.rows.len()));
        for key in ["workbench.colorTheme", "editor.fontFamily", "editor.fontSize", "editor.wordWrap", "editor.tabSize", "files.autoSave", "editor.formatOnSave"] {
            assert!(editor.rows.iter().any(|row| matches!(row, Row::Setting(index, _) if editor.model.settings[*index].key == key)), "{key}");
        }
        assert!(editor.rows.iter().all(|row| matches!(row, Row::Setting(index, _) if editor.model.settings[*index].key != "editor.fontVariations")));
        w.open_advanced_settings(window, cx);
        let all = w.settings_editor.toc.iter().position(|row| row.id == "all").unwrap();
        w.focus_toc_row(all, window, cx);
        let editor = &w.settings_editor;
        assert!(editor.rows.len() > 100);
        assert_eq!(editor.rows.len(), editor.model.settings.len());
        assert!(editor.rows.iter().enumerate().all(|(i, row)| matches!(row, Row::Setting(index, _) if *index == i)));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("jde-setting-rows").is_some());
    assert!(cx.debug_bounds("setting-item-0").is_some());
    assert!(cx.debug_bounds("setting-item-100").is_none(), "offscreen rows stay virtual");
    let row = cx.debug_bounds("setting-item-2").expect("visible row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    workbench.update(cx, |w, cx| {
        let key = w.settings_editor.model.settings[2].key.clone();
        assert_eq!(w.settings_editor.preview.selected.as_deref(), Some(key.as_str()));
        w.settings_editor_configuration_changed(cx);
        assert_eq!(w.settings_editor.preview.selected.as_deref(), Some(key.as_str()));
    });
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_snow_toggle_persists_per_profile_and_honors_reset(cx: &mut TestAppContext) {
    use config::service::UserFiles;

    let (workbench, cx) = settings_editor_window(cx);
    let key = "jde.winter.snow";
    let manifest: Value = serde_json::from_str(include_str!("../../../../../../port/preview/package.json")).unwrap();
    let registry = || Registry::with_extensions(&[("jde.jde-design", &manifest)]);
    workbench.update_in(cx, |w, window, cx| {
        w.settings.lock().unwrap().set_registry(registry());
        w.settings_editor_configuration_changed(cx);
        let appearance = w.settings_editor.toc.iter().position(|row| row.id == "look").unwrap();
        w.focus_toc_row(appearance, window, cx);
        let editor = &w.settings_editor;
        assert_eq!(editor.preview.selected.as_deref(), Some("workbench.colorTheme"));
        assert!(matches!(&editor.rows[1], Row::Setting(index, _) if editor.model.settings[*index].key == key));
        w.open_settings_editor(Some(format!("@id:{key}")), None, window, cx);
        assert_eq!(w.settings_editor.preview.selected.as_deref(), Some(key));
        assert_eq!(w.setting(key), true);
    });
    cx.run_until_parked();
    let control = cx.debug_bounds("setting-checkbox-jde.winter.snow").expect("profile snow switch");
    cx.simulate_click(control.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    workbench.update(cx, |w, cx| {
        assert_eq!(w.setting(key), false);
        let mut settings = w.settings.lock().unwrap();
        let original = settings.user_files().clone();
        let home = settings.user_home().to_owned();
        let fresh = Settings::load(registry(), home.clone(), None);
        assert_eq!(fresh.get_value(Some(key), &Default::default()), Some(json!(false)));
        settings.set_profile(UserFiles {
            default_settings: Some(original.settings.clone()),
            ..UserFiles::default_profile(&home.join("profiles/second"))
        });
        assert_eq!(settings.get_value(Some(key), &Default::default()), Some(json!(true)));
        settings.set_profile(original);
        drop(settings);
        w.settings_editor_configuration_changed(cx);
        assert_eq!(w.setting(key), false);
    });
    cx.run_until_parked();
    let reset = cx.debug_bounds("jde-reset").expect("reset snow for this profile");
    cx.simulate_click(reset.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(workbench.read_with(cx, |w, _| w.setting(key)), true);
    assert!(cx.debug_bounds("jde-reset").is_none());
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_about_replaces_the_settings_body_and_copies_running_metadata(cx: &mut TestAppContext) {
    // The test window skips main(), which supplies the version from the checkout or bundle.
    crate::product::load(Path::new(env!("VSCODE_SRC")), false);
    let version = crate::product::display_version();
    assert!(!version.is_empty(), "the test needs package.json metadata");
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update_in(cx, |w, window, cx| {
        drop(w.execute_command("workbench.action.showAboutDialog", Vec::new(), window, cx));
        assert_eq!(w.settings_editor.category.as_deref(), Some("about"));
        assert!(w.settings_editor.rows.is_empty());
    });
    cx.run_until_parked();
    let copy = cx.debug_bounds("jde-about-copy").expect("copy version");
    cx.simulate_click(copy.center(), gpui::Modifiers::none());
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some(version));
    workbench.update_in(cx, |w, window, cx| {
        w.open_settings_editor(Some("@id:editor.fontSize".into()), None, window, cx);
        assert_eq!(w.settings_editor.preview.selected.as_deref(), Some("editor.fontSize"));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("jde-about-copy").is_none());
    assert!(cx.debug_bounds("setting-text-editor.fontSize").is_some());
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_stepper_and_reset_write_only_the_selected_setting(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update_in(cx, |w, window, cx| w.reveal_setting_link("editor.fontSize", window, cx));
    cx.run_until_parked();
    let read = |cx: &mut VisualTestContext| workbench.read_with(cx, |w, _| {
        let editor = &w.settings_editor;
        let index = editor.model.index_of("editor.fontSize").unwrap();
        let inspection = &editor.inspections[index];
        (inspection.value.as_f64().unwrap(), inspection.is_configured)
    });
    let original = read(cx);
    let increment = cx.debug_bounds("jde-step-add").expect("value stepper");
    cx.simulate_click(increment.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(read(cx), (original.0 + 1., true));
    let reset = cx.debug_bounds("jde-reset").expect("reset current value");
    cx.simulate_click(reset.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(read(cx), original);
    assert!(cx.debug_bounds("jde-reset").is_none());
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_edit_in_json_targets_the_language_override_without_touching_the_base(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update_in(cx, |w, window, cx| {
        let path = w.settings.lock().unwrap().user_files().settings.clone();
        let original = "{\n    // keep this comment\n    \"editor.tabSize\": 2,\n}";
        std::fs::write(&path, original).unwrap();
        w.settings_editor.search = InputBox::new("@lang:rust".to_owned());
        w.open_jde_settings_json(Some("editor.tabSize".into()), window, cx);
        let text = w.editors.active().unwrap().document().lines.join("\n");
        assert!(text.contains("// keep this comment") && text.contains("\"editor.tabSize\": 2"));
        assert!(text.contains("\"[rust]\"") && text.matches("\"editor.tabSize\"").count() == 2, "{text}");
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    });
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_advanced_returns_to_the_previous_search_and_keeps_settings_modal(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    for move_requested in [false, true] {
        workbench.update_in(cx, |w, window, cx| {
            if move_requested {
                w.move_modal_editor_to_main(window, cx);
            }
            assert!(w.modal_group_open());
            w.reveal_setting_link("editor.fontVariations", window, cx);
            assert_eq!(w.settings_editor.preview.selected.as_deref(), Some("editor.fontVariations"));
        });
        cx.run_until_parked();
        for dismiss in ["escape", "close", "backdrop"] {
            let button = cx.debug_bounds("jde-advanced-settings").unwrap();
            cx.simulate_click(button.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            assert!(cx.debug_bounds("modal-editor").is_some());
            workbench.update_in(cx, |w, window, cx| {
                assert!(w.advanced_settings_open());
                assert!(w.settings_editor.search_focus.is_focused(window));
                w.reveal_setting_link("editor.tabSize", window, cx);
            });
            cx.run_until_parked();
            match dismiss {
                "escape" => {
                    cx.simulate_keystrokes("escape");
                    cx.run_until_parked();
                    workbench.read_with(cx, |w, _| {
                        assert!(w.advanced_settings_open());
                        assert!(w.settings_editor.search.value.is_empty());
                    });
                    cx.simulate_keystrokes("escape");
                }
                "close" => {
                    let close = cx.debug_bounds("workbench.action.closeModalEditor").unwrap().center();
                    cx.simulate_click(close, gpui::Modifiers::none());
                }
                _ => cx.simulate_click(point(px(3.), px(100.)), gpui::Modifiers::none()),
            }
            cx.run_until_parked();
            workbench.update_in(cx, |w, window, _| {
                assert!(!w.advanced_settings_open(), "{dismiss} (move_requested={move_requested})");
                assert!(w.settings_editor.open);
                assert!(w.modal_group_open());
                assert_eq!(w.settings_editor.search.value, "@id:editor.fontVariations");
                assert_eq!(w.settings_editor.preview.selected.as_deref(), Some("editor.fontVariations"));
                assert!(w.settings_editor.search_focus.is_focused(window));
            });
        }
    }
}

#[cfg(feature = "jde-ui")]
#[gpui::test]
fn preview_settings_switch_flushes_edits_to_their_original_keys(cx: &mut TestAppContext) {
    let (workbench, cx) = settings_editor_window(cx);
    workbench.update_in(cx, |w, window, cx| {
        w.focus_setting_control(window, cx);
        w.edit_settings_value(|input| *input = InputBox::new("19".into()), window, cx);
        assert!(w.settings_editor.writing.is_some());
        w.open_advanced_settings(window, cx);
        assert_eq!(w.setting("editor.fontSize").as_f64(), Some(19.));
        w.reveal_setting_link("editor.letterSpacing", window, cx);
        w.focus_setting_control(window, cx);
        w.edit_settings_value(|input| *input = InputBox::new("2".into()), window, cx);
        assert!(w.settings_editor.writing.is_some());
        w.close_advanced_settings(window, cx);
        assert_eq!(w.settings_editor.category, None);
        assert_eq!(w.settings_editor.preview.selected.as_deref(), Some("editor.fontSize"));
        assert_eq!(w.setting("editor.fontSize").as_f64(), Some(19.));
        assert_eq!(w.setting("editor.letterSpacing").as_f64(), Some(2.));
    });
}

/// Diagnostic interaction trace, not a Metal or display frame-rate measurement.
#[cfg(feature = "jde-ui")]
#[gpui::test]
#[ignore = "manual settings interaction timings"]
fn preview_basic_input_trace(cx: &mut TestAppContext) {
    fn report(name: &str, mut values: Vec<u128>) {
        values.sort_unstable();
        eprintln!("{name} median {} us, p95 {} us, n={}", values[values.len()/2], values[values.len()*95/100], values.len());
    }
    // Measure against the shipped artwork when the macOS package is available.
    let (w, cx) = match std::env::var_os("JDE_TEST_APP_ROOT") {
        Some(root) => {
            let root = Path::new(&root);
            crate::languages::set_app_root(root);
            cx.update(|app| crate::preview::register_fonts(crate::preview::load_fonts(root).unwrap(), app));
            settings_window_with_assets(cx, root, "jde-design", "JDE Moon Dust")
        }
        None => settings_editor_window(cx),
    };
    let select = cx.debug_bounds("setting-enum-files.autoSave").unwrap();
    cx.simulate_click(select.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let options = ["setting-enum-option-off", "setting-enum-option-afterDelay", "setting-enum-option-onFocusChange", "setting-enum-option-onWindowChange"].map(|id| cx.debug_bounds(id).expect(id).center());
    let mut times = Vec::new();
    for n in 0..68 {
        let p = options[n % options.len()];
        let start = std::time::Instant::now();
        cx.simulate_mouse_move(p, None, gpui::Modifiers::none());
        cx.run_until_parked();
        if n >= 4 { times.push(start.elapsed().as_micros()); }
    }
    report("Auto Save hover", times);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-dropdown-list").is_none());
    let mut clicks = Vec::new();
    for n in 0..22 {
        let toggle = cx.debug_bounds("setting-checkbox-editor.formatOnSave").unwrap();
        let before = w.read_with(cx, |w, _| w.setting("editor.formatOnSave"));
        let start = std::time::Instant::now();
        cx.simulate_click(toggle.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        if n >= 2 { clicks.push(start.elapsed().as_micros()); }
        w.read_with(cx, |w, _| assert_ne!(before, w.setting("editor.formatOnSave")));
    }
    report("Format on Save toggle", clicks);
}
