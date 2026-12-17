//! Exercise real PTYs and the same workbench task, theme and editor paths as the window.
//! Only the outer PTY pump is manual: a reader thread cannot wake GPUI's test executor.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use config::registry::Registry;
use config::service::Settings;
use ghostty_vt::{Column, Line, Point, Scroll};
use gpui::{Entity, VisualTestContext, px, size};
use serde_json::json;

use super::{ShellLaunchConfig, TerminalInstance, TerminalView, Workbench};
use crate::tasks::configuration::Task;
use crate::workbench::themes::SettingTarget;

fn session(dir: &Path, name: &str) -> ShellLaunchConfig {
    // Stay alive, keep enough short lines for independent scroll positions, and
    // answer subsequent input with a prefix that cannot be mistaken for PTY echo.
    let script = format!(
        "i=0; while [ \"$i\" -lt 100 ]; do echo {name}-$i; i=$((i + 1)); done; \
         echo {name}-ready; while IFS= read -r line; do echo {name}:\"$line\"; done"
    );
    ShellLaunchConfig {
        executable: "/bin/sh".into(),
        args: vec!["-c".into(), script],
        cwd: dir.to_owned(),
        env: HashMap::from([("PATH".into(), "/usr/bin:/bin".into())]),
        ..Default::default()
    }
}

fn line(instance: &TerminalInstance, row: i32) -> String {
    (0..instance.term.columns()).map(|col| instance.term.cell(Point::new(Line(row), Column(col))).c).collect::<String>().trim_end().to_owned()
}

fn has_line(view: &TerminalView, id: u32, text: &str) -> bool {
    let instance = view.instance(id).expect("live terminal");
    (0..instance.term.screen_lines() as i32).any(|row| line(instance, row) == text)
}

