use std::collections::BTreeSet;

use gpui::TestAppContext;
use serde_json::json;

use super::{copied_template, copy_flags, name_index};
use crate::WindowRequest;
use crate::user_data_profile::UserDataProfilesService;
use crate::workbench::Workbench;
use crate::workbench::user_data_profile::tests::{open_window, profile_names, profiles_service};

#[test]
fn russian_profile_labels_do_not_rename_user_profiles_or_change_resource_keys() {
    let _ru = crate::nls::test_pack::russian();
    let default = storage::profiles::Profile { is_default: true, name: "Default".into(), ..Default::default() };
    let custom = storage::profiles::Profile { name: "Settings".into(), ..Default::default() };
    assert_eq!(crate::workbench::user_data_profile::profile_label(&default), "По умолчанию");
    assert_eq!(crate::workbench::user_data_profile::profile_label(&custom), "Settings");
    assert_eq!(super::untitled_name(&[default, custom]), "Без имени 1");
    assert_eq!(super::untitled_name(&[storage::profiles::Profile { name: "Без имени 7".into(), ..Default::default() }]), "Без имени 8");
    assert!(copy_flags(Some("id"), None).contains("settings"));
}

#[test]
fn a_template_copies_what_it_has_and_a_profile_everything() {
    let template = json!({ "name": "T", "settings": "{}", "extensions": "[]" });
    assert_eq!(copy_flags(None, Some(&template)), BTreeSet::from(["settings", "extensions"]));
    assert_eq!(copy_flags(Some("id"), None).len(), 6);
    assert!(copy_flags(None, None).is_empty());
}

#[test]
fn the_created_profile_keeps_only_copied_resources_not_taken_from_the_default_profile() {
    let template = json!({ "name": "T", "settings": "{}", "keybindings": "{}", "tasks": "{}", "globalState": "{}" });
    let copied = copied_template(template, &BTreeSet::from(["settings", "keybindings"]), &BTreeSet::from(["keybindings"]));
    assert_eq!(copied, json!({ "name": "T", "settings": "{}", "globalState": "{}" }));
}

#[test]
fn a_new_profile_is_named_one_past_the_highest_untitled_number() {
    assert_eq!(name_index([], "Untitled"), 1);
    assert_eq!(name_index(["Default", "Untitled 1", "Work Untitled 7x", "Untitled"], "Untitled"), 8);
    assert_eq!(name_index(["Untitled3", "Untitled 2"], "Untitled"), 3);
}

/// userDataProfilesEditorModel.ts `previewNewProfile`: `saveNewProfile(transient = true)` opens a window on a transient
/// profile that storage.json never holds; closing that window removes it (userDataProfilesHandler.ts), and the form
/// forgets it.
#[gpui::test]
fn preview_opens_a_window_on_a_transient_profile_that_goes_with_it(cx: &mut TestAppContext) {
    let data = profiles_service("preview", cx);
    let main = cx.update(|cx| open_window(WindowRequest::default(), cx));
    main.update(cx, |workbench, window, cx| {
        workbench.start_new_profile(None, None, window, cx);
        workbench.user_data_profiles.editor.name.value = "Trial".into();
        workbench.save_new_profile(true, window, cx);
    })
    .unwrap();
    cx.run_until_parked();
    let preview_window = cx.update(|cx| cx.windows().into_iter().filter_map(|handle| handle.downcast::<Workbench>()).find(|handle| *handle != main)).expect("the preview window");
    let current = preview_window.read_with(cx, |workbench, _| workbench.user_data_profiles.state.as_ref().unwrap().current.clone()).unwrap();
    assert!(current.is_transient && current.name == "Trial", "{current:?}");
    assert_eq!(profile_names(main, cx), ["Default", "Trial"]);
    let stored = std::fs::read_to_string(data.join("User/globalStorage/storage.json")).unwrap_or_default();
    assert!(!stored.contains("Trial"), "a transient profile is not stored: {stored}");

    preview_window.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    let names: Vec<String> = cx.read(|cx| cx.global::<UserDataProfilesService>().profiles.profiles().into_iter().map(|profile| profile.name).collect());
    assert_eq!(names, ["Default"], "closing the preview window removes its transient profile");
    assert_eq!(profile_names(main, cx), ["Default"]);
    let previewed = main.read_with(cx, |workbench, _| workbench.user_data_profiles.editor.new_profile.as_ref().unwrap().preview.clone()).unwrap();
    assert!(previewed.is_none(), "Create after the window closed makes a new profile");
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn preview_profile_cancel_discards_only_the_form_and_restores_the_selection(cx: &mut TestAppContext) {
    let _data = profiles_service("discard-form", cx);
    let main = cx.update(|cx| open_window(WindowRequest::default(), cx));
    main.update(cx, |w, window, cx| {
        w.open_profiles_editor(window, cx);
        let current = w.user_data_profiles.state.as_ref().unwrap().current.clone();
        w.start_new_profile(Some(current.id.clone()), None, window, cx);
        w.set_new_profile_source("settings", 1, cx);
        let form = w.user_data_profiles.editor.new_profile.as_ref().unwrap();
        assert!(form.use_default.contains("settings"));
        assert!(!form.copy.contains("settings"));
        assert!(form.copy.contains("keybindings"));
        w.close_modal_editor(window, cx);
        let editor = &w.user_data_profiles.editor;
        assert!(editor.open && editor.new_profile.is_none());
        assert_eq!(editor.name.value, current.name);
        assert_eq!(editor.selected.as_deref(), Some(current.id.as_str()));
    }).unwrap();
    cx.run_until_parked();
    assert_eq!(profile_names(main, cx), ["Default"]);
}
