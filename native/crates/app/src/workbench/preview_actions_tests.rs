//! Preview action checks through the workbench's real keybindings, mouse targets and focus tree.
use std::fs;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};

use super::Workbench;
use super::part_grid::tests::{open, stores};
use crate::keybindings::primary_keys;

fn run(w: &Entity<Workbench>, command: &str, cx: &mut VisualTestContext) {
    w.update_in(cx, |w, window, cx| drop(w.execute_command(command, Vec::new(), window, cx)));
    cx.run_until_parked();
}

fn editor(app: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    let (w, cx) = open(None, &stores(), app);
    cx.simulate_resize(size(px(1440.), px(900.)));
    run(&w, "workbench.action.files.newUntitledFile", cx);
    w.update_in(cx, |w, window, cx| window.focus(&w.editor_focus, cx));
    cx.run_until_parked();
    (w, cx)
}

fn check_editor(w: &Entity<Workbench>, text: &str, dirty: bool, cx: &mut VisualTestContext) {
    w.update_in(cx, |w, window, _| {
        assert!(w.editor_focus.is_focused(window));
        let editor = w.editors.active().unwrap();
        assert_eq!(editor.document().lines.join("\n"), text);
        assert_eq!(editor.is_dirty(), dirty);
    });
}

#[gpui::test]
fn preview_d29_kill_closes_only_the_active_terminal_and_returns_focus(app: &mut TestAppContext) {
    let (w, cx) = editor(app);
    run(&w, "workbench.action.terminal.new", cx);
    let first = w.read_with(cx, |w, _| w.terminal_view.active_instance_id().unwrap());
    run(&w, "workbench.action.terminal.split", cx);
    let second = w.read_with(cx, |w, _| w.terminal_view.active_instance_id().unwrap());
    assert_ne!(first, second);
    run(&w, "workbench.action.terminal.kill", cx);
    w.update_in(cx, |w, window, _| {
        assert_eq!(w.terminal_view.group_instances(), vec![vec![first]]);
        assert!(w.terminal_view.focus.is_focused(window));
        assert!(w.terminal_view_visible());
    });
    cx.simulate_keystrokes(&primary_keys("secondary-j"));
    assert!(!w.read_with(cx, |w, _| w.terminal_view_visible()));
    run(&w, "workbench.action.terminal.focus", cx);
    assert_eq!(w.read_with(cx, |w, _| w.terminal_view.active_instance_id()), Some(first));
    run(&w, "workbench.action.terminal.kill", cx);
    assert!(w.read_with(cx, |w, _| w.terminal_view.group_instances().is_empty()));
    check_editor(&w, "", false, cx);
    run(&w, "workbench.action.terminal.kill", cx);
    cx.simulate_keystrokes("x");
    check_editor(&w, "x", true, cx);
}

