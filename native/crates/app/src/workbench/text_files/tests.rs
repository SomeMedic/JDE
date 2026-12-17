use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use exthost::scan::scan_extension;
use files::watcher::{Change, ChangeType};
use gpui::{TestAppContext, VisualTestContext};
use serde_json::json;

use crate::editor::Position;
use crate::host_sync::HostSync;
use crate::languages::Languages;
use crate::theme::load_theme;
use crate::workbench::Workbench;

/// A workbench over a temp folder whose user settings are `user_settings`.
fn workbench_in<'a>(name: &str, user_settings: &str, cx: &'a mut TestAppContext) -> (PathBuf, gpui::Entity<Workbench>, &'a mut VisualTestContext) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let themes = scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap();
    let theme = load_theme(&[themes], "Dark Modern").unwrap();
    let dir = std::env::temp_dir().join(format!("rscode-text-files-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("User")).unwrap();
    std::fs::write(dir.join("User/settings.json"), user_settings).unwrap();
    let settings = config::service::Settings::load(config::registry::Registry::with_extensions(&[]), dir.join("User"), None);
    let settings = Arc::new(Mutex::new(settings));
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        let mut workbench = Workbench::new(theme, app_root.clone(), None, Languages::new(&[]), settings, HostSync::new(std::sync::mpsc::channel().0), cx);
        workbench.skip_dialogs = true;
        workbench
    });
    (dir, workbench, cx)
}

fn run(workbench: &gpui::Entity<Workbench>, id: &str, args: Vec<serde_json::Value>, cx: &mut VisualTestContext) {
    workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command(id, args, window, cx)));
    cx.run_until_parked();
}

fn open(workbench: &gpui::Entity<Workbench>, path: &Path, cx: &mut VisualTestContext) {
    workbench.update_in(cx, |workbench, window, cx| workbench.open_file(path.to_path_buf(), true, window, cx));
}

fn type_text(workbench: &gpui::Entity<Workbench>, text: &str, cx: &mut VisualTestContext) {
    run(workbench, "type", vec![json!({ "text": text })], cx);
}

fn active_text(workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext) -> (String, bool) {
    workbench.read_with(cx, |workbench, _| {
        let editor = workbench.editors.active().unwrap();
        (editor.document().lines.join("\n"), editor.is_dirty())
    })
}