fn pump_until(workbench: &Entity<Workbench>, cx: &mut VisualTestContext, until: impl Fn(&TerminalView) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let ready = workbench.update_in(cx, |workbench, window, cx| {
            let mut batches = Vec::new();
            for (&id, receiver) in workbench.terminal_view.test_pty_events.as_mut().unwrap() {
                let events: Vec<_> = std::iter::from_fn(|| receiver.try_recv().ok()).take(4).collect();
                if !events.is_empty() {
                    batches.push((id, events));
                }
            }
            for (id, events) in batches {
                workbench.terminal_events(id, events, window, cx);
            }
            until(&workbench.terminal_view)
        });
        cx.run_until_parked();
        if ready {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for PTY output");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn split_ptys_survive_build_and_editor_changes(cx: &mut gpui::TestAppContext) {
    let dir = std::env::temp_dir().join(format!("jde-pty-{}", exthost::main_thread_storage::generate_uuid()));
    std::fs::create_dir_all(dir.join("User")).unwrap();
    let first = dir.join("a.txt");
    let second = dir.join("b.txt");
    std::fs::write(&first, "").unwrap();
    std::fs::write(&second, "on disk").unwrap();
    std::fs::write(dir.join("Makefile"), "all:\n\t@cp b.txt build.txt\n\t@echo built\n").unwrap();

    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let extensions = [exthost::scan::scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()];
    let theme = crate::theme::load_theme(&extensions, "Dark Modern").unwrap();
    let settings = Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), dir.join("User"), None)));
    let (workbench, cx) = cx.add_window_view(|window, cx| {
        let host = crate::host_sync::HostSync::new(std::sync::mpsc::channel().0);
        let mut workbench = Workbench::new(theme, app_root, None, crate::languages::Languages::new(&[]), settings, host, cx);
        workbench.color_themes = crate::theme::color_themes(&extensions).unwrap();
        workbench.terminal_view.test_pty_events = Some(HashMap::new());
        workbench.open_file(first.clone(), true, window, cx);
        workbench
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    cx.simulate_input("unsaved");
    let [left, right] = workbench.update_in(cx, |workbench, window, cx| {
        assert!(workbench.editors.active().unwrap().is_dirty());
        let left = workbench.add_terminal(session(&dir, "left"), None, window, cx);
        let right = workbench.add_terminal(session(&dir, "right"), Some(left), window, cx);
        workbench.show_terminal_tab(window, cx);
        [left, right]
    });
    cx.run_until_parked();
    pump_until(&workbench, cx, |view| has_line(view, left, "left-ready") && has_line(view, right, "right-ready"));

    // Block the build on a line of input instead of guessing how long the UI changes take.
    let task = Task {
        id: "build".into(),
        label: "Build".into(),
        name: "Build".into(),
        group: Some(json!({"_id": "build"})),
        definition: json!({"type": "process", "_key": "build"}),
        execution: Some(json!({"process": "/bin/sh", "args": ["-c", "echo building; read -r answer && test \"$answer\" = go && exec /usr/bin/make -s all"]})),
        presentation: json!({"reveal": 3, "focus": false, "echo": false, "showReuseMessage": false}),
        workspace_folder: Some(dir.clone()),
        ..Default::default()
    };
    let (before, build, mut completion) = workbench.update_in(cx, |workbench, window, cx| {
        let before = [(left, 11), (right, 23)].map(|(id, offset)| {
            let instance = workbench.terminal_view.instance_mut(id).unwrap();
            instance.scroll(Scroll::Delta(offset));
            assert_eq!(instance.term.display_offset(), offset as usize);
            (instance.pid.unwrap(), instance.term.columns(), line(instance, -offset))
        });
        let completion = workbench.run_task(task.clone(), window, cx);
        let build = workbench.task_terminal(&task).expect("started build");
        (before, build, completion)
    });
    pump_until(&workbench, cx, |view| has_line(view, build, "building"));
    workbench.update_in(cx, |workbench, window, cx| {
        assert!(workbench.terminal_view.focus.is_focused(window));
        assert_eq!(workbench.terminal_view.active_instance_id(), Some(right));
        assert_eq!(workbench.terminal_view.group_instances(), [vec![left, right], vec![build]]);
        workbench.set_color_theme("Light Modern", SettingTarget::Preview, cx);
        assert_eq!(workbench.theme.settings_id, "Light Modern");
    });
    cx.run_until_parked();
    workbench.update_in(cx, |workbench, window, cx| {
        assert!(workbench.terminal_view.focus.is_focused(window));
        workbench.open_file(second.clone(), true, window, cx);
        workbench.set_model_language("file", &second, "rust", cx);
    });
    cx.run_until_parked();
    #[cfg(feature = "jde-preview")]
    for locale in ["ru", "en"] {
        workbench.update_in(cx, |workbench, window, cx| {
            workbench.apply_preview_locale(Some(locale), window, cx).unwrap();
            assert_eq!(crate::nls::is_russian(), locale == "ru");
            assert!(workbench.editor_focus.is_focused(window));
        });
        cx.run_until_parked();
    }
    cx.simulate_resize(size(px(1080.), px(790.)));
    cx.run_until_parked();
    workbench.update_in(cx, |workbench, window, cx| {
        assert!(workbench.editor_focus.is_focused(window));
        let active = workbench.editors.active().unwrap().document();
        assert_eq!(active.path, second);
        assert_eq!(active.language_id, "rust");
        drop(active);
        // Hiding and restoring the panel must keep the split and its selected pane.
        if cfg!(feature = "jde-preview") {
            workbench.execute_command("workbench.action.terminal.toggleTerminal", Vec::new(), window, cx);
            assert!(!workbench.terminal_view_visible());
            assert!(workbench.editor_focus.is_focused(window));
        }
    });
    cx.run_until_parked();
    workbench.update_in(cx, |workbench, window, cx| {
        workbench.execute_command("workbench.action.terminal.toggleTerminal", Vec::new(), window, cx);
        assert!(workbench.terminal_view_visible());
        assert!(workbench.terminal_view.focus.is_focused(window));
        workbench.terminal_view.instance_mut(build).unwrap().send_text("go", true);
    });
    pump_until(&workbench, cx, |view| view.instance(build).unwrap().exit_code.is_some());
    assert_eq!(completion.try_recv().unwrap(), Some(Some(0)));
    assert_eq!(std::fs::read_to_string(dir.join("build.txt")).unwrap(), "on disk");
    workbench.update_in(cx, |workbench, window, _| {
        let view = &mut workbench.terminal_view;
        assert!(view.focus.is_focused(window));
        assert_eq!(view.active_instance_id(), Some(right));
        assert_eq!(view.group_instances(), [vec![left, right], vec![build]]);
        assert!(has_line(view, build, "built"));
        for (id, (pid, columns, top)) in [left, right].into_iter().zip(&before) {
            let instance = view.instance_mut(id).unwrap();
            assert_eq!(instance.pid, Some(*pid));
            assert_eq!(instance.exit_code, None);
            assert_ne!(instance.term.columns(), *columns);
            assert!(instance.term.display_offset() > 0);
            assert_eq!(line(instance, -(instance.term.display_offset() as i32)), *top);
            instance.send_text(if id == left { "alpha" } else { "beta" }, true);
        }
    });
    pump_until(&workbench, cx, |view| has_line(view, left, "left:alpha") && has_line(view, right, "right:beta"));
    #[cfg(feature = "jde-preview")]
    for (command, stacked) in [
        ("workbench.action.positionPanelRight", true),
        ("workbench.action.positionPanelLeft", true),
        ("workbench.action.positionPanelBottom", false),
    ] {
        workbench.update_in(cx, |w, window, cx| drop(w.execute_command(command, Vec::new(), window, cx)));
        cx.run_until_parked();
        workbench.read_with(cx, |w, _| {
            let view = &w.terminal_view;
            let (a, b) = (view.pane_bounds[&left], view.pane_bounds[&right]);
            if stacked {
                assert!(a.bottom() <= b.top() && a.left() == b.left() && a.size.width > px(140.), "{command}: {a:?} {b:?}");
            } else {
                assert!(a.right() <= b.left() && a.top() == b.top(), "{command}: {a:?} {b:?}");
            }
            for (id, (pid, _, _)) in [left, right].into_iter().zip(&before) {
                let terminal = view.instance(id).unwrap();
                assert_eq!(terminal.pid, Some(*pid));
                assert_eq!(terminal.exit_code, None);
            }
            assert_eq!(view.active_instance_id(), Some(right));
        });
    }
    workbench.update_in(cx, |workbench, window, cx| {
        let dirty = workbench.editors.model("file", &first).unwrap();
        assert!(dirty.is_dirty());
        assert_eq!(dirty.document().lines.join("\n"), "unsaved");
        if cfg!(feature = "jde-preview") {
            workbench.execute_command("workbench.action.terminal.toggleTerminal", Vec::new(), window, cx);
            assert!(!workbench.terminal_view_visible());
            assert!(workbench.editor_focus.is_focused(window));
        }
        for id in [build, left, right] {
            workbench.kill_terminal(id, window, cx);
        }
    });
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "");
    std::fs::remove_dir_all(dir).unwrap();
}