#[gpui::test]
fn preview_d43_palette_arrows_move_the_choice_without_editing(app: &mut TestAppContext) {
    let (w, cx) = editor(app);
    cx.simulate_keystrokes(&primary_keys("secondary-shift-p"));
    let choice = |cx: &mut VisualTestContext| {
        w.update_in(cx, |w, window, _| {
            assert!(w.quick_inputs.focus.is_focused(window));
            let input = w.quick_inputs.current().unwrap();
            assert_eq!(input.input_box.value, ">");
            input.focused.unwrap()
        })
    };
    let first = choice(cx);
    cx.simulate_keystrokes("down");
    assert_ne!(choice(cx), first);
    cx.simulate_keystrokes("up");
    assert_eq!(choice(cx), first);
    cx.simulate_keystrokes("escape x");
    check_editor(&w, "x", true, cx);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn preview_d46_project_opens_recent_and_tracks_workspace_scm(app: &mut TestAppContext) {
    use crate::recently_opened::{self, Kind};
    use config::workspace::{Workspace, WorkspaceFolder};
    use serde_json::json;

    let root = std::env::temp_dir().join(format!("jde-preview-d46-{}", std::process::id()));
    let (a, b) = (root.join("client"), root.join("server"));
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    let (w, cx) = open(Some(a.clone()), &stores(), app);
    cx.simulate_resize(size(px(1600.), px(900.)));
    w.update(cx, |w, cx| {
        let workspace = Workspace {
            file: Some(root.join(format!("{}.code-workspace", "Длинное имя проекта ".repeat(5)))),
            folders: vec![
                WorkspaceFolder::file(a.clone(), "Client".into()),
                WorkspaceFolder::file(b.clone(), "Server".into()),
            ],
            transient: false,
        };
        w.folder = Some(crate::explorer::FileTree::new(workspace, w.settings.clone()));
        recently_opened::add(&mut w.shared_storage.lock().unwrap(), vec![recently_opened::entry(Kind::Folder, &b, None)]);
        cx.notify();
    });
    cx.run_until_parked();
    let project = cx.debug_bounds("jde-title-project").unwrap();
    assert!(project.size.width > px(0.) && project.size.width <= px(244.));
    assert!(cx.debug_bounds("jde-title-branch").is_none());
    cx.simulate_click(project.center(), Modifiers::none());
    cx.run_until_parked();
    w.update_in(cx, |w, window, _| {
        assert!(w.quick_inputs.focus.is_focused(window));
        assert!(w.quick_inputs.current().unwrap().rows.iter().any(|row| row.item.label == "server"));
    });
    cx.simulate_keystrokes("escape");
    w.update_in(cx, |w, window, cx| {
        let input = json!({"scheme":"vscode-scm", "path":"git/scm0/input"});
        let register = [
            json!(0),
            json!(null),
            json!("git"),
            json!("Git"),
            json!({"scheme":"file","path":b}),
            json!(null),
            input,
        ];
        drop(w.handle_scm_request("$registerSourceControl", &register, window, cx));
        let status = json!({"statusBarCommands": [{"id":"git.checkout","title":"$(git-branch) feature/сервер"}]});
        drop(w.handle_scm_request("$updateSourceControl", &[json!(0), status], window, cx));
    });
    cx.run_until_parked();
    let project = cx.debug_bounds("jde-title-project").unwrap();
    let branch = cx.debug_bounds("jde-title-branch").unwrap();
    assert!(project.right() <= branch.left());
    w.update_in(cx, |w, window, cx| {
        drop(w.handle_scm_request("$unregisterSourceControl", &[json!(0)], window, cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("jde-title-branch").is_none());
    fs::remove_dir(&a).unwrap();
    fs::remove_dir(&b).unwrap();
    fs::remove_dir(&root).unwrap();
}

#[gpui::test]
fn preview_d62_edit_and_undo_restore_clean_file_without_writing(app: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("jde-preview-d62-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("example.txt");
    fs::write(&path, "original").unwrap();
    let (w, cx) = open(Some(dir.clone()), &stores(), app);
    w.update_in(cx, |w, window, cx| w.open_file(path.clone(), true, window, cx));
    cx.run_until_parked();
    check_editor(&w, "original", false, cx);
    cx.simulate_keystrokes("x");
    check_editor(&w, "xoriginal", true, cx);
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    cx.simulate_keystrokes(&primary_keys("secondary-z"));
    check_editor(&w, "original", false, cx);
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[gpui::test]
fn preview_d81_escape_returns_from_profiles_without_closing_dirty_editor(app: &mut TestAppContext) {
    let (w, cx) = editor(app);
    cx.simulate_keystrokes("x");
    check_editor(&w, "x", true, cx);
    let button = w.read_with(cx, |w, cx| w.drawn_action_bar_item_bounds("global-activity", "profiles", cx));
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(w.update_in(cx, |w, window, _| w.modal_group_open() && w.profiles_editor_focused(window)));
    cx.simulate_keystrokes("escape");
    assert!(!w.read_with(cx, |w, _| w.modal_group_open()));
    check_editor(&w, "x", true, cx);
    cx.simulate_keystrokes("escape y");
    check_editor(&w, "xy", true, cx);
}

#[gpui::test]
fn preview_d84_palette_tab_cycles_to_close_and_back_without_executing(app: &mut TestAppContext) {
    let (w, cx) = editor(app);
    cx.simulate_keystrokes("f1 a tab");
    assert!(w.update_in(cx, |w, window, _| w.quick_inputs.palette_close.is_focused(window)));
    cx.simulate_keystrokes("shift-tab");
    w.update_in(cx, |w, window, _| {
        assert!(w.quick_inputs.focus.is_focused(window));
        assert_eq!(w.quick_inputs.current().unwrap().input_box.value, ">a");
    });
    cx.simulate_keystrokes("shift-tab enter");
    assert!(w.read_with(cx, |w, _| w.quick_inputs.current().is_none()));
    check_editor(&w, "", false, cx);
    cx.simulate_keystrokes("f1 tab escape x");
    check_editor(&w, "x", true, cx);
}

// The native Mac application menu remains installed. Drive the in-window copy by mouse and keyboard.
#[cfg(target_os = "macos")]
#[gpui::test]
fn preview_file_menu_opens_recent_and_saves_the_active_editor(app: &mut TestAppContext) {
    use crate::menus::MenuAction;
    use crate::recently_opened::{self, Kind};
    let dir = std::env::temp_dir().join(format!("jde-preview-file-menu-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("example.txt");
    fs::write(&path, "original").unwrap();
    let (w, cx) = open(Some(dir.clone()), &stores(), app);
    cx.simulate_resize(size(px(1440.), px(900.)));
    w.update_in(cx, |w, window, cx| {
        w.open_file(path.clone(), true, window, cx);
        let mut storage = w.shared_storage.lock().unwrap();
        recently_opened::add(&mut storage, vec![recently_opened::entry(Kind::Folder, &dir, None)]);
        w.recently_opened = recently_opened::load(&mut storage);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("x");
    check_editor(&w, "xoriginal", true, cx);
    let button = cx.debug_bounds("menubar-0").unwrap();
    assert_eq!(button.center().y, px(24.));
    assert_eq!(cx.debug_bounds("titlebar").unwrap().size.height, px(48.));
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    let steps = w.read_with(cx, |w, _| {
        let menu = w.context_menu.as_ref().unwrap();
        assert!(menu.menubar);
        let actions = &menu.levels[0].actions;
        let command = |id: &str| actions.iter().position(|a| matches!(a, MenuAction::Command { id: key, enabled: true, .. } if key == id)).unwrap_or_else(|| panic!("missing or disabled {id}"));
        for id in ["workbench.action.files.newUntitledFile", "workbench.action.files.openFileFolder", "workbench.action.files.openFolder",
                   "workbench.action.openWorkspace", "workbench.action.files.saveAs", "saveAll"] {
            command(id);
        }
        assert!(actions.iter().any(|a| matches!(a, MenuAction::Submenu { actions, .. } if actions.iter().any(|a|
            matches!(a, MenuAction::Command { id, .. } if id == "openRecentMenuEntry/0")))));
        assert_eq!(recently_opened::path(&w.menubar_focus.recent[0]).as_deref(), Some(dir.as_path()));
        let index = command("workbench.action.files.save");
        actions[..=index].iter().filter(|a| matches!(a, MenuAction::Command { enabled: true, .. } | MenuAction::Submenu { .. })).count()
    });
    cx.simulate_keystrokes(&format!("{}enter", "down ".repeat(steps)));
    cx.run_until_parked();
    check_editor(&w, "xoriginal", false, cx);
    assert_eq!(fs::read_to_string(&path).unwrap(), "xoriginal");
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn preview_menus_fit_between_traffic_lights_and_search_and_restore_focus(app: &mut TestAppContext) {
    let (w, cx) = editor(app);
    for width in [1920., 1440., 1201., 1152., 900., 700., 540., 400.] {
        cx.simulate_resize(size(px(width), px(720.)));
        cx.run_until_parked();
        let first = cx.debug_bounds("menubar-0").unwrap();
        let center = cx.debug_bounds("command-center-label").unwrap();
        assert!(first.left() >= px(88.));
        let mut last = first;
        for id in ["menubar-1", "menubar-2", "menubar-3", "menubar-4", "menubar-5"] {
            let Some(item) = cx.debug_bounds(id) else { break };
            assert!(last.right() <= item.left());
            last = item;
        }
        assert!(last.right() <= center.left(), "overlap at {width}");
        if let Some(project) = cx.debug_bounds("jde-title-project") {
            assert!(last.right() <= project.left() && project.right() <= center.left());
        }
        cx.simulate_click(last.center(), Modifiers::none());
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            let menu = w.context_menu.as_ref().unwrap();
            assert!(menu.levels[0].actions.iter().all(|a| matches!(a, crate::menus::MenuAction::Submenu { .. })));
        });
        cx.simulate_keystrokes("right escape");
        cx.run_until_parked();
        check_editor(&w, "", false, cx);
    }
    cx.simulate_resize(size(px(900.), px(270.)));
    cx.run_until_parked();
    let file = cx.debug_bounds("menubar-0").unwrap();
    cx.simulate_click(file.center(), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    let panel = cx.debug_bounds("context-menu-0").unwrap();
    assert!(panel.top() >= px(0.) && panel.bottom() <= px(270.));
    w.read_with(cx, |w, _| {
        let level = &w.context_menu.as_ref().unwrap().levels[0];
        let scroll = level.scroll.get().unwrap();
        assert!(scroll.offset().y < px(0.));
        let item = scroll.bounds_for_item(level.focused.unwrap()).unwrap();
        // ScrollHandle stores the layout bounds before applying its content offset.
        let dy = scroll.offset().y;
        assert!(item.top() + dy >= panel.top() && item.bottom() + dy <= panel.bottom(),
            "selected row {item:?}, scroll {dy:?}, visible panel {panel:?}");
    });
    cx.simulate_keystrokes("escape");
    check_editor(&w, "", false, cx);
}