#[gpui::test]
fn new_untitled_files_are_named_by_their_first_line(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("untitled", "{}", cx);
    run(&workbench, "workbench.action.files.newUntitledFile", Vec::new(), cx);
    run(&workbench, "workbench.action.files.newUntitledFile", Vec::new(), cx);
    let names = |cx: &mut VisualTestContext| workbench.read_with(cx, |workbench, _| workbench.editors.editors.iter().map(|editor| workbench.editor_name(editor)).collect::<Vec<_>>());
    assert_eq!(names(cx), ["Untitled-1", "Untitled-2"]);
    type_text(&workbench, "  hello   world", cx);
    assert_eq!(names(cx), ["Untitled-1", "hello world"]);
    std::fs::write(dir.join("User/settings.json"), r#"{ "workbench.editor.untitled.labelFormat": "name" }"#).unwrap();
    workbench.update(cx, |workbench, cx| workbench.reload_changed_settings_files(cx));
    assert_eq!(names(cx), ["Untitled-1", "Untitled-2"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn an_untitled_file_with_a_path_saves_as_that_file_in_its_editor(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("save-as", "{}", cx);
    let target = dir.join("new.txt");
    let uri = json!({ "scheme": "untitled", "path": target.to_string_lossy() });
    workbench.update_in(cx, |workbench, window, cx| workbench.api_open_editor(&[uri], window, cx)).unwrap();
    type_text(&workbench, "abc", cx);
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "abc");
    let (schemes, cursor, dirty) = workbench.read_with(cx, |workbench, _| {
        let schemes: Vec<String> = workbench.editors.editors.iter().chain(&workbench.editors.models).map(|editor| editor.document().scheme.clone()).collect();
        let editor = workbench.editors.active().unwrap();
        (schemes, editor.selection().head, editor.is_dirty())
    });
    assert_eq!(schemes, ["file"], "the untitled model is gone, the file's shows in its place");
    assert_eq!(cursor, Position::new(0, 3), "the cursor stays where it was");
    assert!(!dirty);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn revert_reads_the_file_again_without_writing_it(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("revert", "{}", cx);
    let file = dir.join("a.txt");
    std::fs::write(&file, "one\ntwo").unwrap();
    open(&workbench, &file, cx);
    type_text(&workbench, "x", cx);
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
    run(&workbench, "workbench.action.files.revert", Vec::new(), cx);
    assert_eq!(active_text(&workbench, cx), ("one\ntwo".to_string(), false));
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), modified, "a revert does not write the file");
    run(&workbench, "undo", Vec::new(), cx);
    assert_eq!(active_text(&workbench, cx), ("xone\ntwo".to_string(), true), "updateModel is one undoable edit");
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn russian_save_conflict_preserves_file_name_and_action_ids(cx: &mut TestAppContext) {
    let _ru = crate::nls::test_pack::russian();
    let (dir, workbench, cx) = workbench_in("russian-conflict", "{}", cx);
    workbench.update(cx, |workbench, _| {
        workbench.show_save_error("file", &dir.join("Save{1}.txt"), super::SaveError::ModifiedSince);
        let item = workbench.notifications.model.items.first().unwrap();
        assert!(item.message.text().starts_with("Не удалось сохранить «Save{1}.txt»."));
        assert_eq!(item.primary[0].label, "Сравнить");
        assert_eq!(item.primary[0].id, "workbench.files.action.resolveConflict");
        assert_eq!(item.primary[1].label, "Перезаписать");
        assert_eq!(item.primary[1].id, "workbench.files.action.saveIgnoreModifiedSince");
    });
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn a_file_changed_on_disk_fails_the_save_until_overwrite(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("conflict", "{}", cx);
    let file = dir.join("a.txt");
    std::fs::write(&file, "one").unwrap();
    open(&workbench, &file, cx);
    type_text(&workbench, "x", cx);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&file, "changed elsewhere").unwrap();
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed elsewhere");
    let message = workbench.read_with(cx, |workbench, _| workbench.notifications.model.items.first().map(|item| (item.message.text(), item.primary.iter().map(|action| action.label.clone()).collect::<Vec<_>>())));
    let expected = "Failed to save 'a.txt': The content of the file is newer. Please compare your version with the file contents or overwrite the content of the file with your changes.";
    assert_eq!(message, Some((expected.to_string(), vec!["Compare".to_string(), "Overwrite".to_string()])));
    let uri = workbench.read_with(cx, |workbench, _| workbench.editors.active().unwrap().document().uri());
    run(&workbench, "workbench.files.action.saveIgnoreModifiedSince", vec![uri], cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "xone");
    assert!(workbench.read_with(cx, |workbench, _| workbench.notifications.model.items.is_empty()), "the message closes once the model saves");
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "jde-preview")]
fn answer_conflict(wb: &gpui::Entity<Workbench>, button: usize, cx: &mut VisualTestContext) {
    wb.update(cx, |w, cx| {
        assert_eq!(w.dialogs.len(), 1);
        assert!(button < w.dialogs[0].dialog.buttons.len());
        w.close_custom_dialog(button, cx);
    });
    cx.run_until_parked();
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn preview_conflict_overwrite_requires_the_confirmed_file_and_buffer(cx: &mut TestAppContext) {
    let (dir, wb, cx) = workbench_in("preview-overwrite", "{}", cx);
    let path = dir.join("flight.rs");
    std::fs::write(&path, "original").unwrap();
    open(&wb, &path, cx);
    type_text(&wb, "local ", cx);
    wb.update_in(cx, |w, window, _| {
        w.skip_dialogs = false;
        w.auxiliary_windows.main_window = Some(window.window_handle());
    });
    std::fs::write(&path, "disk 1").unwrap();
    run(&wb, "workbench.action.files.save", vec![], cx);
    wb.update(cx, |w, cx| {
        assert_eq!(w.dialogs[0].dialog.message, "File Changed on Disk");
        assert_eq!(w.dialogs[0].dialog.cancel, Some(2));
        w.update_model("file", &path, "later edit", false, cx);
    });
    answer_conflict(&wb, 1, cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "disk 1");
    assert_eq!(active_text(&wb, cx), ("later edit".into(), true));
    run(&wb, "workbench.action.files.save", vec![], cx);
    std::fs::write(&path, "disk 2").unwrap();
    answer_conflict(&wb, 1, cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "disk 2");
    assert_eq!(active_text(&wb, cx), ("later edit".into(), true));
    answer_conflict(&wb, 2, cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "disk 2");
    run(&wb, "workbench.action.files.save", vec![], cx);
    answer_conflict(&wb, 1, cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "later edit");
    assert_eq!(active_text(&wb, cx), ("later edit".into(), false));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn preview_conflict_revert_protects_cancelled_and_stale_edits(cx: &mut TestAppContext) {
    let _ru = crate::nls::test_pack::russian();
    let (dir, wb, cx) = workbench_in("preview-revert", "{}", cx);
    let path = dir.join("flight.rs");
    std::fs::write(&path, "original").unwrap();
    open(&wb, &path, cx);
    type_text(&wb, "local ", cx);
    let uri = wb.update_in(cx, |w, window, _| {
        w.skip_dialogs = false;
        w.auxiliary_windows.main_window = Some(window.window_handle());
        w.editors.active().unwrap().document().uri()
    });
    std::fs::write(&path, "disk").unwrap();
    run(&wb, "workbench.action.files.save", vec![], cx);
    answer_conflict(&wb, 0, cx);
    let revert = |cx: &mut VisualTestContext| run(&wb, "workbench.files.action.revertLocalChanges", vec![uri.clone()], cx);
    let assert_kept = |expected: &str, cx: &mut VisualTestContext| wb.read_with(cx, |w, _| {
        assert_eq!(w.active_conflict_resolution_path(), Some(path.as_path()));
        let model = w.editors.model("file", &path).unwrap();
        assert!(model.is_dirty());
        assert_eq!(model.document().lines.join("\n"), expected);
    });
    revert(cx);
    wb.read_with(cx, |w, _| assert_eq!(w.dialogs[0].dialog.message, "Загрузить версию с диска?"));
    wb.update_in(cx, |w, window, cx| {
        assert!(w.custom_dialog_key(&gpui::Keystroke::parse("enter").unwrap(), window, cx));
    });
    cx.run_until_parked();
    assert_kept("local original", cx);
    revert(cx);
    wb.update(cx, |w, cx| w.update_model("file", &path, "later edit", false, cx));
    answer_conflict(&wb, 0, cx);
    assert_kept("later edit", cx);
    revert(cx);
    std::fs::write(&path, "newer disk").unwrap();
    answer_conflict(&wb, 0, cx);
    assert_kept("later edit", cx);
    revert(cx);
    std::fs::remove_file(&path).unwrap();
    answer_conflict(&wb, 0, cx);
    assert_kept("later edit", cx);
    std::fs::write(&path, "disk").unwrap();
    revert(cx);
    answer_conflict(&wb, 0, cx);
    assert!(wb.read_with(cx, |w, _| w.editors.active_diff().is_none()));
    assert_eq!(active_text(&wb, cx), ("disk".into(), false));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "disk");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Compare opens the file on disk against the model with the help message; Save again from there shows the help,
/// the title's accept action overwrites the file, reopens the file's editor and closes the conflict editor.
#[gpui::test]
fn compare_opens_the_save_conflict_editor(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("conflict-compare", "{}", cx);
    let file = dir.join("a.txt");
    std::fs::write(&file, "one").unwrap();
    open(&workbench, &file, cx);
    type_text(&workbench, "x", cx);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&file, "changed elsewhere").unwrap();
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    let uri = workbench.read_with(cx, |workbench, _| workbench.editors.active().unwrap().document().uri());
    run(&workbench, "workbench.files.action.resolveConflict", vec![uri.clone()], cx);
    let messages = |cx: &mut VisualTestContext| workbench.read_with(cx, |workbench, _| workbench.notifications.model.items.iter().map(|item| item.message.text()).collect::<Vec<_>>());
    let help = super::super::save_conflict::CONFLICT_EDITOR_HELP.to_string();
    assert_eq!(messages(cx), [help.clone()], "the help replaces the save error of the same model");
    workbench.update_in(cx, |workbench, window, cx| {
        let diff = workbench.editors.active_diff().expect("the conflict editor");
        assert_eq!(diff.label.as_deref(), Some("a.txt (in file) \u{2194} a.txt (in JDE — Just Development Environment) - Resolve save conflict"));
        assert_eq!((diff.original.scheme.as_str(), diff.modified.scheme.as_str()), ("conflictResolution", "file"));
        let original = workbench.editors.model("conflictResolution", &file).unwrap();
        assert_eq!(original.document().lines.join("\n"), "changed elsewhere");
        assert_eq!(workbench.key_context(window).get("saveConflictResolutionContext"), Some(&json!(true)));
        let _ = cx;
    });
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed elsewhere");
    assert!(messages(cx).iter().all(|message| *message == help), "a save from the conflict editor shows the help again");
    run(&workbench, "workbench.files.action.acceptLocalChanges", vec![uri], cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "xone");
    assert!(messages(cx).is_empty());
    workbench.read_with(cx, |workbench, _| {
        assert!(workbench.editors.active_diff().is_none(), "the conflict editor closed");
        assert_eq!(workbench.editors.active().unwrap().document().scheme, "file");
    });
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn reverting_a_user_data_conflict_reopens_the_user_data_editor(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("conflict-user-data", "{}", cx);
    let file = dir.join("User/settings.json");
    workbench.update_in(cx, |workbench, window, cx| workbench.open_disk_resource("vscode-userdata", file.clone(), true, window, cx));
    type_text(&workbench, "x", cx);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&file, "{ \"a\": 1 }").unwrap();
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    let uri = workbench.read_with(cx, |workbench, _| workbench.editors.active().unwrap().document().uri());
    run(&workbench, "workbench.files.action.resolveConflict", vec![uri.clone()], cx);
    run(&workbench, "workbench.files.action.revertLocalChanges", vec![uri], cx);
    workbench.read_with(cx, |workbench, _| {
        assert!(workbench.editors.active_diff().is_none(), "the conflict editor closed");
        let document = workbench.editors.active().unwrap().document();
        assert_eq!((document.scheme.as_str(), document.lines.join("\n")), ("vscode-userdata", "{ \"a\": 1 }".to_string()));
    });
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn save_without_formatting_skips_the_save_participants(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("without-formatting", r#"{ "files.trimTrailingWhitespace": true }"#, cx);
    let file = dir.join("a.txt");
    std::fs::write(&file, "one").unwrap();
    open(&workbench, &file, cx);
    run(&workbench, "cursorEnd", Vec::new(), cx);
    type_text(&workbench, "  ", cx);
    run(&workbench, "workbench.action.files.saveWithoutFormatting", Vec::new(), cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one  ");
    type_text(&workbench, " ", cx);
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one");
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn clean_models_follow_their_file_and_deleted_files_orphan_them(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("on-disk", "{}", cx);
    let file = dir.join("a.txt");
    std::fs::write(&file, "one").unwrap();
    open(&workbench, &file, cx);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&file, "two\nlines").unwrap();
    let changed = |kind| vec![Change { path: file.clone(), kind }];
    workbench.update(cx, |workbench, cx| workbench.files_changed(changed(ChangeType::Updated), cx));
    assert_eq!(active_text(&workbench, cx), ("two\nlines".to_string(), false));

    // textFileEditorModelManager.ts: never reload dirty models.
    run(&workbench, "cursorTop", Vec::new(), cx);
    type_text(&workbench, "x", cx);
    std::fs::write(&file, "three").unwrap();
    workbench.update(cx, |workbench, cx| workbench.files_changed(changed(ChangeType::Updated), cx));
    assert_eq!(active_text(&workbench, cx), ("xtwo\nlines".to_string(), true));

    std::fs::remove_file(&file).unwrap();
    workbench.update(cx, |workbench, cx| workbench.files_changed(changed(ChangeType::Deleted), cx));
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert!(workbench.read_with(cx, |workbench, _| workbench.text_files.orphaned.contains(&file)));
    std::fs::write(&file, "back").unwrap();
    workbench.update(cx, |workbench, cx| workbench.files_changed(changed(ChangeType::Added), cx));
    assert!(workbench.read_with(cx, |workbench, _| !workbench.text_files.orphaned.contains(&file)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn files_associations_change_the_language_of_models_without_a_picked_one(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("associations", "{}", cx);
    let (a, b) = (dir.join("a.foo"), dir.join("b.foo"));
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&b, "b").unwrap();
    open(&workbench, &a, cx);
    open(&workbench, &b, cx);
    workbench.update(cx, |workbench, cx| workbench.set_active_language("plaintext", cx));
    std::fs::write(dir.join("User/settings.json"), r#"{ "files.associations": { "*.foo": "markdown" } }"#).unwrap();
    workbench.update(cx, |workbench, cx| workbench.reload_changed_settings_files(cx));
    let languages = workbench.read_with(cx, |workbench, _| workbench.editors.editors.iter().map(|editor| editor.document().language_id.clone()).collect::<Vec<_>>());
    assert_eq!(languages, ["markdown", "plaintext"], "b's language was picked");
    std::fs::remove_dir_all(dir).unwrap();
}

/// textFileEditorModel.ts `onDidChangeFilesAssociation` fires for every model of the manager, whichever group shows it.
#[gpui::test]
fn files_associations_change_the_language_of_a_model_in_another_group(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("associations-other-group", "{}", cx);
    let a = dir.join("a.foo");
    std::fs::write(&a, "a").unwrap();
    open(&workbench, &a, cx);
    crate::workbench::editor_groups::tests::move_active_editor_to_another_group(&workbench, cx);
    std::fs::write(dir.join("User/settings.json"), r#"{ "files.associations": { "*.foo": "markdown" } }"#).unwrap();
    workbench.update(cx, |workbench, cx| workbench.reload_changed_settings_files(cx));
    let language = workbench.read_with(cx, |workbench, _| workbench.editors.model("file", &a).unwrap().document().language_id.clone());
    assert_eq!(language, "markdown");
    std::fs::remove_dir_all(dir).unwrap();
}

/// textFileEditorModelManager.ts keeps a model while an editor of any group holds it: its picked language and orphan
/// mark stay when its only editor is in another group.
#[gpui::test]
fn a_model_in_another_group_keeps_its_picked_language_and_orphan_mark(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("model-state-other-group", "{}", cx);
    let a = dir.join("a.txt");
    std::fs::write(&a, "a").unwrap();
    open(&workbench, &a, cx);
    workbench.update(cx, |workbench, _| {
        workbench.text_files.preferred_languages.insert(("file".into(), a.clone()));
        workbench.text_files.orphaned.insert(a.clone());
    });
    crate::workbench::editor_groups::tests::move_active_editor_to_another_group(&workbench, cx);
    let kept = workbench.read_with(cx, |workbench, _| (workbench.text_files.preferred_languages.contains(&("file".into(), a.clone())), workbench.text_files.orphaned.contains(&a)));
    assert_eq!(kept, (true, true));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn a_write_locked_file_saves_after_overwrite(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("locked", "{}", cx);
    let file = dir.join("a.txt");
    std::fs::write(&file, "one").unwrap();
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    open(&workbench, &file, cx);
    type_text(&workbench, "x", cx);
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    let message = workbench.read_with(cx, |workbench, _| workbench.notifications.model.items.first().map(|item| (item.message.text(), item.primary.iter().map(|action| action.label.clone()).collect::<Vec<_>>())));
    let expected = "Failed to save 'a.txt': File is read-only. Select 'Overwrite' to attempt to make it writeable.";
    assert_eq!(message, Some((expected.to_string(), vec!["Overwrite".to_string(), "Save As...".to_string(), "Revert".to_string()])));
    let uri = workbench.read_with(cx, |workbench, _| workbench.editors.active().unwrap().document().uri());
    run(&workbench, "workbench.files.action.unlock", vec![uri], cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "xone");
    assert!(!files::disk::write_locked(&std::fs::metadata(&file).unwrap()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A `vscode-userdata` model reads, saves and follows its file on disk through FileUserDataProvider, as `file` ones do.
#[gpui::test]
fn user_data_models_save_and_follow_their_file(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_in("user-data", "{}", cx);
    let file = dir.join("User/settings.json");
    workbench.update_in(cx, |workbench, window, cx| workbench.open_disk_resource(files::user_data::SCHEME, file.clone(), true, window, cx));
    let scheme = workbench.read_with(cx, |workbench, _| workbench.editors.active().unwrap().document().scheme.clone());
    assert_eq!(scheme, files::user_data::SCHEME);
    assert_eq!(active_text(&workbench, cx), ("{}".to_string(), false));
    type_text(&workbench, "x", cx);
    run(&workbench, "workbench.action.files.save", Vec::new(), cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "x{}");
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&file, "{ \"a\": 1 }").unwrap();
    workbench.update(cx, |workbench, cx| workbench.files_changed(vec![Change { path: file.clone(), kind: ChangeType::Updated }], cx));
    assert_eq!(active_text(&workbench, cx), ("{ \"a\": 1 }".to_string(), false));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn local_guard_binary_never_overwrites_the_source(cx: &mut TestAppContext) {
    let (dir, wb, cx) = workbench_in("guard-binary", "{}", cx);
    let path = dir.join("fixture.bin");
    let bytes = (0..=255u8).cycle().take(4096).collect::<Vec<_>>();
    std::fs::write(&path, &bytes).unwrap();
    open(&wb, &path, cx);
    assert!(wb.read_with(cx, |w, _| matches!(w.editors.active().unwrap().document().open_error, Some(crate::editor::OpenError::Binary(_)))));
    for command in ["workbench.action.files.save", "workbench.action.files.saveWithoutFormatting", "workbench.action.files.saveAll"] {
        run(&wb, command, Vec::new(), cx);
        let after = std::fs::read(&path).unwrap();
        assert_eq!(after.len(), bytes.len(), "{command}");
        assert_eq!(after, bytes);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn local_guard_save_as_refuses_unresolved_source_and_target(cx: &mut TestAppContext) {
    let (dir, wb, cx) = workbench_in("guard-copy", "{}", cx);
    let file = dir.join("a.txt");
    let binary = dir.join("fixture.bin");
    let new_file = dir.join("new.txt");
    std::fs::write(&file, "keep").unwrap();
    std::fs::write(&binary, [0, 0, 0, 0, 1, 2, 3]).unwrap();
    open(&wb, &file, cx);
    open(&wb, &binary, cx);
    assert!(wb.read_with(cx, |w, _| w.editors.active().unwrap().document().open_error.is_some()));
    for (from, to) in [(&binary, &file), (&binary, &new_file), (&file, &binary)] {
        assert_eq!(super::saved_now(wb.update(cx, |w, cx| w.do_save_as("file", from, to.clone(), super::SaveOptions::default(), cx))), Some(false));
    }
    assert_eq!(std::fs::read(&binary).unwrap(), [0, 0, 0, 0, 1, 2, 3]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep");
    assert!(!new_file.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn local_guard_open_errors_block_forced_save_until_resolved(cx: &mut TestAppContext) {
    use crate::editor::OpenError;
    let (dir, wb, cx) = workbench_in("guard-other", "{}", cx);
    let path = dir.join("a.txt");
    std::fs::write(&path, "original").unwrap();
    open(&wb, &path, cx);
    type_text(&wb, "new ", cx);
    for error in [OpenError::TooLarge(8), OpenError::NotFound, OpenError::Failed] {
        wb.update(cx, |w, _| w.editors.active_mut().unwrap().document_mut().open_error = Some(error));
        let mut saved = wb.update(cx, |w, cx| w.save_editor(0, cx));
        assert_eq!(saved.try_recv().unwrap(), Some(false));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
        assert!(active_text(&wb, cx).1);
    }
    wb.update(cx, |w, _| w.editors.active_mut().unwrap().document_mut().open_error = None);
    run(&wb, "workbench.action.files.save", Vec::new(), cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new original");
    assert!(!active_text(&wb, cx).1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn same_length_external_edits_even_with_the_original_timestamp_stop_manual_and_auto_save(cx: &mut TestAppContext) {
    let (dir, wb, cx) = workbench_in("same-length", "{}", cx);
    let path = dir.join("a.txt");
    std::fs::write(&path, "one").unwrap();
    let stamp = path.metadata().unwrap().modified().unwrap();
    open(&wb, &path, cx);
    type_text(&wb, "x", cx);
    std::fs::write(&path, "two").unwrap();
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(stamp).unwrap();
    for reason in [super::SaveReason::Auto, super::SaveReason::Explicit] {
        let saved = wb.update(cx, |w, cx| w.save_model_with("file".into(), path.clone(), reason, super::SaveOptions::default(), cx));
        assert_eq!(super::saved_now(saved), Some(false));
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(active_text(&wb, cx), ("xone".into(), true));
    }
    assert!(wb.read_with(cx, |w, _| w.notifications.model.items.iter().any(|n| n.primary.iter().any(|a| a.label == "Compare"))));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[gpui::test]
fn rejected_atomic_write_keeps_the_editor_dirty(cx: &mut TestAppContext) {
    let (dir, wb, cx) = workbench_in("atomic-error", "{}", cx);
    let path = dir.join("a.txt");
    std::fs::write(&path, "one").unwrap();
    open(&wb, &path, cx);
    type_text(&wb, "x", cx);
    std::fs::hard_link(&path, dir.join("also-a")).unwrap();
    run(&wb, "workbench.action.files.save", vec![], cx);
    assert_eq!(std::fs::read(&path).unwrap(), b"one");
    assert_eq!(active_text(&wb, cx), ("xone".into(), true));
    assert!(wb.read_with(cx, |w, _| w.notifications.model.items.iter().any(|n| n.message.text().contains("hard links"))));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Run only the file installation step as the current test user. No administrator prompt.
#[cfg(target_os = "macos")]
#[test]
fn mac_installer_rechecks_the_disk_after_the_prompt() {
    use std::fmt::Write;
    let dir = std::env::temp_dir().join(format!("jde-install-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("test payload");
    let target = dir.join("a'b.txt");
    std::fs::write(&source, "mine").unwrap();
    std::fs::write(&target, "old").unwrap();
    let mut digest = String::new();
    for byte in crate::editor::disk_version(b"old") {
        write!(&mut digest, "{byte:02x}").unwrap();
    }
    let install = || {
        std::process::Command::new("/bin/sh").args(["-eu", "-c", super::ELEVATED_INSTALL, "jde-save"])
            .arg(&source).arg(&target).arg("0").arg(&digest)
            .output().unwrap()
    };
    assert!(install().status.success());
    assert_eq!(std::fs::read(&target).unwrap(), b"mine");
    std::fs::write(&target, "other").unwrap();
    let changed = install();
    assert!(!changed.status.success());
    assert!(String::from_utf8_lossy(&changed.stderr).contains("JDE_FILE_CHANGED"));
    assert_eq!(std::fs::read(&target).unwrap(), b"other");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_file(&target).unwrap();
    assert!(!install().status.success());
    assert!(!target.exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn legacy_saves_offer_a_lossless_retry_or_cancel_without_modifying_either_file(cx: &mut TestAppContext) {
    for encoding in ["windows1251", "windows1252"] {
        let (dir, wb, cx) = workbench_in(encoding, "{}", cx);
        let source = dir.join("a.txt");
        let target = dir.join("b.txt");
        std::fs::write(&source, "a").unwrap();
        std::fs::write(&target, "b").unwrap();
        open(&wb, &source, cx);
        wb.update(cx, |w, _| w.editors.active_mut().unwrap().document_mut().encoding = encoding.into());
        type_text(&wb, "Café Привет 🦀", cx);
        let uri = wb.read_with(cx, |w, _| w.editors.active().unwrap().document().uri());
        for copy in [true, false] {
            let mut result = wb.update(cx, |w, cx| if copy {
                w.do_save_as("file", &source, target.clone(), super::SaveOptions::default(), cx)
            } else {
                w.save_editor(0, cx)
            });
            assert_eq!(result.try_recv().unwrap(), Some(false));
            assert!(wb.read_with(cx, |w, _| w.notifications.model.items.iter().any(|n| n.primary.iter().any(|a| a.label.contains("UTF-8")) && n.primary.iter().any(|a| a.label == "Cancel"))));
            run(&wb, "workbench.files.action.cancelEncodingSave", vec![uri.clone()], cx);
            assert_eq!(std::fs::read(&source).unwrap(), b"a");
            assert_eq!(std::fs::read(&target).unwrap(), b"b");
            assert_eq!(active_text(&wb, cx), ("Café Привет 🦀a".into(), true));
        }
        run(&wb, "workbench.files.action.saveUtf8", vec![uri], cx);
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "Café Привет 🦀a");
        assert!(!active_text(&wb, cx).1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[gpui::test]
fn receipt_distinguishes_no_op_conflict_rejection_stale_reply_and_write(cx: &mut TestAppContext) {
    use super::{SaveDocument, SaveOptions, SaveOutcome, SaveReason, SaveReceipt, WriteStamp};
    let (dir, wb, cx) = workbench_in("receipts", "{}", cx);
    let path = dir.join("example.txt");
    std::fs::write(&path, "original").unwrap();
    open(&wb, &path, cx);
    let old = wb.update(cx, |w, cx| {
        let revision = w.save_revision("file", &path).unwrap();
        let saved = w.save_model("file".into(), path.clone(), SaveReason::Auto, cx);
        assert_eq!(super::saved_now(saved), Some(true));
        assert_eq!(w.text_files.last_save, Some(SaveReceipt {
            document: SaveDocument::Text(revision.0), version: revision.1.into(), reason: SaveReason::Auto, save_as: false, outcome: SaveOutcome::Unchanged,
        }));
        WriteStamp { revision, alternative: w.editors.active().unwrap().alternative_version_id(), reason: SaveReason::Explicit }
    });
    type_text(&wb, "new ", cx);
    wb.update(cx, |w, cx| {
        assert!(!w.finish_write("file", &path, old, Ok(()), cx));
        assert_eq!(w.text_files.last_save.as_ref().unwrap().outcome, SaveOutcome::Superseded);
        let stale_id = WriteStamp { revision: (old.revision.0.wrapping_add(1), w.editors.active().unwrap().text_model().version_id), ..old };
        assert!(!w.finish_write("file", &path, stale_id, Ok(()), cx));
        assert!(w.editors.active().unwrap().is_dirty());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(super::saved_now(w.save_editor(0, cx)), Some(false));
        assert!(!path.exists());
        assert_eq!(w.text_files.last_save.as_ref().unwrap().outcome, SaveOutcome::Conflict);
        assert!(w.editors.active().unwrap().is_dirty());
        let target = dir.join("new.txt");
        std::fs::write(&target, "user").unwrap();
        let options = SaveOptions { destination: Some(None), ..SaveOptions::default() };
        assert_eq!(super::saved_now(w.do_save_as("file", &path, target.clone(), options, cx)), Some(false));
        assert_eq!(std::fs::read(&target).unwrap(), b"user");
        let receipt = w.text_files.last_save.as_ref().unwrap();
        assert!(receipt.save_as);
        assert_eq!(receipt.outcome, SaveOutcome::Conflict);
        std::fs::write(&path, "original").unwrap();
        w.editors.active_mut().unwrap().document_mut().open_error = Some(crate::editor::OpenError::Failed);
        assert_eq!(super::saved_now(w.save_editor(0, cx)), Some(false));
        assert_eq!(w.text_files.last_save.as_ref().unwrap().outcome, SaveOutcome::Rejected);
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert!(w.editors.active().unwrap().document().open_error.is_some());
        w.editors.active_mut().unwrap().document_mut().open_error = None;
        assert_eq!(super::saved_now(w.save_editor(0, cx)), Some(true));
        assert_eq!(w.text_files.last_save.as_ref().unwrap().outcome, SaveOutcome::Written);
        assert_eq!(std::fs::read(&path).unwrap(), b"new original");
    });
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[gpui::test]
fn save_as_through_a_symlink_keeps_the_source_conflict_check(cx: &mut TestAppContext) {
    let (dir, wb, cx) = workbench_in("alias-conflict", "{}", cx);
    let path = dir.join("a.txt");
    let alias = dir.join("alias.txt");
    std::fs::write(&path, "original").unwrap();
    std::os::unix::fs::symlink(&path, &alias).unwrap();
    open(&wb, &path, cx);
    type_text(&wb, "local ", cx);
    std::fs::write(&path, "external").unwrap();
    let saved = wb.update(cx, |w, cx| w.save_as_to("file".into(), path.clone(), alias.clone(), super::SaveOptions::default(), cx));
    assert_eq!(super::saved_now(saved), Some(false));
    assert_eq!(std::fs::read(&alias).unwrap(), b"external");
    assert_eq!(active_text(&wb, cx), ("local original".into(), true));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn preview_signature_only_follows_a_confirmed_current_revision(cx: &mut TestAppContext) {
    let (dir, wb, cx) = workbench_in("signature", r#"{"workbench.reduceMotion":"off"}"#, cx);
    let path = dir.join("a.txt");
    std::fs::write(&path, "original").unwrap();
    open(&wb, &path, cx);
    wb.update(cx, |w, cx| {
        assert_eq!(super::saved_now(w.save_model("file".into(), path.clone(), super::SaveReason::Auto, cx)), Some(true));
        assert!(w.save_tab_signature(0).is_none());
        assert!(w.reaction_status().is_none());
    });
    type_text(&wb, "new ", cx);
    wb.update(cx, |w, cx| {
        assert_eq!(super::saved_now(w.save_editor(0, cx)), Some(true));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new original");
        w.reactions.freeze_save(350);
        assert!(w.save_tab_signature(0).is_some());
        assert!(w.reaction_status().is_some());
        w.reactions.freeze_save(440);
        assert!(w.save_tab_signature(0).is_none());
        assert!(w.reaction_status().is_some());
        w.reactions.freeze_save(900);
        assert!(w.reaction_status().is_none());
        w.reactions.freeze_save(200);
    });
    type_text(&wb, "newer ", cx);
    wb.update(cx, |w, cx| {
        assert!(w.save_tab_signature(0).is_none());
        assert!(w.reaction_status().is_none());
        w.preview_reaction_frame("fold", 573);
        assert_eq!(w.reactions.completion_count(), 1);
        std::fs::write(&path, "another writer").unwrap();
        assert_eq!(super::saved_now(w.save_editor(0, cx)), Some(false));
        assert!(w.has_save_conflict());
        assert!(w.reaction_status().is_none());
        assert!(w.reaction_terminal_title().is_none());
        assert_eq!(w.reactions.completion_count(), 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "another writer");
        assert!(w.editors.active().unwrap().is_dirty());
    });
    std::fs::remove_dir_all(dir).unwrap();
}
