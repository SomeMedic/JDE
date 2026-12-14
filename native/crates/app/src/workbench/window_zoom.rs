//! windowActions.ts BaseZoomAction and platform/window/common/window.ts zoomLevelToZoomFactor.

use serde_json::json;

use super::Workbench;
use crate::commands::Outcome;

const STEP: f64 = 1.2;
const LIMIT: f64 = 8.;

impl Workbench {
    pub(super) fn configured_window_zoom(&self) -> f32 {
        let level = self.setting("window.zoomLevel").as_f64().unwrap_or_default();
        STEP.powf(level.clamp(-LIMIT, LIMIT)) as f32
    }

    pub(super) fn register_window_zoom_commands(&mut self) {
        self.pending_window_zoom = Some(self.configured_window_zoom());
        for (command, delta) in [("workbench.action.zoomIn", 1.), ("workbench.action.zoomOut", -1.), ("workbench.action.zoomReset", 0.)] {
            self.commands.register(command, move |workbench, _, window, cx| {
                let all_windows = workbench.setting("window.zoomPerWindow") == false;
                let current = workbench.pending_window_zoom.take().unwrap_or_else(|| window.content_zoom());
                let zoom = if delta == 0. && !all_windows {
                    workbench.configured_window_zoom()
                } else {
                    let level = if delta == 0. { 0. } else { (f64::from(current).log(STEP) + delta + 0.5).floor() };
                    if !(-LIMIT..=LIMIT).contains(&level) {
                        return Outcome::done();
                    }
                    if all_windows {
                        workbench.update_setting("window.zoomLevel", json!(level));
                    }
                    STEP.powf(level) as f32
                };
                window.set_content_zoom(zoom);
                if all_windows {
                    for handle in cx.windows().into_iter().filter(|handle| *handle != window.window_handle()) {
                        let _ = handle.update(cx, |_, other, _| other.set_content_zoom(zoom));
                    }
                }
                cx.notify();
                Outcome::done()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use crate::workbench::editor_groups::tests::workbench_with;

    #[gpui::test]
    fn commands_and_keybindings_zoom_the_viewport_and_reset_it(cx: &mut TestAppContext) {
        let (dir, workbench, cx) = workbench_with("window-zoom", &["a.txt"], cx);
        let metrics = |cx: &mut gpui::VisualTestContext| cx.update(|window, _| (window.scale_factor(), window.viewport_size()));
        let initial = metrics(cx);
        let run = |id: &str, cx: &mut gpui::VisualTestContext| {
            workbench.update_in(cx, |workbench, window, cx| drop(workbench.execute_command(id, vec![], window, cx)));
            cx.run_until_parked();
        };
        run("workbench.action.zoomIn", cx);
        let larger = metrics(cx);
        assert_eq!(larger.0, initial.0 * 1.2);
        assert!(larger.1.width < initial.1.width && larger.1.height < initial.1.height);
        cx.simulate_mouse_move(gpui::point(gpui::px(120.), gpui::px(60.)), None, gpui::Modifiers::none());
        let pointer = cx.update(|window, _| window.mouse_position());
        assert_eq!(pointer, gpui::point(gpui::px(100.), gpui::px(50.)));
        run("workbench.action.zoomOut", cx);
        assert_eq!(metrics(cx), initial);
        cx.simulate_keystrokes(&crate::keybindings::primary_keys("secondary-="));
        cx.run_until_parked();
        assert_eq!(metrics(cx), larger);
        run("workbench.action.zoomReset", cx);
        assert_eq!(metrics(cx), initial);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
