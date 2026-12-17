//! JDE Empty 09, drawn inside the lone empty editor group. The existing drop target,
//! context menu, lock toolbar and command registry stay in charge of interaction.

use std::f32::consts::{PI, TAU};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::{
    AppContext, ClickEvent, Context, Div, Entity, FontWeight, Image, ImageFormat, Render, Rgba, Role, Subscription, Window, div, img, linear_color_stop, linear_gradient, prelude::*,
    px, rgb, svg,
};

use super::{Workbench, layout::Part, view_locations::SEARCH_VIEW};
use crate::theme::ThemeKind;

const OPEN: &str = "workbench.action.quickOpen";
const ACTIONS: [(&str, &str, &str, &str); 3] = [
    ("workbench.action.files.newUntitledFile", "new-file", "New File", "Новый файл"),
    ("workbench.action.reopenClosedEditor", "history", "Reopen Tab", "Вернуть вкладку"),
    ("workbench.action.showCommands", "terminal", "Commands", "Команды"),
];

#[derive(Default)]
pub(super) struct Horizon {
    sky: Option<Entity<Sky>>,
    #[cfg(test)]
    seek: Option<u64>,
}

#[cfg(test)]
impl Horizon {
    pub(super) fn seek_ms(&mut self, ms: Option<u64>) {
        self.seek = ms;
    }
}

#[derive(Clone, Copy, Default)]
struct Frame {
    width: f32,
    height: f32,
    orbit: f32,
    top: f32,
    bar: f32,
    finder: f32,
    dock: f32,
    gap: f32,
}

impl Frame {
    fn new(width: f32, height: f32, panel: bool, tips: bool) -> Self {
        let bar = (width - 24.).clamp(0., 492.);
        let tips = tips && bar >= 98. && height >= 78.;
        let compact = bar < 402. || height < 300.;
        let (finder, dock, gap) = if !tips {
            (0., 0., 0.)
        } else if height < 158. || bar < 300. {
            (36., 36., 4.)
        } else if compact {
            (44., 76., 9.)
        } else {
            (57., 106., 14.)
        };
        let spare = height - finder - dock - gap;
        let orbit = ((spare - 32.) * (536. / 216.)).clamp(0., 376.).min(width);
        let orbit = if orbit < 100. { 0. } else { orbit };
        let art_height = if orbit > 0. { orbit * (216. / 536.) + if tips { 17. } else { 0. } } else { 0. };
        let extra = (spare - art_height).max(0.);
        let bottom: f32 = if panel { 99. } else { 90. };
        let top = (extra - bottom.min(extra * 0.72)) * 0.5;
        Self {
            width,
            height,
            orbit,
            top,
            bar,
            finder,
            dock,
            gap,
        }
    }

    fn controls_y(self) -> f32 {
        if self.orbit > 0. { self.top + self.orbit * (216. / 536.) + 17. } else { self.top }
    }
}

