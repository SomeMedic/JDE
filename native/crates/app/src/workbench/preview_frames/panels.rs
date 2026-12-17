//! One isolated Orbit workspace, the real Find, Settings and SCM views and one
//! conflict driven through Save → Compare → Cancel → Load From Disk.
#![cfg(feature = "screenshot")]

use super::*;
use super::super::search_view::RowKey;
use crate::terminal::ShellLaunchConfig;

const LOCAL: &str = r#"use crate::clock::{Epoch, Waypoint};
use crate::physics::{Engine, Vector3};

/// Планирование манёвра для выхода на орбиту станции.
#[derive(Debug, Clone)]
pub struct FlightPlan {
    pub target: Waypoint,
    pub engine: Engine,
    pub tolerance: f64,
}

impl FlightPlan {
    /// Возвращает импульс для следующей коррекции курса.
    pub fn next_burn(&self, state: Epoch) -> Option<Vector3> {
        let offset = self.target.position - state.position;
        let distance = offset.length();
        let braking = state.braking_distance();
        let remaining = distance - braking;

        if remaining <= self.tolerance {
            return None;
        }

        let thrust = self.engine.thrust(remaining);
        Some(offset.normalize() * thrust)
    }
}
"#;

#[test]
#[ignore = "macOS Metal, packaged JDE_TEST_APP_ROOT and a fresh JDE_TEST_FRAMES directory"]
fn capture_panels_acceptance() {
    let path = |name| PathBuf::from(std::env::var_os(name).expect(name));
    let root = path("JDE_TEST_APP_ROOT");
    let output = path("JDE_TEST_FRAMES");
    std::fs::create_dir(&output).unwrap();
    let folder = output.join("Orbit");
    for name in ["src/mission", "tests", "web"] {
        std::fs::create_dir_all(folder.join(name)).unwrap();
    }
    let flight = folder.join("src/mission/flight.rs");
    let initial = LOCAL.replace("thrust(remaining)", "thrust(distance)");
    let disk = initial.replace("braking_distance()", "braking_distance() * 1.2");
    let samples = [
        ("README.md", "# Orbit\n\nFlightPlan and route simulation.\n"),
        ("web/client.ts", "interface FlightPlan { target: string }\nconst route: FlightPlan = { target: 'Luna' };\n"),
        ("tests/navigation.rs", "use orbit::FlightPlan;\nfn route() -> FlightPlan {\n    FlightPlan::default()\n}\n"),
        ("src/mission/mod.rs", "pub use flight::FlightPlan;\npub fn launch(plan: FlightPlan) -> FlightPlan { plan }\n"),
        ("src/mission/flight.rs", initial.as_str()),
    ];
    for (name, body) in samples {
        std::fs::write(folder.join(name), body).unwrap();
    }
    crate::product::load(&root, true);
    if crate::product::is_stable() {
        config::registry::use_stable_quality();
    }
    let locale = "ru";
    exthost::language_packs::set_nls(exthost::language_packs::resolve_nls(locale));
    crate::languages::set_app_root(&root);
    let extensions = crate::scan_system_extensions(&root).unwrap();
    let described = extensions.iter().map(|e| (e.id.as_str(), &*e.description)).collect::<Vec<_>>();
    let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_text_system(), Arc::new(()), gpui_platform::current_headless_renderer);
    cx.update(|app| crate::preview::register_fonts(crate::preview::load_fonts(&root).unwrap(), app));
    let (width, height) = (1440., 900.);
    let workspace = Workspace::folder(folder.clone());
    let settings = Settings::load(Registry::with_extensions(&described), output.join("User"), Some(workspace.clone()));
    let files = crate::settings_file_icons(&extensions, &settings).unwrap();
    let icons = crate::product_icons::settings_product_icons(&extensions, &settings);
    let theme = crate::theme::load_theme(&extensions, "JDE Moon Dust").unwrap();
    let handle = cx.open_window(size(px(width), px(height)), |window, cx| cx.new(|cx| {
        let mut w = Workbench::new(theme, root.clone(), Some(workspace), Languages::new(&extensions), Arc::new(Mutex::new(settings)), HostSync::new(std::sync::mpsc::channel().0), cx);
        w.color_themes = crate::theme::color_themes(&extensions).unwrap();
        w.file_icons = files;
        w.product_icons = icons;
        w.load_keybindings(crate::keybindings::default_keybindings(&extensions), output.join("User/keybindings.json"));
        w.set_command_palette_menu(crate::command_palette::menu(&extensions));
        w.menus.extend(crate::menus::extension_menus(&extensions));
        w.command_icons = crate::menus::command_icons(&extensions);
        w.submenu_icons = crate::menus::submenu_icons(&extensions);
        let registered = [json!(0), json!(null), json!("git"), json!("Git"), json!({"scheme":"file","path":folder}), json!(null), json!({"scheme":"vscode-scm","path":"git/scm0/input"})];
        w.handle_scm_request("$registerSourceControl", &registered, window, cx);
        w.handle_scm_request("$updateSourceControl", &[json!(0), json!({"count":0,"statusBarCommands":[{"id":"git.checkout","title":"$(git-branch) main"}]})], window, cx);
        w.handle_scm_request("$registerGroups", &[json!(0), json!([[2, "workingTree", "Изменения", {}, false]]), json!([])], window, cx);
        for (name, _) in samples {
            w.open_file(folder.join(name), true, window, cx);
        }
        w.add_terminal(ShellLaunchConfig { name: Some("zsh".into()), cwd: folder.clone(), extension_pty: true, ..Default::default() }, None, window, cx);
        w.show_terminal_tab(window, cx);
        let id = w.terminal_view.group_instances()[0][0];
        w.terminal_data(id, "orbit ❯ cargo check\r\n    Finished dev profile\r\norbit ❯ ".as_bytes(), window, cx);
        w.editor_focus.focus(window, cx);
        w
    })).unwrap();
    let capture = |suffix: &str, cx: &mut HeadlessAppContext| {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(handle.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            }).unwrap();
        }
        cx.advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        let image = cx.capture_screenshot(handle.into()).unwrap();
        assert_eq!(image.dimensions(), (width as u32 * 2, height as u32 * 2));
        image.save(output.join(format!("{suffix}.png"))).unwrap();
    };
    cx.run_until_parked();
    cx.update(|cx| handle.update(cx, |w, window, cx| {
        w.capture_search_stage("results", 0., window, cx);
        let result = &w.search.result;
        assert_eq!((result.file_count(), result.count()), (5, 11));
        let found = result.files.iter().find(|f| f.path == flight).unwrap();
        assert_eq!(found.matches.len(), 2);
        let range = &found.matches[0].range;
        let key = RowKey::Match(flight.clone(), [range.start_line, range.start_column, range.end_line, range.end_column]);
        w.search_row_clicked(&key, 1, gpui::Modifiers::none(), window, cx);
        assert_eq!(w.search.focused.as_ref(), Some(&key));
    }).unwrap());
    capture("F038", &mut cx);

    cx.update(|cx| handle.update(cx, |w, window, cx| {
        w.capture_search_stage("off", 0., window, cx);
        w.execute_command("workbench.view.scm", vec![], window, cx);
        w.editor_focus.focus(window, cx);
        assert_eq!(w.editors.active().unwrap().document().path, flight);
        // Model replacement preserves the fixture's indentation and enters the normal undo history.
        w.update_model("file", &flight, LOCAL, false, cx);
        let editor = w.editors.active().unwrap();
        assert!(editor.is_dirty());
        assert_eq!(editor.document().lines.join("\n"), LOCAL);
    }).unwrap());
    std::fs::write(&flight, &disk).unwrap();
    cx.update(|cx| handle.update(cx, |w, window, cx| {
        w.execute_command("workbench.action.files.save", vec![], window, cx);
    }).unwrap());
    cx.run_until_parked();
    let check_dialog = |title: &str, labels: &[&str], cx: &mut HeadlessAppContext| {
        assert_eq!(std::fs::read_to_string(&flight).unwrap(), disk);
        cx.update(|cx| handle.update(cx, |w, _, _| {
            assert_eq!(w.dialogs.len(), 1);
            let dialog = &w.dialogs[0].dialog;
            assert_eq!(dialog.message, title);
            assert_eq!(dialog.cancel, Some(labels.len() - 1));
            assert_eq!(dialog.buttons.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(), labels);
            let local = w.editors.model("file", &flight).unwrap();
            assert!(local.is_dirty());
            assert_eq!(local.document().lines.join("\n"), LOCAL);
        }).unwrap());
    };
    check_dialog("Файл изменился на диске", &["Сравнить", "Перезаписать", "Отмена"], &mut cx);
    capture("F047", &mut cx);
    cx.update(|cx| handle.update(cx, |w, _, cx| w.close_custom_dialog(0, cx)).unwrap());
    cx.run_until_parked();
    let uri = cx.update(|cx| handle.update(cx, |w, window, cx| {
        assert!(w.dialogs.is_empty());
        assert_eq!(w.active_conflict_resolution_path(), Some(flight.as_path()));
        assert_eq!(w.editors.model("conflictResolution", &flight).unwrap().document().lines.join("\n"), disk);
        let local = w.editors.model("file", &flight).unwrap();
        assert_eq!(local.document().lines.join("\n"), LOCAL);
        let uri = local.document().uri();
        if w.terminal_view_visible() {
            w.execute_command("workbench.action.togglePanel", vec![], window, cx);
        }
        w.execute_command("workbench.action.toggleSidebarVisibility", vec![], window, cx);
        uri
    }).unwrap());
    capture("F046", &mut cx);
    for button in [1, 0] {
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            assert_eq!(w.active_conflict_resolution_path(), Some(flight.as_path()));
            w.execute_command("workbench.files.action.revertLocalChanges", vec![uri.clone()], window, cx);
        }).unwrap());
        check_dialog("Загрузить версию с диска?", &["Загрузить с диска", "Отмена"], &mut cx);
        if button == 1 {
            capture("F048", &mut cx);
        }
        cx.update(|cx| handle.update(cx, |w, _, cx| w.close_custom_dialog(button, cx)).unwrap());
        cx.run_until_parked();
    }
    assert_eq!(std::fs::read_to_string(&flight).unwrap(), disk);
    cx.update(|cx| handle.update(cx, |w, window, cx| {
        assert!(w.dialogs.is_empty() && w.editors.active_diff().is_none());
        let local = w.editors.active().unwrap();
        assert!(!local.is_dirty());
        assert_eq!(local.document().lines.join("\n"), disk);
        w.execute_command("workbench.view.scm", vec![], window, cx);
        let provider = w.scm.model.provider(0).expect("Git provider");
        assert_eq!(provider.id, "git");
        assert_eq!(provider.count(), 0);
        assert_eq!(provider.groups.len(), 1);
        assert!(provider.groups[0].resources.is_empty());
        if !w.terminal_view_visible() {
            w.execute_command("workbench.action.togglePanel", vec![], window, cx);
        }
        w.editor_focus.focus(window, cx);
    }).unwrap());
    capture("F049", &mut cx);

    cx.update(|cx| handle.update(cx, |w, window, cx| {
        if w.terminal_view_visible() {
            w.execute_command("workbench.action.togglePanel", vec![], window, cx);
        }
        w.execute_command("workbench.view.explorer", vec![], window, cx);
        w.open_settings_editor(Some("полёт к комете".into()), None, window, cx);
        assert!(w.settings_editor.open && w.settings_editor.search_focus.is_focused(window));
        assert_eq!(w.settings_editor.search.value, "полёт к комете");
        assert!(w.preview_settings_no_matches());
    }).unwrap());
    capture("F055", &mut cx);
    cx.update(|cx| handle.update(cx, |w, window, cx| {
        w.execute_command("settings.action.clearSearchResults", vec![], window, cx);
    }).unwrap());
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|cx| handle.update(cx, |w, _, _| {
        assert!(w.settings_editor.search.value.is_empty());
        assert!(!w.preview_settings_no_matches());
    }).unwrap());
    for (frame, topic, key) in [
        ("F056", "terminal", "terminal.integrated.fontSize"),
        ("F057", "files", "files.autoSave"),
        ("F058", "git", "git.enableSmartCommit"),
    ] {
        cx.update(|cx| handle.update(cx, |w, window, cx| w.select_preview_setting(topic, key, window, cx)).unwrap());
        capture(frame, &mut cx);
    }
    cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
}
