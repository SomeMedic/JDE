use std::path::Path;
use std::sync::{Arc, Mutex};

use config::registry::Registry;
use config::service::Settings;
use gpui::TestAppContext;
use serde_json::json;

use crate::commands::Outcome;
use crate::host_sync::HostSync;
use crate::languages::Languages;
use crate::theme::load_theme;
use crate::workbench::Workbench;
use crate::workbench::editor_groups::tests::workbench_with;

#[gpui::test]
fn default_type_bypasses_the_override_and_keeps_undo(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_with("default-type", &["a.txt"], cx);
    workbench.update_in(cx, |workbench, window, cx| {
        window.focus(&workbench.editor_focus, cx);
        workbench.commands.register("type", |workbench, args, window, cx| {
            assert_eq!(args[0]["text"], "Привет 🌍");
            workbench.execute_command("default:type", args, window, cx)
        });
        let result = workbench.execute_command("type", vec![json!({ "text": "Привет 🌍" })], window, cx);
        assert!(matches!(result, Outcome::Ready(Ok(_))));
        assert_eq!(workbench.editors.active().unwrap().document().lines[0], "Привет 🌍hello world");
        drop(workbench.execute_command("undo", vec![], window, cx));
    });
    cx.run_until_parked();
    // cursorTypeEditOperations.ts starts the next undo group at the space.
    workbench.read_with(cx, |workbench, _| assert_eq!(workbench.editors.active().unwrap().document().lines[0], "Приветhello world"));
    workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command("undo", vec![], window, cx)));
    cx.run_until_parked();
    workbench.read_with(cx, |workbench, _| assert_eq!(workbench.editors.active().unwrap().document().lines[0], "hello world"));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("Вставка 🌍\n".into()));
    workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command("editor.action.clipboardPasteAction", vec![], window, cx)));
    cx.run_until_parked();
    workbench.read_with(cx, |workbench, _| {
        let editor = workbench.editors.active().unwrap();
        assert_eq!(editor.document().lines[0], "Вставка 🌍");
        assert_eq!(editor.document().lines[1], "hello world");
    });
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn page_commands_use_the_focused_pane_and_support_shift_selection(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_with("page-moves", &[], cx);
    let file = dir.join("lines.txt");
    std::fs::write(&file, vec!["abc"; 600].join("\n")).unwrap();
    workbench.update_in(cx, |workbench, window, cx| workbench.open_file(file, true, window, cx));
    cx.run_until_parked();
    let run = |id: &str, cx: &mut gpui::VisualTestContext| {
        workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command(id, vec![], window, cx)));
        cx.run_until_parked();
    };
    let page = workbench.read_with(cx, |workbench, _| workbench.editors.viewport.page_size());
    run("cursorPageDown", cx);
    run("cursorPageDown", cx);
    workbench.read_with(cx, |workbench, _| {
        let editor = workbench.editors.active().unwrap();
        assert_eq!(editor.selection().head.line, page * 2);
        assert!(editor.scroll.top > 0.);
    });
    run("cursorPageUp", cx);
    run("workbench.action.splitEditorDown", cx);
    let split_page = workbench.read_with(cx, |workbench, _| workbench.editors.viewport.page_size());
    cx.simulate_keystrokes("shift-pagedown");
    cx.run_until_parked();
    workbench.read_with(cx, |workbench, _| {
        let selection = workbench.editors.active().unwrap().selection();
        assert_eq!((selection.anchor.line, selection.head.line), (page, page + split_page));
        let first = workbench.groups_in_grid_order()[0];
        assert_eq!(workbench.editors.group_tabs(first).0[0].selection().head.line, page);
    });
    cx.simulate_keystrokes("shift-pageup");
    cx.run_until_parked();
    workbench.read_with(cx, |workbench, _| assert!(workbench.editors.active().unwrap().selection().is_empty()));
    std::fs::remove_dir_all(dir).unwrap();
}

// textMateTokenizationFeature.contribution.ts `_workbench.colorizeTextMateTokens`, as vscode-colorize-perf-tests calls it.
#[gpui::test]
fn colorize_text_mate_tokens_times_a_file_and_fails_without_a_tokenizer(cx: &mut TestAppContext) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let extensions = exthost::scan::scan_builtin_extensions(&app_root.join("extensions")).unwrap();
    let theme = load_theme(&extensions, "Dark Modern").unwrap();
    let dir = std::env::temp_dir().join(format!("code-gpui-colorize-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.ts"), "let a = 1;\nfunction f() {}\n").unwrap();
    std::fs::write(dir.join("a.txt"), "text").unwrap();
    let settings = Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), dir.join("User"), None)));
    let (sender, _messages) = std::sync::mpsc::channel();
    let (workbench, cx) = cx.add_window_view(|_, cx| Workbench::new(theme, app_root.clone(), None, Languages::new(&extensions), settings, HostSync::new(sender), cx));
    let mut colorize = |file: &str| {
        let uri = json!({ "scheme": "file", "path": dir.join(file) });
        match workbench.update_in(cx, |workbench, window, cx| workbench.execute_command("_workbench.colorizeTextMateTokens", vec![uri], window, cx)) {
            Outcome::Ready(result) => result,
            Outcome::Pending(_) => panic!("answers at once"),
        }
    };
    assert!(colorize("a.ts").unwrap()["tokenizeTime"].as_f64().unwrap() >= 0.);
    assert_eq!(colorize("a.txt").unwrap_err()["message"], "Cannot resolve tokenizer for language plaintext");
    let missing = colorize("missing.ts").unwrap_err();
    assert!(missing["message"].as_str().unwrap().starts_with("Cannot resolve text model for resource file:///"), "{missing}");
    std::fs::remove_dir_all(dir).unwrap();
}