impl Workbench {
    pub(super) fn horizon_view(&mut self, width: f32, height: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let contrast = matches!(self.theme.kind, ThemeKind::HighContrastLight | ThemeKind::HighContrastDark);
        let light = matches!(self.theme.kind, ThemeKind::Light | ThemeKind::HighContrastLight);
        let moon = self.theme.settings_id == "JDE Moon Dust";
        let frame = Frame::new(width, height, self.is_part_visible(Part::Panel), self.setting("workbench.tips.enabled") != false);
        let muted = self.foreground_or("descriptionForeground");
        let text = self.foreground_or("foreground");
        let accent = self.foreground_or("textLink.foreground");
        let background = self.color("editor.background");
        let (top, middle, bottom) = if moon {
            (rgb(0x252d40), rgb(0x293247), rgb(0x393f5b))
        } else {
            (background, background, background)
        };
        let mut view = div()
            .overflow_hidden()
            .bg(bottom)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(height * 0.63))
                    .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(middle, 1.))),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(height * 0.37 + 1.))
                    .bg(linear_gradient(180., linear_color_stop(middle, 0.), linear_color_stop(bottom, 1.))),
            );
        if !contrast && width > 0. && height > 0. {
            let pause = self.is_motion_reduced() || self.quick_inputs.current().is_some() || self.focused_movable_view(window) == Some(SEARCH_VIEW);
            let sky = self.horizon.sky.get_or_insert_with(|| cx.new(|cx| Sky::new(window, cx))).clone();
            sky.update(cx, |sky, _| {
                sky.frame = frame;
                sky.light = light;
                sky.paused = pause;
                #[cfg(test)]
                {
                    sky.clock.elapsed = Duration::from_millis(self.horizon.seek.unwrap_or_default());
                }
            });
            view = view.child(sky.clone()).on_mouse_move(move |event, _, cx| {
                sky.update(cx, |sky, cx| {
                    if sky.pointer != Some(event.position) {
                        sky.pointer = Some(event.position);
                        sky.clock.wake(Instant::now());
                        if !sky.scheduled && !sky.paused && !cfg!(test) {
                            cx.notify();
                        }
                    }
                });
            });
        }
        if frame.finder == 0. {
            return view;
        }

        let ru = crate::nls::is_russian();
        let name = self.workspace().map(|workspace| workspace.label()).unwrap_or_default();
        let title = match (ru, name.is_empty()) {
            (true, false) => format!("Найти файл в {name}"),
            (false, false) => format!("Find a File in {name}"),
            (true, true) => "Найти файл".into(),
            (false, true) => "Find a File".into(),
        };
        let context = self.key_context(window);
        let keys = |command: &str| self.keybindings.resolver.lookup_primary_keybinding(command, &context);
        let hover = if moon { rgb(0x39465c) } else { self.color("toolbar.hoverBackground") };
        let outline = if moon { rgb(0x98efd7) } else { self.color("focusBorder") };
        let button = |command: &'static str, label: String| {
            div()
                .id(command)
                .debug_selector(move || format!("horizon-{command}"))
                .role(Role::Button)
                .aria_label(label)
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .items_center()
                .font_weight(FontWeight::MEDIUM)
                .border_1()
                .border_color(gpui::transparent_black())
                .focus(|f| f.border_color(outline))
                .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                    w.execute_command(command, vec![], window, cx);
                }))
        };
        let mut finder = button(OPEN, title.clone())
            .w_full()
            .h(px(frame.finder))
            .flex_none()
            .rounded(px(frame.finder.min(54.) / 3.))
            .px(px(if frame.bar < 240. { 7. } else { 18. }))
            .gap(px(if frame.bar < 240. { 6. } else { 14. }))
            .bg(if moon { rgb(0x35445a) } else { self.color("input.background") })
            .border_color(if moon { outline.opacity(0.48) } else { outline })
            .hover(|button| button.bg(if moon { rgb(0x394e61) } else { hover }).border_color(outline))
            .text_size(px(if frame.finder < 50. { 14. } else { 17. }))
            .text_color(if moon { rgb(0xf4f8ff) } else { self.foreground_or("input.foreground") })
            .child(self.icon("search", 23., 23., if moon { rgb(0x95f5d6) } else { accent }))
            .child(div().flex_1().min_w_0().truncate().child(title));
        if frame.bar >= 300.
            && let Some(binding) = keys(OPEN)
        {
            let mut caps = div().flex().gap(px(4.)).max_w(px(frame.bar * 0.42)).overflow_hidden();
            for label in binding.keybinding.iter().flat_map(|chord| chord.key_caps()) {
                caps = caps.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .h(px(23.))
                        .min_w(px(24.))
                        .px(px(4.))
                        .bg(text.opacity(0.10))
                        .text_color(if moon { rgb(0xe3ecff) } else { text })
                        .text_size(px(12.5))
                        .child(label),
                );
            }
            finder = finder.child(caps);
        }
        let tiny = frame.dock < 50.;
        let compact = frame.dock < 90.;
        let mut dock = div()
            .w_full()
            .h(px(frame.dock))
            .flex()
            .items_center()
            .flex_none()
            .gap(px(4.))
            .p(px(if tiny {
                2.
            } else if compact {
                5.
            } else {
                9.
            }))
            .rounded(px(if tiny { 12. } else { 22. }))
            .bg(if moon { rgb(0x202a3d).opacity(0.93) } else { self.color("editorWidget.background") })
            .border_t_1()
            .border_color(if contrast { outline } else { text.opacity(0.08) });
        let colors = if moon {
            [rgb(0x92eacb), rgb(0xffd0a5), rgb(0xc9b9ff)]
        } else {
            [accent, self.foreground_or("charts.orange"), self.foreground_or("charts.purple")]
        };
        for ((command, icon, en, ru_label), color) in ACTIONS.into_iter().zip(colors) {
            let label = if ru { ru_label } else { en };
            let icon_size = if compact { 19. } else { 26. };
            let action = button(command, label.into())
                .flex_1()
                .h_full()
                .flex_col()
                .justify_center()
                .rounded(px(if tiny { 10. } else { 16. }))
                .hover(|button| button.bg(hover))
                .gap(px(if compact { 3. } else { 7. }))
                .text_size(px(if frame.bar < 450. { 13. } else { 15. }))
                .line_height(px(if compact { 16. } else { 19. }))
                .text_color(if moon { rgb(0xedf2ff) } else { text })
                .child(self.icon(icon, icon_size, icon_size, color))
                .when(!tiny, |button| button.child(div().max_w_full().truncate().child(label)))
                .when_some(keys(command).filter(|_| !tiny), |button, binding| {
                    button.child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(12.5))
                            .line_height(px(15.))
                            .text_color(if moon { rgb(0xc1d0e9) } else { muted })
                            .child(crate::keybindings::label(&binding.keybinding)),
                    )
                });
            dock = dock.child(action);
        }
        view.child(
            div()
                .absolute()
                .left(px((width - frame.bar) / 2.))
                .top(px(frame.controls_y()))
                .w(px(frame.bar))
                .flex()
                .flex_col()
                .gap(px(frame.gap))
                .child(finder)
                .child(dock),
        )
    }
}

