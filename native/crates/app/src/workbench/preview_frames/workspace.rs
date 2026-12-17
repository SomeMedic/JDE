//! The Orbit workspace in the gallery, through the packaged workbench and GPUI's
//! normal input path. Only the extension responses and the PTY stream are fixtures.

use super::*;
use crate::{
    editor::{Position, Selection},
    terminal::ShellLaunchConfig,
    workbench::{explorer_actions::EXPLORER_ROW_HEIGHT, problems_view::MARKERS_CONTAINER_ID, themes::SettingTarget},
};
use gpui::{InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point};
use std::fs;

const FLIGHT: &str = r#"use crate::mission::{Telemetry, Waypoint};
use crate::physics::{Engine, Vector3};

/// План манёвра для выхода на орбиту станции.
#[derive(Debug, Clone)]
pub struct FlightPlan {
    pub target: Waypoint,
    pub engine: Engine,
    pub tolerance: f64,
}

impl FlightPlan {
    /// Возвращает импульс для следующей коррекции курса.
    pub fn next_burn(&self, state: &Telemetry) -> Option<Vector3> {
        let offset = self.target.position - state.position;
        let distance = offset.length();
        let tolerance = self.tolerance.max(0.01);
        if distance <= self.tolerance {
            log::debug!("Цель достигнута");
            return None;
        }
        let direction = offset.normalize();
        let thrust = self.engine.thrust_at(distance);
        Some(direction * thrust)
    }
}
"#;

fn test_output(compact: bool) -> String {
    let branch = if compact { "feature/mission…" } else { "main" };
    let prompt = format!("\x1b[36morbit \x1b[35m{branch} \x1b[32m❯\x1b[0m ");
    let run = if compact {
        "cargo test\r\nrunning 128 tests\r\ntest mission::flight::next_burn ... \x1b[32mok\x1b[0m\r\ntest mission::flight::coast ... \x1b[32mok\x1b[0m\r\ntest result: \x1b[32mok. 128 passed; 0 failed\x1b[0m; 0 ignored"
    } else {
        "cargo test --test navigation\r\nrunning 3 tests\r\ntest approaches_station ... \x1b[32mok\x1b[0m\r\ntest stops_within_tolerance ... \x1b[32mok\x1b[0m\r\ntest corrects_orbital_drift ... \x1b[32mok\x1b[0m\r\ntest result: \x1b[32mok. 3 passed; 0 failed\x1b[0m; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s"
    };
    format!("{prompt}{run}\r\n{prompt}")
}

