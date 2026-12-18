//! Metal captures of the actual workbench, without opening the desktop application or using a real profile.
//! Run this test in its own process because the product and locale are process globals.

use super::Workbench;
use crate::{host_sync::HostSync, languages::Languages};
use config::{registry::Registry, service::Settings, workspace::Workspace};
use gpui::{AppContext, HeadlessAppContext, px, size};
use serde_json::json;
use std::{path::PathBuf, sync::{Arc, Mutex}};

mod panels;
mod registry;
mod workspace;

/// Exercise the packaged fonts and themes without moving the system pointer or
/// activating the app. Check actual scroll offsets, not just wheel delivery.
#[test]
#[ignore = "macOS Metal, packaged JDE_TEST_APP_ROOT and a fresh JDE_TEST_FRAMES directory"]
fn scroll_packaged_large_files() {
    use gpui::{InputEvent, Modifiers, ScrollDelta, ScrollEvent, TouchPhase, point};
    use std::io::Write;

    let root = PathBuf::from(std::env::var_os("JDE_TEST_APP_ROOT").unwrap());
    let output = PathBuf::from(std::env::var_os("JDE_TEST_FRAMES").unwrap());
    std::fs::create_dir(&output).unwrap();
    crate::product::load(&root, true);
    if crate::product::is_stable() {
        config::registry::use_stable_quality();
    }
    exthost::language_packs::set_nls(exthost::language_packs::resolve_nls("ru"));
    crate::languages::set_app_root(&root);
    let extensions = crate::scan_system_extensions(&root).unwrap();
    let described = extensions.iter().map(|e| (e.id.as_str(), &*e.description)).collect::<Vec<_>>();
    let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_text_system(), Arc::new(()), gpui_platform::current_headless_renderer);
    cx.update(|app| crate::preview::register_fonts(crate::preview::load_fonts(&root).unwrap(), app));
    for (mib, winter, snow) in [(10, false, false), (50, false, false), (100, false, false), (10, true, false), (10, true, true)] {
        let name = if snow { "snow" } else if winter { "dry" } else { "moon" };
        let folder = output.join(format!("{name}-{mib}"));
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("navigation.txt");
        {
            let mut writer = std::io::BufWriter::new(std::fs::File::create_new(&file).unwrap());
            for i in 0..mib * 2048 {
                writeln!(writer, "{i:07} | {:<501}", "JDE scrolling test").unwrap();
            }
            writer.flush().unwrap();
        }
        assert_eq!(file.metadata().unwrap().len(), mib * 1024 * 1024);
        let workspace = Workspace::folder(folder.clone());
        let settings = Settings::load(Registry::with_extensions(&described), folder.join("User"), Some(workspace.clone()));
        let theme = crate::theme::load_theme(&extensions, "JDE Moon Dust").unwrap();
        let handle = cx.open_window(size(px(1440.), px(900.)), |window, cx| cx.new(|cx| {
            let mut w = Workbench::new(theme, root.clone(), Some(workspace), Languages::new(&extensions), Arc::new(Mutex::new(settings)), HostSync::new(std::sync::mpsc::channel().0), cx);
            w.skip_dialogs = true;
            w.color_themes = crate::theme::color_themes(&extensions).unwrap();
            if winter {
                w.winter.seek_ms(Some(14_000));
                w.set_color_theme("JDE Evergreen", super::themes::SettingTarget::Preview, cx);
                w.update_setting("jde.winter.snow", json!(snow));
            }
            w.open_file(file.clone(), true, window, cx);
            w.editor_focus.focus(window, cx);
            w
        })).unwrap();
        cx.run_until_parked();
        let mut offset = 0.;
        let mut times = Vec::new();
        for (stage, delta, count) in [("start", 0., 1), ("down", -30., 80), ("back", 30., 80)] {
            for _ in 0..count {
                cx.update_window(handle.into(), |_, window, cx| {
                    let start = std::time::Instant::now();
                    if delta != 0. {
                        let event = ScrollEvent { position: point(px(900.), px(375.)), delta: ScrollDelta::Pixels(point(px(0.), px(delta))), modifiers: Modifiers::none(), touch_phase: TouchPhase::Moved, source: gpui::ScrollSource::Pointer };
                        window.dispatch_event(event.to_platform_input(), cx);
                    }
                    window.draw(cx).clear(cx);
                    if delta != 0. {
                        times.push(start.elapsed().as_secs_f64() * 1000.);
                    }
                }).unwrap();
            }
            let top = cx.update(|cx| handle.update(cx, |w, _, _| {
                let editor = w.editors.active().unwrap();
                assert_eq!(editor.document().lines.len() as u64, mib * 2048 + 1);
                editor.scroll.top
            }).unwrap());
            eprintln!("{name} {mib} MiB {stage} top={top}");
            match stage {
                "start" => offset = top,
                "down" => assert!(top > offset + 1000.),
                _ => assert!((top - offset).abs() < 1.),
            }
            cx.capture_screenshot(handle.into()).unwrap().save(output.join(format!("{name}-{mib}-{stage}.png"))).unwrap();
        }
        if mib == 100 {
            // Replay input and display ticks on separate clocks. A repeated scene is
            // not a scroll frame, even when the platform presents it again.
            cx.update_window(handle.into(), |_, window, _| window.activate_window()).unwrap();
            cx.run_until_parked();
            cx.update(|cx| handle.update(cx, |w, _, _| w.update_setting("workbench.reduceMotion", json!("off"))).unwrap());
            let mut last = 0.;
            let mut moving = 0;
            let mut ticks = Vec::new();
            for tick in 0..=532 {
                cx.advance_clock(std::time::Duration::from_nanos(8_333_333));
                cx.update_window(handle.into(), |_, window, cx| {
                    let start = std::time::Instant::now();
                    window.simulate_next_frame(cx);
                    if tick <= 528 && tick % 2 == 0 {
                        let event = ScrollEvent {
                            position: point(px(900.), px(375.)), delta: ScrollDelta::Pixels(point(px(0.), px(-30.))),
                            modifiers: Modifiers::none(), touch_phase: TouchPhase::Moved, source: gpui::ScrollSource::Pointer,
                        };
                        window.dispatch_event(event.to_platform_input(), cx);
                    }
                    window.draw(cx).clear(cx);
                    ticks.push(start.elapsed().as_secs_f64() * 1000.);
                }).unwrap();
                let top = cx.update(|cx| handle.update(cx, |w, _, _| w.editors.active().unwrap().scroll.top).unwrap());
                assert!(top >= last && top <= 265. * 38.);
                if top > last {
                    moving += 1;
                }
                if tick <= 528 {
                    assert!(top > last, "text stopped at tick {tick}, top={top}");
                }
                last = top;
            }
            assert_eq!(last, 265. * 38.);
            ticks.sort_by(f64::total_cmp);
            eprintln!("100 MiB, 265 inputs, {moving} changed positions in {} simulated ticks, top={last}, draw p95 {:.3} ms", ticks.len(), ticks[ticks.len()*95/100]);
            cx.capture_screenshot(handle.into()).unwrap().save(output.join("moon-100-stream.png")).unwrap();
        }
        cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
        times.sort_by(f64::total_cmp);
        let n = times.len();
        eprintln!("{name} {mib} MiB {n}: median {:.3} ms, p95 {:.3} ms, max {:.3} ms, >=8 ms {}", times[n/2], times[n*95/100], times[n-1], times.iter().filter(|v| **v >= 8.).count());
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
#[ignore = "macOS Metal, packaged JDE_TEST_APP_ROOT and a fresh JDE_TEST_FRAMES directory"]
fn capture_packaged_workbench() {
    let path = |name| PathBuf::from(std::env::var_os(name).expect(name));
    let root = path("JDE_TEST_APP_ROOT");
    let output = path("JDE_TEST_FRAMES");
    std::fs::create_dir(&output).unwrap();
    let folder = output.join("Orbit");
    for name in ["src/mission", "tests", "web", "assets", "docs"] {
        std::fs::create_dir_all(folder.join(name)).unwrap();
    }
    for file in ["Cargo.toml", ".gitignore", "Dockerfile", "README.md", "Cargo.lock", "src/main.rs", "src/lib.rs", "src/mission/mod.rs", "src/mission/waypoint.rs", "src/mission/telemetry.rs", "tests/flight.rs", "web/index.ts", "web/app.tsx"] {
        std::fs::write(folder.join(file), "").unwrap();
    }
    std::fs::write(folder.join("src/mission/flight.rs"), r#"use crate::clock::{Epoch, Waypoint};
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
    pub fn next_burn(&self, epoch: Epoch) -> Option<Vector3> {
        let offset = self.target.position - epoch.position;
        let distance = offset.length();
        if distance < self.tolerance { return None; }

        let direction = offset.normalize();
        let delta_v = direction * self.engine.thrust_at(epoch);
        Some(delta_v)
    }
}
"#).unwrap();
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
    for (name, width, height, branch) in [
        ("large", 1440., 900., "main"),
        ("small", 1152., 720., "feature/mission-and-trajectory-control-in-space"),
    ] {
        let workspace = Workspace::folder(folder.clone());
        let settings = Settings::load(Registry::with_extensions(&described), output.join("User"), Some(workspace.clone()));
        let files = crate::settings_file_icons(&extensions, &settings).unwrap();
        let icons = crate::product_icons::settings_product_icons(&extensions, &settings);
        let theme_id = std::env::var("JDE_TEST_THEME").unwrap_or_else(|_| "JDE Moon Dust".into());
        let theme = crate::theme::load_theme(&extensions, &theme_id).unwrap();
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
            w.handle_scm_request("$updateSourceControl", &[json!(0), json!({"count":3,"statusBarCommands":[{"id":"git.checkout","title":format!("$(git-branch) {branch}")}]})], window, cx);
            for file in ["src/main.rs", "src/mission/flight.rs", if width < 1200. { "tests/flight.rs" } else { "web/app.tsx" }, "Cargo.toml", "src/mission/flight.rs"] {
                w.open_file(folder.join(file), true, window, cx);
            }
            w.execute_command("workbench.action.terminal.new", Vec::new(), window, cx);
            let id = w.terminal_view.group_instances()[0][0];
            w.terminal_data(id, "\x1b[36morbit\x1b[0m ❯ cargo check\r\n    \x1b[32mFinished\x1b[0m dev profile\r\n╭─────┬─────────╮  ╔═╗   ▀▁▂▃▄▅▆▇█\r\n│  ∅  │   ❄     │  ║█║   е\u{301} 界 🚀 => != === Z\r\n╰─────┴─────────╯  ╚═╝\r\n\x1b[36morbit\x1b[0m ❯ ".as_bytes(), window, cx);
            use crate::editor::{Position, Selection};
            let row = if width < 1200. { 14 } else { 18 };
            w.editors.active_mut().unwrap().set_selections(vec![Selection { anchor: Position::new(row, 24), head: Position::new(row, 42) }]);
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
            image.save(output.join(format!("{name}{suffix}.png"))).unwrap();
        };
        if std::env::var_os("JDE_TEST_STORE_ONLY").is_some() {
            let live = std::env::var_os("JDE_TEST_LIVE_CATALOG").is_some();
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                use exthost::stores::{Origin, Store, StoreKind, Stores, Verify};
                w.execute_command("workbench.action.togglePanel", vec![], window, cx);
                if !live { w.stores = Stores::new(vec![Store {
                    id: "fixture".into(), name: "Open VSX".into(), kind: StoreKind::VsCode,
                    url: String::new(), enabled: true, verify: Verify::None, origin: Origin::Product,
                }], "1.150.0"); }
                w.execute_command("jde.extensions.quickSearch", vec![], window, cx);
                if live {
                    w.with_current_quick_input(window, cx, |input| input.set_value("rust".into()));
                } else {
                    w.preview_extension_results(window, cx);
                }
            }).unwrap());
            capture("-quick", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.dispatch_key(&gpui::Keystroke::parse("escape").unwrap(), window, cx);
                if live {
                    w.search_extensions("rust", window, cx);
                    return;
                }
                w.stores = exthost::stores::Stores::new(vec![], "1.150.0");
                w.search_extensions("rust", window, cx);
                let entries = Workbench::store_demo_entries();
                let results = entries.iter().map(|e| w.gallery_extension(e, &[])).collect::<Vec<_>>();
                let pane = &mut w.extensions_viewlet.panes[0];
                pane.message = None;
                pane.no_stores = false;
                pane.total = results.len();
                pane.extensions = results.clone();
                w.extensions_viewlet.selected = Some((0, 0));
                w.open_extension_editor(results[0].clone(), false, window, cx);
                cx.notify();
            }).unwrap());
            if live {
                cx.run_until_parked();
                cx.update(|cx| handle.update(cx, |w, window, cx| {
                    let pane = &w.extensions_viewlet.panes[0];
                    let index = pane.extensions.iter().position(|e| e.identifier().id.eq_ignore_ascii_case("rust-lang.rust-analyzer")).expect("Open VSX did not return rust-analyzer");
                    let extension = pane.extensions[index].clone();
                    w.extensions_viewlet.selected = Some((0, index));
                    w.open_extension_editor(extension, false, window, cx);
                }).unwrap());
            }
            capture("-catalog", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                if live { drop(w.execute_command("jde.extensions.collections", vec![], window, cx)); }
                else { w.preview_extension_collections(window, cx); }
            }).unwrap());
            capture("-sets", &mut cx);
            cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
            continue;
        }
        if std::env::var_os("JDE_TEST_ENTRY_ONLY").is_some() {
            for (ms, suffix) in [(0, "return"), (106, "route"), (189, "tab"), (268, "focus"), (400, "rest")] {
                cx.update(|cx| handle.update(cx, |w, _, cx| {
                    w.begin_returning();
                    w.returning.seek_ms(Some(ms));
                    cx.notify();
                }).unwrap());
                capture(&format!("-{suffix}"), &mut cx);
            }
            // Exercise the real render path with a fixed simulation clock.
            cx.update(|cx| handle.update(cx, |w, _, cx| {
                w.returning = Default::default();
                w.winter.seek_ms(Some(14_000));
                w.set_color_theme("JDE Evergreen", super::themes::SettingTarget::Preview, cx);
                cx.notify();
            }).unwrap());
            capture("-winter", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("workbench.action.openSettings2", vec![json!("jde.winter.snow")], window, cx);
                cx.notify();
            }).unwrap());
            capture("-preference", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("workbench.action.closeActiveEditor", vec![], window, cx);
                w.update_setting("jde.winter.snow", json!(false));
                cx.notify();
            }).unwrap());
            capture("-dry", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.update_setting("jde.winter.snow", json!(true));
                w.set_color_theme("JDE Moon Dust", super::themes::SettingTarget::Preview, cx);
                w.horizon.seek_ms(Some(0));
                w.execute_command("workbench.action.closeAllEditors", vec![], window, cx);
                assert!(w.editors.active().is_none());
                cx.notify();
            }).unwrap());
            capture("-horizon", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command("workbench.action.togglePanel", vec![], window, cx);
                w.horizon.seek_ms(Some(18_000));
                cx.notify();
            }).unwrap());
            capture("-wide", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.open_file(folder.join("src/mission/flight.rs"), true, window, cx);
                w.editor_focus.focus(window, cx);
                cx.notify();
            }).unwrap());
            capture("-editor", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                let anchor = gpui::Bounds::new(gpui::point(px(502.), px(167.)), size(px(1.), px(1.)));
                w.show_context_menu(crate::menus::MenuId::EditorContext, &w.key_context(window), anchor, Vec::new(), window, cx);
                cx.notify();
            }).unwrap());
            capture("-menu", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.hide_context_menu(window, cx);
                w.execute_command("workbench.action.quickOpen", vec![], window, cx);
                cx.notify();
            }).unwrap());
            capture("-picker", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                use super::dialog_view::{CustomDialog, DialogButton};
                w.dispatch_key(&gpui::Keystroke::parse("escape").unwrap(), window, cx);
                let ru = locale == "ru";
                let button = |label: &str| DialogButton { label: label.to_owned(), detail: None };
                drop(w.show_custom_dialog(CustomDialog {
                    icon: "info",
                    message: if ru { "Сохранить изменения в flight.rs?" } else { "Save changes to flight.rs?" }.into(),
                    detail: Some(if ru { "Изменения будут потеряны, если закрыть файл без сохранения." } else { "Your changes will be lost if you close the file without saving." }.into()),
                    details: vec![], inputs: vec![], checkbox: None, checkbox_checked: false,
                    buttons: vec![button(if ru { "Сохранить" } else { "Save" }), button(if ru { "Отмена" } else { "Cancel" })],
                    cancel: Some(1),
                }, cx));
                cx.notify();
            }).unwrap());
            capture("-dialog", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.dispatch_key(&gpui::Keystroke::parse("escape").unwrap(), window, cx);
                w.execute_command("notifications.showList", vec![], window, cx);
                cx.notify();
            }).unwrap());
            capture("-notifications", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.dispatch_key(&gpui::Keystroke::parse("escape").unwrap(), window, cx);
                w.execute_command("workbench.action.openSettings2", vec![json!("editor.cursorStyle")], window, cx);
                cx.notify();
            }).unwrap());
            capture("-setting", &mut cx);
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.capture_cursor_dropdown(window, cx);
            }).unwrap());
            capture("-dropdown", &mut cx);
            cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
            let theme = crate::theme::load_theme(&extensions, "JDE Moon Dust").unwrap();
            let settings = Settings::load(Registry::with_extensions(&described), output.join("User"), None);
            let scene = cx.open_window(size(px(width), px(height)), |window, cx| cx.new(|cx| {
                let mut w = Workbench::new(theme, root.clone(), None, Languages::new(&extensions), Arc::new(Mutex::new(settings)), HostSync::new(std::sync::mpsc::channel().0), cx);
                w.load_keybindings(crate::keybindings::default_keybindings(&extensions), output.join("User/keybindings.json"));
                w.prepare_station(crate::preview::Entrance::First, window, cx);
                w.station.as_mut().unwrap().seek(0.);
                w
            })).unwrap();
            for (suffix, t, recent) in [("warp", 1.15, false), ("launch", 3.2, false), ("transition", 5.19, false), ("blank", 7.32, false), ("station", 7.32, true)] {
                cx.update(|cx| scene.update(cx, |w, _, cx| {
                    if recent {
                        use crate::recently_opened::{entry, Kind};
                        w.recently_opened.workspaces = ["Projects/Orbit", "Projects/Lumen", "Work/Atlas API"].into_iter()
                            .map(|p| entry(Kind::Folder, &crate::home_dir().unwrap().join(p), None)).collect();
                    }
                    w.station.as_mut().unwrap().seek(t);
                    cx.notify();
                }).unwrap());
                for _ in 0..4 {
                    cx.run_until_parked();
                    cx.update_window(scene.into(), |_, window, cx| { window.refresh(); window.draw(cx).clear(cx); }).unwrap();
                }
                let image = cx.capture_screenshot(scene.into()).unwrap();
                image.save(output.join(format!("{name}-{suffix}.png"))).unwrap();
            }
            cx.update_window(scene.into(), |_, window, _| window.remove_window()).unwrap();
            continue;
        }
        capture("", &mut cx);
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            w.create_terminal(None, true, window, cx);
            let instances = &w.terminal_view.group_instances()[0];
            assert_eq!(instances.len(), 2);
            w.terminal_data(instances[1], "\x1b[36morbit\x1b[0m ❯ cargo test\r\nrunning 2 tests\r\ntest docking ... \x1b[32mok\x1b[0m\r\ntest transfer ... \x1b[32mok\x1b[0m\r\n\x1b[36morbit\x1b[0m ❯ ".as_bytes(), window, cx);
            w.editor_focus.focus(window, cx);
            cx.notify();
        }).unwrap());
        for (id, suffix) in [
            ("JDE Eclipse", "-A1"), ("JDE Sea Foam", "-I1"), ("JDE Frost", "-J1"),
            ("JDE Evergreen", "-E1"), ("JDE Moon Dust", "-D1"),
        ] {
            cx.update(|cx| handle.update(cx, |w, _, cx| {
                w.set_color_theme(id, super::themes::SettingTarget::Preview, cx);
                assert_eq!(w.theme.settings_id, id);
                assert_eq!(w.terminal_view.group_instances()[0].len(), 2);
            }).unwrap());
            capture(suffix, &mut cx);
        }
        // Freeze the presentation only. All controls, commands and models are the
        // same as in a desktop window. The operation tests exercise real completions.
        for (gesture, ms) in [("save", 350), ("fold", 573), ("catch", 685), ("flip", 1030)] {
            cx.update(|cx| handle.update(cx, |w, _, cx| {
                w.preview_reaction_frame(gesture, ms);
                cx.notify();
            }).unwrap());
            capture(&format!("-{gesture}"), &mut cx);
        }
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            w.preview_reaction_frame("", 0);
            w.part_grid.motion.seek_ms(Some(74));
            w.execute_command("workbench.action.togglePanel", vec![], window, cx);
            cx.notify();
        }).unwrap());
        capture("-moving", &mut cx);
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            w.part_grid.motion.seek_ms(None);
            w.execute_command("workbench.action.togglePanel", vec![], window, cx);
            cx.notify();
        }).unwrap());
        #[cfg(feature = "screenshot")]
        {
            let query = if locale == "ru" { ">терм" } else { ">term" };
            for (id, value, reveal, phase) in [
                ("curtain", query, 0.56, 0.),
                ("palette", query, 1., 0.),
                ("quiet", ">zzzzzzzzz", 1., -1.),
                ("vesper", ">zzzzzzzzz", 1., 0.63),
            ] {
                cx.update(|cx| handle.update(cx, |w, window, cx| w.capture_palette_stage(value, reveal, phase, window, cx)).unwrap());
                capture(&format!("-{id}"), &mut cx);
            }
            cx.update(|cx| handle.update(cx, |w, window, cx| w.capture_palette_stage("", 0., 0., window, cx)).unwrap());
            for id in ["results", "replace", "empty", "scan", "stars", "orbit"] {
                cx.update(|cx| handle.update(cx, |w, window, cx| w.capture_search_stage(id, 0.55, window, cx)).unwrap());
                capture(&format!("-{id}"), &mut cx);
            }
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.capture_search_stage("off", 0., window, cx);
                w.execute_command("workbench.view.explorer", vec![], window, cx);
            }).unwrap());
        }
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            if w.terminal_view_visible() {
                w.execute_command("workbench.action.togglePanel", vec![], window, cx);
            }
            w.execute_command("workbench.action.openSettings2", vec![], window, cx);
            cx.notify();
        }).unwrap());
        capture("-settings", &mut cx);
        for (id, args) in [
            ("setting", vec![json!("editor.cursorStyle")]),
            ("about", vec![]),
        ] {
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                let cmd = if id == "setting" { "workbench.action.openSettings2" } else { "workbench.action.showAboutDialog" };
                w.execute_command(cmd, args, window, cx);
                cx.notify();
            }).unwrap());
            capture(&format!("-{id}"), &mut cx);
        }
        // Settings and About share a modal now. Don't leave it covering the following workspace captures.
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            w.execute_command("workbench.action.closeModalEditor", vec![], window, cx);
        }).unwrap());
        cx.run_until_parked();
        cx.update(|cx| handle.update(cx, |w, window, cx| {
            assert!(!w.modal_group_open());
            w.open_file(folder.join("src/mission/flight.rs"), true, window, cx);
            w.execute_command("workbench.view.explorer", vec![], window, cx);
            if !w.terminal_view_visible() {
                w.execute_command("workbench.action.togglePanel", vec![], window, cx);
            }
            w.editor_focus.focus(window, cx);
            cx.notify();
        }).unwrap());
        for (command, suffix) in [
            ("workbench.action.togglePanel", "-hidden"),
            ("workbench.action.positionPanelRight", "-right"),
            ("workbench.action.positionPanelBottom", "-bottom"),
            ("workbench.action.splitEditorRight", "-split"),
            ("workbench.view.search", "-search"),
        ] {
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.execute_command(command, Vec::new(), window, cx);
                cx.notify();
            }).unwrap());
            capture(suffix, &mut cx);
        }
        #[cfg(feature = "screenshot")]
        for mode in ["changes", "wide", "history"] {
            cx.update(|cx| handle.update(cx, |w, window, cx| {
                w.capture_scm_stage(mode, window, cx);
                cx.notify();
            }).unwrap());
            capture(&format!("-{mode}"), &mut cx);
        }
        cx.update_window(handle.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