// Only the moving view requests frames. A pending notification after a tab opens
// cannot re-arm itself: the view is no longer in the rendered tree.
struct Sky {
    frame: Frame,
    clock: Clock,
    light: bool,
    paused: bool,
    scheduled: bool,
    pointer: Option<gpui::Point<gpui::Pixels>>,
    _activation: Subscription,
    _visibility: Subscription,
}

#[derive(Default)]
struct Clock {
    previous: Option<Instant>,
    elapsed: Duration,
    activity: Option<Instant>,
}

impl Clock {
    fn wake(&mut self, now: Instant) {
        self.activity = Some(now);
    }

    // Let the decorative orbit coast to a stop. A resting scene has no
    // polling timer, and never catches up the time that passed at rest.
    fn speed(&mut self, now: Instant) -> f32 {
        let age = now.saturating_duration_since(*self.activity.get_or_insert(now));
        (4. - age.as_secs_f32()).clamp(0., 1.)
    }

    fn phase(&mut self, now: Instant, running: bool) -> f32 {
        let speed = self.speed(now);
        let running = running && speed > 0.;
        if let Some(last) = self.previous.take()
            && running
        {
            // Exclude long gaps while this group was covered by a document.
            let dt = now.saturating_duration_since(last);
            if dt < Duration::from_millis(250) {
                self.elapsed += dt.mul_f32(speed);
            }
        }
        self.previous = running.then_some(now);
        (self.elapsed.as_secs_f64() % 48. / 48.) as f32
    }
}

impl Sky {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            frame: Frame::default(),
            clock: Clock::default(),
            light: false,
            paused: false,
            scheduled: false,
            pointer: None,
            _activation: cx.observe_window_activation(window, |sky, _, cx| {
                sky.clock.previous = None;
                sky.clock.activity = None;
                cx.notify();
            }),
            _visibility: cx.observe_window_visibility(window, |sky, _, _, cx| {
                sky.clock.previous = None;
                sky.clock.activity = None;
                cx.notify();
            }),
        }
    }
}

