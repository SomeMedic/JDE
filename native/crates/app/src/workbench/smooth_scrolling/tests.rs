use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use config::registry::Registry;
use config::service::Settings;
use exthost::scan::scan_extension;
use gpui::{TestAppContext, VisualTestContext};

use crate::host_sync::HostSync;
use crate::languages::Languages;
use crate::theme::load_theme;
use crate::workbench::Workbench;

fn workbench_with<'a>(name: &str, smooth: bool, cx: &'a mut TestAppContext) -> (std::path::PathBuf, gpui::Entity<Workbench>, &'a mut VisualTestContext) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let themes = scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap();
    let theme = load_theme(&[themes], "Dark Modern").unwrap();
    let dir = std::env::temp_dir().join(format!("code-gpui-smooth-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("User")).unwrap();
    std::fs::write(dir.join("User/settings.json"), format!(r#"{{ "editor.smoothScrolling": {smooth} }}"#)).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, (0..200).map(|line| format!("line {line}\n")).collect::<String>()).unwrap();
    let settings = Arc::new(Mutex::new(Settings::load(Registry::with_extensions(&[]), dir.join("User"), None)));
    let (workbench, cx) = cx.add_window_view(|window, cx| {
        let mut workbench = Workbench::new(theme, app_root.clone(), None, Languages::new(&[]), settings, HostSync::new(std::sync::mpsc::channel().0), cx);
        workbench.open_file(file.clone(), true, window, cx);
        workbench
    });
    cx.run_until_parked();
    (dir, workbench, cx)
}

fn run_bottom(workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext) {
    workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command("cursorBottom", vec![], window, cx)));
}

fn scroll_top(workbench: &gpui::Entity<Workbench>, cx: &mut VisualTestContext) -> f32 {
    workbench.read_with(cx, |workbench, _| workbench.editors.active().unwrap().scroll.top)
}

#[cfg(all(target_os = "macos", feature = "jde-ui"))]
mod pixels {
    use super::*;
    use gpui::{ScrollDelta, ScrollEvent, TouchPhase, point, px};

    fn setup<'a>(name: &str, cx: &'a mut TestAppContext) -> (std::path::PathBuf, gpui::Entity<Workbench>, &'a mut VisualTestContext) {
        let (dir, wb, cx) = workbench_with(name, false, cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        wb.update(cx, |w, _| w.update_setting("workbench.reduceMotion", serde_json::json!("off")));
        (dir, wb, cx)
    }

    fn wheel(wb: &gpui::Entity<Workbench>, cx: &mut VisualTestContext, y: f32, phase: TouchPhase) {
        let event = ScrollEvent { delta: ScrollDelta::Pixels(point(px(0.), px(y))), touch_phase: phase, ..Default::default() };
        wb.update_in(cx, |w, window, cx| w.editor_wheel(&event, window, cx));
    }

    fn frame(cx: &mut VisualTestContext, ms: u64) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }

    #[gpui::test]
    fn a_burst_moves_between_events_and_keeps_the_exact_distance(cx: &mut TestAppContext) {
        let (dir, wb, cx) = setup("burst", cx);
        wheel(&wb, cx, -30., TouchPhase::Started);
        let mut last = scroll_top(&wb, cx);
        assert!(last > 0., "the first input must move the text immediately");
        for _ in 0..2 {
            frame(cx, 8);
            let top = scroll_top(&wb, cx);
            assert!(top > last, "no pause between the first two inputs: {last} -> {top}");
            last = top;
        }
        for _ in 1..40 {
            wheel(&wb, cx, -30., TouchPhase::Moved);
            for _ in 0..2 {
                frame(cx, 8);
                let top = scroll_top(&wb, cx);
                assert!(top > last, "each display tick must advance the text: {last} -> {top}");
                last = top;
            }
        }
        frame(cx, 8);
        assert_eq!(scroll_top(&wb, cx), 40. * 38.);
        assert!(wb.read_with(cx, |w, _| !w.pixel_scroll.as_ref().unwrap().pending()));
        for _ in 0..40 {
            wheel(&wb, cx, 30., TouchPhase::Moved);
            frame(cx, 16);
        }
        wheel(&wb, cx, 0., TouchPhase::Ended);
        assert_eq!(scroll_top(&wb, cx), 0.);
        frame(cx, 64);
        assert_eq!(scroll_top(&wb, cx), 0.);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn a_phase_less_start_settles_and_fast_input_catches_up_immediately(cx: &mut TestAppContext) {
        let (dir, wb, cx) = setup("first-pixel", cx);
        // macOS may deliver a pixel wheel without a separate Started event.
        wheel(&wb, cx, -30., TouchPhase::Moved);
        let first = scroll_top(&wb, cx);
        assert!(first > 0. && first < 38.);
        frame(cx, 8);
        assert!(scroll_top(&wb, cx) > first);
        frame(cx, 16);
        assert_eq!(scroll_top(&wb, cx), 38.);
        frame(cx, 100);
        wheel(&wb, cx, -30., TouchPhase::Moved);
        assert!(scroll_top(&wb, cx) > 38. && scroll_top(&wb, cx) < 76.);
        for step in 3..=10 {
            frame(cx, 8);
            wheel(&wb, cx, -30., TouchPhase::Moved);
            assert_eq!(scroll_top(&wb, cx), step as f32 * 38.);
        }
        frame(cx, 64);
        assert_eq!(scroll_top(&wb, cx), 380.);
        wheel(&wb, cx, -1., TouchPhase::Started);
        assert_eq!(scroll_top(&wb, cx), 382.);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn a_new_gesture_and_coalesced_events_do_not_replay_stale_motion(cx: &mut TestAppContext) {
        let (dir, wb, cx) = setup("coalesced", cx);
        wheel(&wb, cx, -30., TouchPhase::Started);
        frame(cx, 16);
        wheel(&wb, cx, -30., TouchPhase::Moved);
        wheel(&wb, cx, -30., TouchPhase::Moved);
        wheel(&wb, cx, 0., TouchPhase::Ended);
        assert_eq!(scroll_top(&wb, cx), 3. * 38.);
        wheel(&wb, cx, 30., TouchPhase::Started);
        frame(cx, 16);
        wheel(&wb, cx, 30., TouchPhase::Moved);
        frame(cx, 8);
        let middle = scroll_top(&wb, cx);
        assert!(middle > 38. && middle < 76.);
        frame(cx, 64);
        assert_eq!(scroll_top(&wb, cx), 38.);
        wheel(&wb, cx, 30., TouchPhase::Moved);
        wheel(&wb, cx, 30., TouchPhase::Moved);
        frame(cx, 32);
        assert_eq!(scroll_top(&wb, cx), 0.);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn a_drag_or_reduced_motion_takes_precedence_over_the_next_frame(cx: &mut TestAppContext) {
        let (dir, wb, cx) = setup("interruption", cx);
        wheel(&wb, cx, -30., TouchPhase::Started);
        frame(cx, 16);
        wheel(&wb, cx, -30., TouchPhase::Moved);
        assert!(wb.read_with(cx, |w, _| w.pixel_scroll.as_ref().unwrap().pending()));
        wb.update(cx, |w, _| w.editors.active_mut().unwrap().scroll.top = 500.);
        frame(cx, 8);
        assert_eq!(scroll_top(&wb, cx), 500.);
        wb.update(cx, |w, _| w.update_setting("workbench.reduceMotion", serde_json::json!("on")));
        for i in 1..=4 {
            wheel(&wb, cx, -30., TouchPhase::Moved);
            assert_eq!(scroll_top(&wb, cx), 500. + 38. * i as f32);
            frame(cx, 16);
        }
        assert!(wb.read_with(cx, |w, _| w.pixel_scroll.is_none()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// scrollable.ts `setScrollPositionSmooth`: the reveal of Cmd+Down moves the scroll position over 125 ms with
/// `editor.smoothScrolling`; a second reveal to the same target keeps the animation.
#[gpui::test]
fn a_cursor_reveal_scrolls_smoothly_with_the_setting(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_with("reveal", true, cx);
    run_bottom(&workbench, cx);
    assert_eq!(scroll_top(&workbench, cx), 0., "the animation starts from the current position");
    cx.executor().advance_clock(Duration::from_millis(40));
    let middle = scroll_top(&workbench, cx);
    run_bottom(&workbench, cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    let end = scroll_top(&workbench, cx);
    assert!(0. < middle && middle < end, "{middle} between 0 and {end}");
    assert!(workbench.read_with(cx, |workbench, _| workbench.smooth_scrolling.is_none()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn a_cursor_reveal_scrolls_at_once_without_the_setting(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_with("at-once", false, cx);
    run_bottom(&workbench, cx);
    assert!(scroll_top(&workbench, cx) > 0.);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A smooth wheel over the editor of a group without the focus animates that editor; the focused one stays.
#[gpui::test]
fn a_smooth_wheel_over_an_unfocused_group_animates_its_editor(cx: &mut TestAppContext) {
    let (dir, workbench, cx) = workbench_with("unfocused-group", true, cx);
    workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command("workbench.action.splitEditor", vec![], window, cx)));
    cx.run_until_parked();
    let (left, left_id, focused_id) = workbench.update(cx, |workbench, _| {
        let left = workbench.groups_in_grid_order()[0];
        let focused_id = workbench.editors.active().unwrap().model_id;
        (left, workbench.with_group(left, |workbench| workbench.editors.active().unwrap().model_id), focused_id)
    });
    assert_ne!(left_id, focused_id);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let bounds = cx.debug_bounds(format!("text-area-{left_id}").leak()).unwrap();
    // AppKit line deltas: a physical wheel notch, which scrolls smoothly.
    cx.simulate_event(gpui::ScrollEvent { position: bounds.center(), delta: gpui::ScrollDelta::Lines(gpui::point(0., -2.)), ..Default::default() });
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    let top = |group: Option<u32>, cx: &mut VisualTestContext| {
        workbench.update(cx, |workbench, _| match group {
            Some(group) => workbench.with_group(group, |workbench| workbench.editors.active().unwrap().scroll.top),
            None => workbench.editors.active().unwrap().scroll.top,
        })
    };
    assert!(top(Some(left), cx) > 0., "the animation scrolled the left group's editor");
    assert_eq!(top(None, cx), 0., "the focused editor stays");
    std::fs::remove_dir_all(dir).unwrap();
}