#[test]
#[ignore = "macOS Metal, packaged JDE_TEST_APP_ROOT and a fresh JDE_TEST_FRAMES directory"]
fn capture_workspace_acceptance() {
    let root = PathBuf::from(std::env::var_os("JDE_TEST_APP_ROOT").unwrap());
    let output = PathBuf::from(std::env::var_os("JDE_TEST_FRAMES").unwrap());
    fs::create_dir(&output).unwrap();
    crate::product::load(&root, true);
    if crate::product::is_stable() {
        config::registry::use_stable_quality();
    }
    let locale = std::env::var("JDE_TEST_LOCALE").unwrap_or_else(|_| "ru".into());
    exthost::language_packs::set_nls(exthost::language_packs::resolve_nls(&locale));
    crate::languages::set_app_root(&root);
    let extensions = crate::scan_system_extensions(&root).unwrap();
    let described = extensions.iter().map(|e| (e.id.as_str(), &*e.description)).collect::<Vec<_>>();
    let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_text_system(), Arc::new(()), gpui_platform::current_headless_renderer);
    cx.update(|app| crate::preview::register_fonts(crate::preview::load_fonts(&root).unwrap(), app));

    for (width, height, compact) in [(1440., 900., false), (1152., 720., true)] {
        // A theme chosen in one window must never seed the next scenario, or touch a real profile.
        let fixture = output.join(if compact { "compact" } else { "large" });
        let user = fixture.join("User");
        fs::create_dir_all(&user).unwrap();
        let mut defaults = json!({"workbench.reduceMotion":"off","explorer.compactFolders":false,"jde.winter.snow":true});
        let service_motion = std::env::var("JDE_TEST_SERVICE_MOTION").ok();
        let reduced = service_motion.as_deref() == Some("reduced");
        if reduced {
            defaults["workbench.reduceMotion"] = json!("on");
        }
        if std::env::var_os("JDE_TEST_LARGE_UI").is_some() {
            defaults["jde.ui.fontFamily"] = json!(".SystemUIFont");
            defaults["jde.ui.fontSize"] = json!(18);
        }
        if let Ok(font) = std::env::var("JDE_TEST_UI_FAMILY") {
            defaults["jde.ui.fontFamily"] = json!(font);
        }
        if std::env::var_os("JDE_TEST_DETAILS").is_some() {
            defaults["window.autoDetectColorScheme"] = json!(false);
            defaults["window.autoDetectHighContrast"] = json!(false);
            // Exercise the inline delay in the full-size form and the collapsed version on a laptop.
            if !compact {
                defaults["files.autoSave"] = json!("afterDelay");
                defaults["files.autoSaveDelay"] = json!(1000);
                defaults["editor.formatOnSave"] = json!(true);
            }
        }
        fs::write(user.join("settings.json"), defaults.to_string()).unwrap();
        let folder = fixture.join("Orbit");
        for name in ["src/mission", "tests", "web", "assets"] {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
        let tests = if compact { "tests/flight.rs" } else { "tests/navigation.rs" };
        for file in ["web/client.ts", "web/app.tsx", "web/ui.test.ts", "web/theme.css", "src/mission/mod.rs", "src/mission/waypoint.rs",
            "src/mission/telemetry.rs", "build.py", "App.swift", "main.go", tests, ".gitignore", "package.json", "Cargo.toml", "Dockerfile", "README.md"] {
            fs::write(folder.join(file), "").unwrap();
        }
        let flight = folder.join("src/mission/flight.rs");
        let telemetry = folder.join("src/mission/telemetry.rs");
        fs::write(&flight, FLIGHT).unwrap();
        let workspace = Workspace::folder(folder.clone());
        let settings = Settings::load(Registry::with_extensions(&described), user.clone(), Some(workspace.clone()));
        let files = crate::settings_file_icons(&extensions, &settings).unwrap();
        let icons = crate::product_icons::settings_product_icons(&extensions, &settings);
        let theme = crate::theme::load_theme(&extensions, "JDE Moon Dust").unwrap();
        let selection = Selection { anchor: Position::new(21, 24), head: Position::new(21, 42) };
        let handle = cx.open_window(size(px(width), px(height)), |window, cx| cx.new(|cx| {
            let mut w = Workbench::new(theme, root.clone(), Some(workspace), Languages::new(&extensions), Arc::new(Mutex::new(settings)), HostSync::new(std::sync::mpsc::channel().0), cx);
            w.file_icons = files;
            w.product_icons = icons;
            w.load_keybindings(crate::keybindings::default_keybindings(&extensions), user.join("keybindings.json"));
            w.color_themes = crate::theme::color_themes(&extensions).unwrap();
            if compact {
                w.winter.seek_ms(Some(14_000));
                w.set_color_theme("JDE Evergreen", SettingTarget::Preview, cx);
            }
            let branch = if compact { "feature/mission-and-trajectory-control-in-space" } else { "main" };
            let registered = [json!(0), json!(null), json!("git"), json!("Git"), json!({"scheme":"file","path":folder}), json!(null), json!({"scheme":"vscode-scm","path":"git/scm0/input"})];
            w.handle_scm_request("$registerSourceControl", &registered, window, cx);
            w.handle_scm_request("$updateSourceControl", &[json!(0), json!({"count":3,"statusBarCommands":[{"id":"git.checkout","title":format!("$(git-branch) {branch}")}]})], window, cx);
            for file in ["build.py", "src/mission/flight.rs", if compact { tests } else { "web/app.tsx" }, "Cargo.toml", "src/mission/flight.rs"] {
                w.open_file(folder.join(file), true, window, cx);
            }
            let tree = w.folder.as_mut().unwrap();
            tree.expand(&folder.join("web"));
            tree.expand(&folder.join("tests"));
            tree.reveal(&flight);
            tree.set_selection(&flight);
            // Use an extension terminal to exercise xterm's real parser and layout without spawning a login shell.
            w.add_terminal(ShellLaunchConfig { name: Some("zsh".into()), cwd: folder.clone(), extension_pty: true, ..Default::default() }, None, window, cx);
            w.show_terminal_tab(window, cx);
            w.editors.active_mut().unwrap().set_selections(vec![selection]);
            w.editor_focus.focus(window, cx);
            w
        })).unwrap();

        let render = |cx: &mut HeadlessAppContext| {
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update_window(handle.into(), |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                }).unwrap();
            }
        };
        let frame = |cx: &mut HeadlessAppContext| {
            render(cx);
            let image = cx.capture_screenshot(handle.into()).unwrap();
            assert_eq!(image.dimensions(), (width as u32 * 2, height as u32 * 2));
            image
        };
        render(&mut cx);
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            assert_eq!(w.is_motion_reduced(), reduced);
            assert!(w.terminal_view_visible());
            assert_eq!(w.editors.active().unwrap().document().path, flight);
            assert!(!w.editors.active().unwrap().is_dirty());
            let id = w.terminal_view.group_instances()[0][0];
            w.terminal_data(id, test_output(compact).as_bytes(), window, cx);
            let terminal = w.terminal_view.instance_mut(id).unwrap();
            terminal.select_all();
            let text = terminal.selection_text().unwrap();
            terminal.term.clear_selection();
            assert!(text.contains(if compact { "128 passed" } else { "3 passed" }), "{text}");
            cx.notify();
        }).unwrap());

        #[cfg(feature = "screenshot")]
        if std::env::var_os("JDE_TEST_VISUAL_MATRIX").is_some() {
            use crate::notifications::Severity;
            use crate::workbench::dialog_view::{CustomDialog, DialogButton};
            let ru = locale == "ru";
            let local = |ru_label: &'static str, en_label: &'static str| if ru { ru_label } else { en_label };
            let capture = |name: &str, width, height, scale, cx: &mut HeadlessAppContext| {
                cx.update_window(handle.into(), |_, window, _| window.resize(size(px(width), px(height)))).unwrap();
                cx.simulate_window_scale_factor_change(handle.into(), scale);
                render(cx);
                std::thread::sleep(std::time::Duration::from_millis(340));
                render(cx);
                let image = cx.capture_screenshot(handle.into()).unwrap();
                assert_eq!(image.dimensions(), ((width * scale) as u32, (height * scale) as u32));
                image.save(output.join(format!("{name}-{width}.png"))).unwrap();
            };
            if std::env::var_os("JDE_TEST_NOTICES").is_some() {
                // Use the product's actual warning and actions. Braces in the
                // filename must survive formatting in either display language.
                let path = folder.join("navigation-{1}.txt");
                fs::write(&path, "step\n  waypoint\n".repeat(150_001)).unwrap();
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    w.open_file(path.clone(), false, window, cx);
                    let item = &w.notifications.model.items[0];
                    assert!(item.message.raw.starts_with(local("navigation-{1}.txt — большой файл.", "navigation-{1}.txt: tokenization")));
                    assert_eq!(item.primary[0].label, local("Больше не показывать", "Don't Show Again"));
                    assert_eq!(item.primary[1].label, local("Включить функции", "Forcefully Enable Features"));
                    drop(w.execute_command("notifications.showList", vec![], window, cx));
                    assert!(w.notifications.center_visible);
                }).unwrap());
                capture("large-file", 1152., 720., 1., &mut cx);
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    drop(w.execute_command("notifications.hideList", vec![], window, cx));
                    let timed_out = crate::nls::tr("Unable to resolve your shell environment in a reasonable time. Please review your shell configuration and restart.");
                    w.show_resolve_shell_env_error(timed_out.into(), window, cx);
                    let item = &w.notifications.model.items[0];
                    assert!(item.message.raw.starts_with(local("Истекло время ожидания", "Unable to resolve your shell environment")));
                    assert_eq!(item.primary[0].label, local("Перезапустить", "Restart"));
                    assert_eq!(item.primary[1].label, local("Настроить", "Configure"));
                    assert_eq!(item.primary[2].label, local("Подробнее", "Learn More"));
                    drop(w.execute_command("notifications.showList", vec![], window, cx));
                    assert!(w.notifications.center_visible);
                }).unwrap());
                capture("notices", 860., 550., 1., &mut cx);
                cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
                fs::remove_file(path).unwrap();
                return;
            }
            for &(id, code) in crate::theme::JDE_THEMES.iter() {
                cx.update(|cx| handle.update(cx, |w, _, cx| {
                    w.winter.seek_ms(Some(14_000));
                    w.set_color_theme(id, SettingTarget::Preview, cx);
                    assert_eq!(w.theme.settings_id, id);
                    assert_eq!(w.editors.active().unwrap().document().path, flight);
                    assert!(w.terminal_view_visible());
                }).unwrap());
                capture(code, 1152., 720., 2., &mut cx);
            }
            cx.update(|cx| handle.update(cx, |w, _, cx| {
                w.restore_color_theme(cx);
                w.notify_warning(local("Расширение не ответило вовремя", "The extension did not respond in time"));
                let _reply = w.prompt_notification(Severity::Error,
                    local("Не удалось сохранить файл. Содержимое изменено другой программой.", "Unable to save. Another application changed the file."),
                    &[local("Сравнить с сохранённой версией", "Compare with saved version"),
                      local("Сохранить в другом расположении", "Save in another location")]);
                cx.notify();
            }).unwrap());
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("notifications.showList", vec![], window, cx);
                assert!(w.notifications.center_visible);
            }).unwrap());
            capture("notification", 860., 550., 1., &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("notifications.hideList", vec![], window, cx);
                let _answer = w.show_custom_dialog(CustomDialog {
                    icon: "warning", message: local("Есть несохранённые файлы", "Unsaved files").into(),
                    detail: Some(local("Изменения будут потеряны, если закрыть окно без сохранения.", "Closing this window will discard your changes.").into()),
                    details: vec![], inputs: vec![], checkbox: None, checkbox_checked: false, cancel: Some(1),
                    buttons: vec![
                        DialogButton { label: local("Сохранить изменения во всех открытых редакторах рабочей области", "Save changes in all open workspace editors").into(), detail: None },
                        DialogButton { label: local("Отмена", "Cancel").into(), detail: None },
                    ],
                }, cx);
            }).unwrap());
            capture("dialog", 720., 480., 2., &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.close_custom_dialog(1, cx);
                w.execute_command("workbench.action.openSettings2", vec![], window, cx);
            }).unwrap());
            capture("basics", 850., 560., 2., &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.preview_open_basic_section(4, window, cx);
            }).unwrap());
            capture("window", 900., 610., 1., &mut cx);
            capture("window", 1440., 900., 2., &mut cx);
            cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
            break;
        }

        #[cfg(feature = "screenshot")]
        if std::env::var_os("JDE_TEST_FILES_HOVER").is_some() {
            use crate::workbench::view_panes::FILE_VIEW;
            let controls = cx.update(|cx| handle.update(cx, |w, _, cx| {
                [
                    (FILE_VIEW, "workbench.files.action.createFileFromExplorer"),
                    (FILE_VIEW, "workbench.files.action.createFolderFromExplorer"),
                    (FILE_VIEW, "workbench.files.action.refreshFilesExplorer"),
                    (FILE_VIEW, "workbench.files.action.collapseExplorerFolders"),
                    ("explorer", "more"),
                ].map(|(bar, command)| w.drawn_action_bar_item_bounds(bar, command, cx))
            }).unwrap());
            let neutral = frame(&mut cx);
            for (i, position) in controls.map(|b| b.center()).into_iter().chain([point(px(width - 10.), px(130.))]).enumerate() {
                cx.update_window(handle.into(), |_, window, cx| {
                    window.dispatch_event(MouseMoveEvent { position, ..Default::default() }.to_platform_input(), cx);
                }).unwrap();
                let hovered = frame(&mut cx);
                hovered.save(output.join(format!("files-hover-{i}-{width}.png"))).unwrap();
                for (j, b) in controls.iter().enumerate() {
                    // Sample the padding beside each glyph to distinguish button and row hover.
                    let x = (f32::from(b.left() + px(2.)) * 2.) as u32;
                    let y = (f32::from(b.center().y) * 2.) as u32;
                    assert_eq!(hovered.get_pixel(x, y) != neutral.get_pixel(x, y), i == j, "pointer {i}, control {j}, {width}");
                }
            }
            cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
            continue;
        }

        #[cfg(feature = "screenshot")]
        if std::env::var_os("JDE_TEST_SERVICES").is_some() {
            // Advance the same tracks as a live window. The optional filmstrip uses
            // the actual Metal renderer at fixed times, independent of PNG write speed.
            let seek = |ms, cx: &mut HeadlessAppContext| {
                cx.update(|cx| handle.update(cx, |w, _, cx| {
                    w.part_grid.motion.seek_ms(Some(ms));
                    cx.notify();
                }).unwrap());
            };
            let timed = service_motion.is_some();
            if timed {
                seek(0, &mut cx);
            }
            let capture = |name: &str, cx: &mut HeadlessAppContext| {
                render(cx);
                std::thread::sleep(std::time::Duration::from_millis(210));
                let mut first = None;
                if timed && !matches!(name, "hover" | "restricted") {
                    let step = if compact && !reduced { 1 } else { 4 };
                    for i in (0..12).step_by(step) {
                        seek((i * 1000 + 30) / 60, cx);
                        let image = frame(cx);
                        image.save(output.join(format!("{name}-{width}-{i:02}.png"))).unwrap();
                        if i == 0 {
                            first = Some(image);
                        }
                    }
                }
                if timed {
                    seek(260, cx);
                }
                let settled = frame(cx);
                settled.save(output.join(format!("{name}-{width}.png"))).unwrap();
                if let Some(first) = first {
                    // Dynamic data in the process list is captured separately.
                    assert_eq!(first == settled, reduced, "{name} at {width}, reduced motion = {reduced}");
                }
                if timed {
                    seek(0, cx);
                }
                eprintln!("captured {name}-{width}");
            };
            let run = |cmd: &'static str, cx: &mut HeadlessAppContext| {
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    w.execute_command(cmd, vec![], window, cx);
                }).unwrap());
                render(cx);
            };
            let close = |cx: &mut HeadlessAppContext| {
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    assert!(w.modal_group_open());
                    w.close_modal_group(window, cx);
                }).unwrap());
                render(cx);
            };
            cx.update(|cx| {
                let mut service = crate::user_data_profile::UserDataProfilesService::load(&fixture, &fixture.join("extensions"));
                let profile = service.resolve(None, None, false, false);
                service.resolve(None, Some("Rust"), false, false);
                service.resolve(None, Some("Web"), false, false);
                cx.set_global(service);
                handle.update(cx, |w, window, cx| {
                    w.restore_color_theme(cx);
                    w.set_user_data_profiles(profile, cx);
                    w.extensions = extensions.clone();
                    w.set_installed_extensions(extensions.clone(), exthost::extension_management::UserExtensions::new(fixture.join("extensions"), "1.150.0"), Vec::new(), cx);
                    w.editor_focus.focus(window, cx);
                }).unwrap();
            });
            run("workbench.action.openSettings2", &mut cx);
            for (n, section) in ["settings", "settings-editor", "settings-files", "settings-terminal", "settings-window"].into_iter().enumerate() {
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    assert!(w.modal_group_open() && !w.advanced_settings_open());
                    w.preview_open_basic_section(n, window, cx);
                }).unwrap());
                capture(section, &mut cx);
            }
            if timed {
                cx.update(|cx| handle.update(cx, |w, window, cx| w.open_advanced_settings(window, cx)).unwrap());
                capture("advanced", &mut cx);
                cx.update(|cx| handle.update(cx, |w, window, cx| w.open_jde_about(window, cx)).unwrap());
                capture("about", &mut cx);
            }
            close(&mut cx);
            if timed {
                capture("close-settings", &mut cx);
                seek(500, &mut cx);
            }
            run("workbench.action.togglePanel", &mut cx);
            if timed {
                seek(0, &mut cx);
            }
            run("workbench.action.openWalkthrough", &mut cx);
            capture("welcome", &mut cx);
            run("welcome.showAllWalkthroughs", &mut cx);
            capture("guides", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("workbench.action.openWalkthrough", vec![json!({"category":"jde.welcome","step":"find"})], window, cx);
            }).unwrap());
            capture("lesson", &mut cx);
            if timed {
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    w.execute_command("workbench.action.openWalkthrough", vec![json!({"category":"jde.welcome","step":"terminal"})], window, cx);
                }).unwrap());
                capture("next", &mut cx);
                run("welcome.showAllWalkthroughs", &mut cx);
                capture("back", &mut cx);
            }
            run("workbench.action.openGlobalKeybindings", &mut cx);
            capture("keys", &mut cx);
            run("keybindings.editor.focusKeybindings", &mut cx);
            run("keybindings.editor.defineKeybinding", &mut cx);
            capture("editkeys", &mut cx);
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
            }).unwrap();
            render(&mut cx);
            close(&mut cx);
            run("workbench.profiles.actions.manageProfiles", &mut cx);
            capture("profiles", &mut cx);
            run("workbench.profiles.actions.createProfile", &mut cx);
            capture("newprofile", &mut cx);
            close(&mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                let ext = w.find_extension("vscode.markdown-language-features").expect("packaged Markdown extension");
                w.open_extension_editor(ext, false, window, cx);
            }).unwrap());
            capture("extension", &mut cx);
            run("update.showCurrentReleaseNotes", &mut cx);
            capture("updates", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.open_file(flight.clone(), true, window, cx);
                let workspace = Workspace::folder(folder.clone());
                w.workspace_trust = crate::workspace_trust::WorkspaceTrust::new(Arc::new(Mutex::new(storage::Storage::in_memory())), crate::workspace_trust::Startup {
                    enabled: true, workspace: Some(&workspace), empty_window_trusted: false,
                    workspace_storage: &mut w.workspace_storage.lock().unwrap(), user_data: &fixture,
                });
                assert!(!w.workspace_trust.is_trusted());
                assert_eq!(w.banner_height(), 0.);
                cx.notify();
            }).unwrap());
            capture("restricted", &mut cx);
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_event(MouseMoveEvent { position: point(px(65.), px(height - 13.)), ..Default::default() }.to_platform_input(), cx);
            }).unwrap();
            render(&mut cx);
            cx.advance_clock(std::time::Duration::from_secs(2));
            cx.run_until_parked();
            cx.update(|cx| handle.update(cx, |w, _, _| assert!(w.hovers.is_shown())).unwrap());
            capture("hover", &mut cx);
            run("workbench.trust.manage", &mut cx);
            cx.update(|cx| handle.update(cx, |w, _, _| assert!(!w.hovers.is_shown())).unwrap());
            capture("trust", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.set_workspace_trust(true, window, cx);
                assert!(w.workspace_trust.is_trusted());
            }).unwrap());
            capture("trusted", &mut cx);
            close(&mut cx);
            if timed {
                seek(260, &mut cx);
            }
            let workbench = cx.update(|cx| handle.entity(cx).unwrap());
            let process = cx.open_window(size(px(820.), px(570.)), |window, cx| {
                crate::workbench::process_explorer::preview_process_window(workbench, window, cx)
            }).unwrap();
            for _ in 0..6 {
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(1050));
            }
            cx.run_until_parked();
            cx.capture_screenshot(process.into()).unwrap().save(output.join(format!("process-{width}.png"))).unwrap();
            for id in [process.into(), handle.into()] {
                cx.update_window(id, |_, window, _| window.remove_window()).unwrap();
            }
            continue;
        }

        #[cfg(feature = "screenshot")]
        if std::env::var_os("JDE_TEST_DETAILS").is_some() {
            let capture = |name: &str, cx: &mut HeadlessAppContext| {
                render(cx);
                std::thread::sleep(std::time::Duration::from_millis(210));
                frame(cx).save(output.join(format!("{name}-{width}.png"))).unwrap();
            };
            // flight.rs is active. Move the pointer to its inactive left neighbour.
            cx.update_window(handle.into(), |_, window, cx| {
                let position = point(px(356.), px(68.));
                window.dispatch_event(MouseMoveEvent { position, ..Default::default() }.to_platform_input(), cx);
            }).unwrap();
            capture("tabs", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("workbench.view.testing", vec![], window, cx);
                w.execute_command("workbench.action.toggleAuxiliaryBar", vec![], window, cx);
            }).unwrap());
            capture("testing", &mut cx);
            let (group, tabs) = cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("workbench.action.closeAuxiliaryBar", vec![], window, cx);
                w.execute_command("workbench.view.explorer", vec![], window, cx);
                // End the compact frame's unsaved theme preview before exercising the real setting.
                w.restore_color_theme(cx);
                w.editor_focus.focus(window, cx);
                let before = (w.editors.id, w.editors.editors.len());
                w.execute_command("workbench.action.openSettings2", vec![], window, cx);
                before
            }).unwrap());
            capture("settings", &mut cx);
            let key = |name: &'static str, cx: &mut HeadlessAppContext| {
                cx.update_window(handle.into(), |_, window, cx| {
                    window.dispatch_keystroke(gpui::Keystroke::parse(name).unwrap(), cx);
                }).unwrap();
                render(cx);
            };
            let click = |position, cx: &mut HeadlessAppContext| {
                cx.update_window(handle.into(), |_, window, cx| {
                    window.dispatch_event(MouseMoveEvent { position, ..Default::default() }.to_platform_input(), cx);
                    window.dispatch_event(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() }.to_platform_input(), cx);
                    window.dispatch_event(MouseUpEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() }.to_platform_input(), cx);
                }).unwrap();
                render(cx);
            };
            let check = |highlight, theme: &str, cx: &mut HeadlessAppContext| {
                cx.update(|cx| handle.update(cx, |w, _, _| {
                    assert!(w.modal_shows(crate::workbench::modal_editor_group::SETTINGS_EDITOR_PATH));
                    assert!(w.settings_editor.open && !w.advanced_settings_open());
                    assert_eq!(w.editors.group_tabs(group).0.len(), tabs);
                    assert_eq!(w.editors.group_active_tab(group).unwrap().document().path, flight);
                    assert_eq!(w.settings_editor.preview_theme_dropdown(), highlight);
                    assert_eq!(w.theme.settings_id, theme);
                }).unwrap());
            };
            let open_themes = |selected: usize, cx: &mut HeadlessAppContext| {
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    w.select_preview_setting("all", "workbench.colorTheme", window, cx);
                    w.execute_command("settings.action.focusSettingControl", vec![], window, cx);
                }).unwrap());
                render(cx);
                key("space", cx);
                cx.update(|cx| handle.update(cx, |w, _, _| {
                    assert_eq!(w.settings_editor.preview_theme_dropdown(), Some(selected));
                }).unwrap());
            };
            open_themes(0, &mut cx);
            capture("theme-dropdown", &mut cx);
            key("down", &mut cx);
            check(Some(1), "JDE Moon Dust", &mut cx);
            key("escape", &mut cx);
            check(None, "JDE Moon Dust", &mut cx);
            capture("theme-dismissed", &mut cx);

            // Clicking outside a menu must dismiss only that menu, even over the modal backdrop.
            open_themes(0, &mut cx);
            click(point(px(5.), px(105.)), &mut cx);
            check(None, "JDE Moon Dust", &mut cx);
            open_themes(0, &mut cx);
            let option = if compact { 4 } else { 2 };
            let (theme, palette) = crate::theme::JDE_THEMES[option];
            let position = cx.update(|cx| handle.update(cx, |w, _, _| w.settings_editor.preview_theme_option(option)).unwrap());
            click(position, &mut cx);
            capture(&format!("theme-{palette}"), &mut cx);
            check(None, theme, &mut cx);
            let saved = Settings::load(Registry::with_extensions(&described), user.clone(), None);
            assert_eq!(saved.get_value(Some("workbench.colorTheme"), &Default::default()), Some(json!(theme)));
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.open_advanced_settings(window, cx);
                assert!(w.advanced_settings_visible());
            }).unwrap());
            capture("advanced", &mut cx);
            open_themes(option, &mut cx);
            capture("advanced-theme-dropdown", &mut cx);
            key("escape", &mut cx);
            cx.update(|cx| handle.update(cx, |w, _, _| {
                assert!(w.advanced_settings_visible());
                assert_eq!(w.settings_editor.preview_theme_dropdown(), None);
            }).unwrap());
            key("escape", &mut cx);
            check(None, theme, &mut cx);
            key("escape", &mut cx);
            cx.update(|cx| handle.update(cx, |w, _, _| {
                assert!(!w.modal_group_open());
                assert_eq!(w.editors.id, group);
                assert_eq!(w.editors.editors.len(), tabs);
                assert_eq!(w.editors.active().unwrap().document().path, flight);
            }).unwrap());
            cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
            continue;
        }

        if cfg!(target_os = "macos") && std::env::var_os("JDE_TEST_MENUS").is_some() {
            let screen = frame(&mut cx);
            screen.save(output.join(format!("workspace-{width}.png"))).unwrap();
            let position = cx.update(|cx| handle.update(cx, |w, _, _| {
                let button = w.menubar_focus.title_bounds(0).get();
                assert!(button.size.width > px(40.));
                assert_eq!(button.center().y, px(24.));
                button.center()
            }).unwrap());
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_event(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() }.to_platform_input(), cx);
                window.dispatch_event(MouseUpEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() }.to_platform_input(), cx);
            }).unwrap();
            render(&mut cx);
            std::thread::sleep(std::time::Duration::from_millis(180));
            let menu = frame(&mut cx);
            cx.update(|cx| handle.update(cx, |w, _, _| {
                assert!(w.context_menu.as_ref().is_some_and(|menu| menu.menubar));
            }).unwrap());
            menu.save(output.join(format!("file-{width}.png"))).unwrap();
            let more = cx.update(|cx| handle.update(cx, |w, _, _| {
                let mut last = w.menubar_focus.title_bounds(0).get();
                for index in 1..=5 {
                    let button = w.menubar_focus.title_bounds(index).get();
                    if button.size.width == px(0.) { break; }
                    last = button;
                }
                last.center()
            }).unwrap());
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_event(MouseMoveEvent { position: more, ..Default::default() }.to_platform_input(), cx);
            }).unwrap();
            render(&mut cx);
            std::thread::sleep(std::time::Duration::from_millis(180));
            frame(&mut cx).save(output.join(format!("more-{width}.png"))).unwrap();
            cx.update(|cx| handle.update(cx, |w, _, _| {
                let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
                assert!(!actions.is_empty() && actions.iter().all(|a| matches!(a, crate::menus::MenuAction::Submenu { .. })));
            }).unwrap());
            cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
            continue;
        }

        if !compact {
            let baseline = frame(&mut cx);
            baseline.save(output.join("F150.png")).unwrap();
            image::imageops::grayscale(&baseline).save(output.join("F005.png")).unwrap();
            let position = cx.update(|cx| handle.update(cx, |w, _, _| {
                let tree = w.folder.as_ref().unwrap();
                let index = tree.rows().iter().position(|row| row.path == telemetry).unwrap();
                assert!(!tree.selected.contains(&telemetry));
                let bounds = w.explorer.scroll.bounds();
                let y = bounds.origin.y + w.explorer.scroll.offset().y + px((index as f32 + 0.5) * EXPLORER_ROW_HEIGHT);
                assert!(y > bounds.top() && y < bounds.bottom());
                point(bounds.center().x, y)
            }).unwrap());
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_event(MouseMoveEvent { position, ..Default::default() }.to_platform_input(), cx);
            }).unwrap();
            let hover = frame(&mut cx);
            hover.save(output.join("F008.png")).unwrap();
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_event(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() }.to_platform_input(), cx);
            }).unwrap();
            let pressed = frame(&mut cx);
            pressed.save(output.join("F009.png")).unwrap();
            // Count differences only inside this row. Blinking carets or terminal cursors must not satisfy this check.
            let (x, y) = ((f32::from(position.x) * 2.) as u32, (f32::from(position.y) * 2.) as u32);
            let differs = |a: &image::RgbaImage, b: &image::RgbaImage| (x - 120..x + 120).any(|p| a.get_pixel(p, y) != b.get_pixel(p, y));
            assert!(differs(&baseline, &hover), "telemetry.rs did not react to hover");
            assert!(differs(&hover, &pressed), "telemetry.rs did not react to mouse down");
            // Release outside the hitbox, cancelling the click on telemetry.rs.
            cx.update_window(handle.into(), |_, window, cx| {
                let outside = point(px(930.), px(32.));
                window.dispatch_event(MouseUpEvent { position: outside, button: MouseButton::Left, click_count: 1, ..Default::default() }.to_platform_input(), cx);
                window.dispatch_event(MouseMoveEvent { position: outside, ..Default::default() }.to_platform_input(), cx);
            }).unwrap();
            cx.update(|cx| handle.update(cx, |w, _, cx| {
                assert_eq!(w.editors.active().unwrap().document().path, flight);
                w.part_grid.motion.seek_ms(Some(74));
                cx.notify();
            }).unwrap());
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("workbench.action.togglePanel", vec![], window, cx);
                assert!(!w.terminal_view_visible());
                cx.notify();
            }).unwrap());
            frame(&mut cx).save(output.join("F033.png")).unwrap();
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.part_grid.motion.seek_ms(None);
                w.show_terminal_tab(window, cx);
                w.editor_focus.focus(window, cx);
                cx.notify();
            }).unwrap());
            render(&mut cx);
        }

        cx.update(|cx| handle.update(cx, |w, window, cx| {
            // A real editor command must set the dirty indicator. Keep the same source selection as the idle frame.
            let editor = w.editors.active_mut().unwrap();
            let end = editor.document().lines[22].len();
            editor.set_selections(vec![Selection::caret(Position::new(22, end))]);
            w.execute_command("type", vec![json!({"text":" "})], window, cx);
            let editor = w.editors.active_mut().unwrap();
            assert!(editor.is_dirty());
            assert_eq!(editor.document().lines[22].len(), end + 1);
            editor.set_selections(vec![selection]);
            assert!(w.terminal_view_visible());
            if compact {
                assert_eq!(w.theme.settings_id, "JDE Evergreen");
                w.preview_reaction_frame("flip", 1030);
            }
            cx.notify();
        }).unwrap());
        if compact {
            frame(&mut cx).save(output.join("F136.png")).unwrap();
        } else {
            frame(&mut cx).save(output.join("F010.png")).unwrap();
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                let editor = w.editors.active_mut().unwrap();
                let end = editor.document().lines[22].find("thrust_at").unwrap() + "thrust_at".len();
                editor.set_selections(vec![Selection::caret(Position::new(22, end))]);
                w.execute_command("type", vec![json!({"text":"t"})], window, cx);
                let editor = w.editors.active_mut().unwrap();
                assert!(editor.document().lines[22].contains("thrust_att("));
                editor.set_selections(vec![selection]);
                w.change_many_markers("rust", &json!([[{"scheme":"file","path":flight}, [
                    {"severity":crate::markers::ERROR,"startLineNumber":23,"startColumn":34,"endLineNumber":23,"endColumn":44,"code":"E0599","message":"У типа Engine нет метода thrust_att"},
                    {"severity":crate::markers::WARNING,"startLineNumber":17,"startColumn":13,"endLineNumber":17,"endColumn":22,"code":"unused_variables","message":"Переменная tolerance не используется"}
                ], false]]), cx);
                w.execute_command("workbench.actions.view.problems", vec![], window, cx);
                assert_eq!(w.diagnostics.service.read(Default::default()).len(), 2);
                assert!(w.panel_view_visible(MARKERS_CONTAINER_ID));
                assert!(w.problems_focus.is_focused(window));
                cx.notify();
            }).unwrap());
            let issues = frame(&mut cx);
            issues.save(output.join("F011.png")).unwrap();
            image::imageops::grayscale(&issues).save(output.join("F006.png")).unwrap();
        }
        cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