impl Render for Sky {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let running = !cfg!(test) && !self.paused && window.is_visible() && window.is_window_active();
        let phase = self.clock.phase(Instant::now(), running);
        if self.clock.previous.is_some() && !self.scheduled {
            self.scheduled = true;
            cx.spawn(async move |entity, cx| {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let _ = entity.update(cx, |sky, cx| {
                    sky.scheduled = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let frame = self.frame;
        let f = frame.width / 1131.;
        let angle = phase * TAU;
        let alpha = if self.light { 0.26 } else { 0.41 };
        let mut sky = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .opacity(alpha)
            .child(img(STARS.clone()).absolute().top_0().left_0().w(px(frame.width)).h(px(774. * f)))
            .child(img(TERRAIN.clone()).absolute().bottom_0().left_0().w(px(frame.width)).h(px(324. * f)))
            .child(dot((935. - 2. * angle.sin()) * f, (82. + angle.sin()) * f, 1.8 * f, rgb(0xffcfaf)))
            .child(dot(916. * f, frame.height - 126. * f, 2.8 * f, rgb(0xffb998).opacity(0.55 + 0.14 * (4. * angle).cos())));
        let u = (phase + 0.099).fract();
        if u < 0.215 {
            let v = (u - 0.099) * 1370.;
            sky = sky.child(
                img(COMET.clone())
                    .absolute()
                    .left(px((208. - v) * f))
                    .top(px((96. + v * 0.404) * f))
                    .w(px(126. * f))
                    .h(px(54. * f))
                    .opacity(0.67 * ((u / 0.215 * PI).sin() * 1.3).clamp(0., 1.)),
            );
        }
        for (i, (x, y, radius, color)) in [
            (162., 290., 7., 0xd7c7ff),
            (797., 82., 6., 0x9bfbf2),
            (322., 193., 5., 0xffe3ac),
            (864., 299., 7., 0xffe3ac),
            (996., 350., 4., 0x92ecdf),
            (293., 374., 4., 0xbbceff),
        ]
        .into_iter()
        .enumerate()
        {
            let glow = 0.78 + 0.09 * (angle * (2 + i % 3) as f32 + 4.2 * i as f32).cos();
            sky = sky.child(
                svg()
                    .data(include_bytes!("horizon/glint.svg"))
                    .absolute()
                    .left(px((x - radius) * f))
                    .top(px((y - radius) * f))
                    .size(px(radius * 2. * f))
                    .text_color(rgb(color).opacity(0.8 * glow)),
            );
        }
        div().absolute().inset_0().child(sky).when(frame.orbit > 0., |scene| scene.child(orbit(frame, angle, self.light)))
    }
}

// Empty-09 layers preserve the approved SVG geometry. Retain the source handles
// so GPUI's image cache rasterizes each SVG once, including Fusion's two glows.
fn layer(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()))
}

static STARS: LazyLock<Arc<Image>> = LazyLock::new(|| layer(include_bytes!("horizon/sky.svg")));
static TERRAIN: LazyLock<Arc<Image>> = LazyLock::new(|| layer(include_bytes!("horizon/terrain.svg")));
static COMET: LazyLock<Arc<Image>> = LazyLock::new(|| layer(include_bytes!("horizon/comet.svg")));
static ORBIT: LazyLock<Arc<Image>> = LazyLock::new(|| layer(include_bytes!("horizon/orbit.svg")));

fn dot(x: f32, y: f32, radius: f32, color: Rgba) -> Div {
    div().absolute().left(px(x - radius)).top(px(y - radius)).size(px(2. * radius)).rounded_full().bg(color)
}

fn orbit(frame: Frame, angle: f32, light: bool) -> Div {
    let scale = frame.orbit / 536.;
    let (sin, cos) = (-13_f32).to_radians().sin_cos();
    let mut art = div()
        .absolute()
        .left(px((frame.width - frame.orbit) / 2.))
        .top(px(frame.top))
        .w(px(frame.orbit))
        .h(px(scale * 216.))
        .child(img(ORBIT.clone()).absolute().inset_0().size_full());
    for (x, y, a, b, radius, color) in [
        (156_f32, -33.4_f32, 201_f32, 53_f32, 10.5, 0xb0a0ff),
        (-139., 38., 201., 53., 5.8, 0x8dead1),
        (-99., -33., 154., 43., 3., 0xd2cdff),
        (107., 31., 154., 43., 3.3, 0xf3c6a9),
    ] {
        let (s, c) = (angle + (y / b).atan2(x / a)).sin_cos();
        let x = 268. + a * c * cos - b * s * sin;
        let y = 106. + a * c * sin + b * s * cos;
        let alpha = 0.43 * (0.54 + 0.46 * (c.abs() * 4.).min(1.));
        art = art.child(dot(x * scale, y * scale, radius * scale, rgb(color).opacity(alpha)));
    }
    let size = 87. * frame.orbit / 376.;
    art.child(
        svg()
            .data(include_bytes!("../../../../../port/preview/brand/Fusion.svg"))
            .absolute()
            .left(px((frame.orbit - size) / 2.))
            .top(px(108. * scale - size / 2.))
            .size(px(size))
            .text_color(rgb(if light { 0x21847d } else { 0x85d4c9 })),
    )
}

#[cfg(test)]
mod tests {
    use super::super::editor_groups::tests::workbench_with;
    use super::*;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    #[test]
    fn layout_keeps_all_four_targets_inside_the_editor_at_compact_and_full_sizes() {
        for width in [180., 252., 320., 430., 960., 1131.] {
            for height in [78., 130., 200., 310., 440., 598., 805.] {
                let frame = Frame::new(width, height, true, true);
                assert!(frame.bar <= width && frame.bar >= 98.);
                assert!(frame.controls_y() + frame.finder + frame.gap + frame.dock <= height + 0.1);
                assert!(frame.finder >= 36. && frame.dock >= 36.);
            }
        }
        let full = Frame::new(1131., 598., true, true);
        assert!((full.controls_y() - 244.75).abs() < 1.);
        assert_eq!(full.bar, 492.);
        let disabled = Frame::new(1131., 598., true, false);
        assert_eq!((disabled.dock, disabled.finder), (0., 0.));
    }

    #[test]
    fn the_48_second_loop_stops_at_the_picker_and_resumes_without_a_jump() {
        let start = Instant::now();
        let mut clock = Clock {
            previous: Some(start),
            elapsed: Duration::from_millis(47990),
            ..Clock::default()
        };
        let phase = clock.phase(start + Duration::from_millis(10), true);
        assert_eq!(phase, 0.);
        let later = clock.phase(start + Duration::from_millis(40), true);
        assert!(later > 0.);
        assert_eq!(clock.phase(start + Duration::from_millis(50), false), later);
        assert_eq!(clock.phase(start + Duration::from_secs(3), true), later);
        assert_eq!(clock.phase(start + Duration::from_secs(24), true), later);
    }

    #[test]
    fn idle_orbit_disarms_and_wakes_without_catching_up() {
        let mut clock = Clock::default();
        let start = Instant::now();
        clock.phase(start, true);
        assert_eq!(clock.speed(start + Duration::from_millis(3500)), 0.5);
        let still = clock.phase(start + Duration::from_secs(4), true);
        assert!(clock.previous.is_none());
        let later = start + Duration::from_secs(80);
        assert_eq!(clock.phase(later, true), still);
        assert!(clock.previous.is_none());
        clock.wake(later);
        assert_eq!(clock.phase(later, true), still);
        assert!(clock.phase(later + Duration::from_millis(33), true) > still);
        clock.phase(later + Duration::from_millis(66), false);
        assert!(clock.previous.is_none());
    }

    #[gpui::test]
    fn each_horizon_target_dispatches_its_real_command(cx: &mut TestAppContext) {
        for (index, command) in [OPEN, ACTIONS[0].0, ACTIONS[1].0, ACTIONS[2].0].into_iter().enumerate() {
            let (dir, workbench, cx) = workbench_with(&format!("horizon-{index}"), &["file.rs"], cx);
            workbench.update_in(cx, |w, window, cx| {
                w.folder = Some(crate::explorer::FileTree::new(config::workspace::Workspace::folder(dir.clone()), w.settings.clone()));
                w.horizon.seek_ms(Some(2250));
                w.execute_command("workbench.action.closeActiveEditor", vec![], window, cx);
                cx.notify();
            });
            cx.run_until_parked();
            let draw = |cx: &mut VisualTestContext| cx.update(|window, cx| drop(window.draw(cx)));
            draw(cx);
            draw(cx);
            let target = format!("horizon-{command}");
            let point = cx.all_debug_bounds().into_iter().find(|(id, _)| id == &target).expect("visible Horizon action").1.center();
            cx.simulate_mouse_down(point, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(point, MouseButton::Left, Modifiers::none());
            cx.run_until_parked();
            workbench.read_with(cx, |w, _| match index {
                0 | 3 => assert_eq!(w.quick_inputs.current().unwrap().input_box.value.starts_with('>'), index == 3),
                1 => assert_eq!(w.editors.active().unwrap().document().scheme, "untitled"),
                _ => assert_eq!(w.editors.active().unwrap().document().name(), "file.rs"),
            });
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
