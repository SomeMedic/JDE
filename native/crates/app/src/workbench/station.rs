//! The launch scene lives inside the existing window. Its backdrop can animate
//! independently from the workbench, extension host and the focusable controls.
use std::time::Instant;

use super::{Workbench, art::{Playback, Traveller}, sky, workspace_actions::recent_openable};
use crate::{nls::tr, preview::Entrance, recently_opened};
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, FontWeight, Keystroke, MouseButton, Render, SharedString, Window, div, prelude::*,
    px, rgb, rgba, svg,
};
use gpui::{Role, Stateful};

const INTRO: f32 = 4.4;
const READY: f32 = 7.32;
const CONTROLS_START: f32 = INTRO + 0.708;
const CONTROLS_END: f32 = INTRO + 1.66;
const OPEN: &str = if cfg!(target_os = "macos") {
    "workbench.action.files.openFileFolder"
} else {
    "workbench.action.files.openFolder"
};
const NEW: &str = "workbench.action.files.newUntitledFile";
const CLONE: &str = "git.clone";
const ALL: &str = "workbench.action.openRecent";
const SETTINGS: &str = "workbench.action.openSettings";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Command(&'static str),
    Recent(usize),
}

struct Backdrop {
    epoch: Instant,
    offset: f32,
    blank: bool,
    mode: Playback,
    traveller: Traveller,
    settled_mark: Option<Entity<SettledMark>>,
    show_controls: Option<gpui::EntityId>,
}

impl Render for Backdrop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let time = if self.mode != Playback::Playing {
            self.offset
        } else {
            self.offset + self.epoch.elapsed().as_secs_f32()
        };
        let mode = if self.mode == Playback::Playing && (!window.is_visible() || !window.is_window_active()) {
            Playback::Paused
        } else {
            self.mode
        };
        if mode == Playback::Playing {
            window.request_animation_frame();
            if time >= CONTROLS_START && let Some(owner) = self.show_controls.take() {
                window.on_next_frame(move |_, cx| cx.notify(owner));
            }
        }
        self.layers(time, mode, window, cx)
    }
}

impl Backdrop {
    fn layers<T: 'static>(&mut self, time: f32, mode: Playback, window: &mut Window, cx: &mut Context<T>) -> Div {
        let area = window.viewport_size();
        let (width, height): (f32, f32) = (area.width.into(), area.height.into());
        let canvas = Canvas { x: width / 2., y: height / 2., s: (width / 1440.).min(height / 900.) };
        // Prime the existing bounded queue before the landscape enters. The
        // actual entrance time and the still/paused paths stay unchanged.
        let traveller = if time > INTRO || (mode == Playback::Playing && time >= INTRO - 0.1) {
            self.traveller.frame((time - INTRO).max(0.), mode, window, cx)
        } else {
            None
        };
        let mark = if time >= INTRO + 1.04 {
            // SVG paths and the two display-font runs stop changing after the lift.
            let mark = self.settled_mark.get_or_insert_with(|| cx.new(|_| SettledMark(self.blank)));
            mark.clone().cached(gpui::StyleRefinement::default().absolute().size_full()).into_any_element()
        } else {
            canvas.emblem(time, self.blank).into_any_element()
        };
        div().absolute().size_full()
            .child(sky::background(width, height, time, self.blank, traveller))
            .child(mark)
    }
}

struct SettledMark(bool);

impl Render for SettledMark {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let area = window.viewport_size();
        let (width, height): (f32, f32) = (area.width.into(), area.height.into());
        Canvas { x: width / 2., y: height / 2., s: (width / 1440.).min(height / 900.) }.emblem(READY, self.0)
    }
}

pub(super) struct Station {
    focus: FocusHandle,
    selected: Option<Action>,
    resume: bool,
    _activation: gpui::Subscription,
    _visibility: gpui::Subscription,
    paused_at: Option<Instant>,
    epoch: Instant,
    offset: f32,
    // Keep these inputs outside Backdrop. Reading the animating entity from
    // Workbench::render would subscribe the entire workbench to its frames.
    sky: Option<(bool, Playback, Entity<Backdrop>)>,
    #[cfg(test)]
    frozen: bool,
}

impl Station {
    fn finish(&mut self) {
        self.offset = READY;
        self.epoch = Instant::now();
        self.paused_at = None;
        self.sky = None;
    }

    fn time(&mut self, now: Instant, paused: bool, reduced: bool) -> f32 {
        if paused || reduced {
            self.paused_at.get_or_insert(now);
        } else if let Some(start) = self.paused_at.take() {
            self.epoch += now.saturating_duration_since(start);
        }
        if reduced || self.frozen() {
            self.offset
        } else {
            self.offset + self.paused_at.unwrap_or(now).saturating_duration_since(self.epoch).as_secs_f32()
        }
    }

    fn frozen(&self) -> bool {
        #[cfg(test)]
        return self.frozen;
        #[cfg(not(test))]
        false
    }

    #[cfg(test)]
    pub(super) fn seek(&mut self, t: f32) {
        self.frozen = true;
        self.offset = t;
        self.sky = None;
    }
}

fn projects(list: &recently_opened::RecentlyOpened) -> impl Iterator<Item = &serde_json::Value> {
    list.workspaces.iter().filter(|v| recently_opened::path(v).is_some()).take(3)
}

fn order(count: usize) -> impl Iterator<Item = Action> {
    [OPEN, NEW, CLONE]
        .into_iter()
        .map(Action::Command)
        .chain((0..count).map(Action::Recent))
        .chain((count > 0).then_some(Action::Command(ALL)))
        .chain([Action::Command(SETTINGS)])
}

impl Workbench {
    pub(crate) fn prepare_station(&mut self, entrance: Entrance, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.station = Some(Station {
            focus,
            selected: None,
            resume: false,
            _activation: cx.observe_window_activation(window, |w, _, cx| {
                if w.on_station() {
                    cx.notify();
                }
            }),
            _visibility: cx.observe_window_visibility(window, |w, _, _, cx| {
                if w.on_station() {
                    cx.notify();
                }
            }),
            paused_at: None,
            epoch: Instant::now(),
            sky: None,
            offset: if entrance == Entrance::First && !self.is_motion_reduced() {
                0.
            } else {
                READY
            },
            #[cfg(test)]
            frozen: false,
        });
    }

    pub(crate) fn on_station(&self) -> bool {
        self.station.is_some() && self.workspace().is_none() && self.editors.active().is_none()
    }

    fn station_action(&mut self, action: Action, new_window: bool, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Command(command) => {
                drop(self.execute_command(command, Vec::new(), window, cx));
            }
            Action::Recent(index) => {
                let item = projects(&self.recently_opened).nth(index).map(recent_openable);
                if let Some(item) = item {
                    self.open_window(vec![item], None, new_window, window, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn station_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        #[cfg(all(feature = "jde-preview", target_os = "macos"))]
        if self.has_onboarding() {
            // A keystroke can finish Liftoff, but cannot trigger a hidden Station action.
            if let Some(scene) = self.station.as_mut() && scene.offset < READY {
                scene.finish();
                cx.notify();
            }
            return false;
        }
        let Some(scene) = self.station.as_mut() else { return false };
        if scene.resume || !scene.focus.is_focused(window) || self.quick_inputs.current().is_some() || !self.dialogs.is_empty() {
            return false;
        }
        if scene.offset < READY {
            let skipping = scene.offset + scene.epoch.elapsed().as_secs_f32() < INTRO + 1.65;
            scene.finish();
            cx.notify();
            if skipping && matches!(key.key.as_str(), "escape" | "space") {
                cx.stop_propagation();
                return true;
            }
        }
        if key.modifiers.platform || key.modifiers.control || key.modifiers.alt {
            return false;
        }
        match key.key.as_str() {
            "tab" | "down" | "right" | "up" | "left" => {
                let actions: Vec<_> = order(projects(&self.recently_opened).count()).collect();
                let backwards = key.modifiers.shift || matches!(key.key.as_str(), "up" | "left");
                let len = actions.len();
                let current = actions.iter().position(|a| Some(*a) == scene.selected);
                let next = if backwards {
                    (current.unwrap_or(0) + len - 1) % len
                } else {
                    current.map_or(0, |i| (i + 1) % len)
                };
                scene.selected = Some(actions[next]);
            }
            "enter" | "space" => {
                let action = scene.selected.unwrap_or(Action::Command(OPEN));
                self.station_action(action, false, window, cx);
            }
            "escape" => {
                self.station = None;
                self.editor_focus.focus(window, cx);
            }
            _ => return false,
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn station_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        #[cfg(all(feature = "jde-preview", target_os = "macos"))]
        if !self.on_station() {
            self.discard_onboarding();
        }
        self.station.as_ref()?;
        if self.workspace().is_some() {
            self.station = None;
            return None;
        }
        if self.editors.active().is_some() {
            let scene = self.station.as_mut()?;
            if !scene.resume {
                scene.finish();
                scene.selected = None;
                scene.resume = true;
            }
            return None;
        }
        #[cfg(all(feature = "jde-preview", target_os = "macos"))]
        let studio = self.has_onboarding();
        let count = projects(&self.recently_opened).count();
        let blank = count == 0;
        let reduced = self.is_motion_reduced();
        let scene = self.station.as_mut()?;
        if std::mem::take(&mut scene.resume) {
            scene.focus.focus(window, cx);
        }
        if reduced && scene.offset < READY && !scene.frozen() {
            scene.finish();
        }
        let pause = !window.is_window_active() || !window.is_visible() || self.quick_inputs.current().is_some();
        let t = scene.time(Instant::now(), pause, reduced);
        #[cfg(all(feature = "jde-preview", target_os = "macos"))]
        if t >= INTRO && studio {
            scene.finish();
            return Some(self.onboarding_layer(window, cx));
        }
        let mode = if scene.frozen() {
            // Frozen headless captures do not have a foreground desktop window.
            Playback::Still
        } else if pause {
            Playback::Paused
        } else if reduced {
            Playback::Still
        } else {
            Playback::Playing
        };
        let show_controls = (t < CONTROLS_START).then(|| cx.entity_id());
        if let Some((was_blank, previous, view)) = &mut scene.sky {
            if *was_blank != blank || *previous != mode {
                *was_blank = blank;
                *previous = mode;
                view.update(cx, |sky, cx| {
                    if sky.blank != blank {
                        sky.settled_mark = None;
                    }
                    sky.blank = blank;
                    sky.epoch = scene.epoch;
                    sky.mode = mode;
                    sky.offset = if mode == Playback::Playing { scene.offset } else { t };
                    sky.show_controls = show_controls;
                    cx.notify();
                });
            }
        } else {
            let view = cx.new(|cx: &mut Context<Backdrop>| {
                cx.on_release_in(window, |sky, window, _| sky.traveller.release(window)).detach();
                Backdrop {
                    show_controls,
                    epoch: scene.epoch,
                    offset: if mode == Playback::Playing { scene.offset } else { t },
                    blank,
                    mode,
                    traveller: Traveller::default(),
                    settled_mark: None,
                }
            });
            scene.sky = Some((blank, mode, view));
        }
        let viewport = window.viewport_size();
        let (width, height): (f32, f32) = (viewport.width.into(), viewport.height.into());
        let canvas = Canvas {
            x: width / 2.,
            y: height / 2.,
            s: (width / 1440.).min(height / 900.),
        };
        let active = scene.selected.filter(|_| scene.focus.is_focused(window));
        let mut layer = div()
            .absolute()
            .size_full()
            .overflow_hidden()
            .occlude()
            .bg(rgb(0x070e21))
            .id("jde-station")
            .track_focus(&scene.focus)
            .child(scene.sky.as_ref().unwrap().2.clone().cached(gpui::StyleRefinement::default().absolute().size_full()))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(width - 65.))
                    .h(px(50.))
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    }),
            );
        if t < CONTROLS_START {
            layer = layer.on_mouse_down(
                MouseButton::Left,
                cx.listener(|w, _, _, cx| {
                    if let Some(scene) = &mut w.station {
                        scene.finish();
                        cx.notify();
                    }
                }),
            );
            return Some(layer.into_any_element());
        }
        let controls = Controls { active, scale: canvas.s.max(0.7), time: t - INTRO };
        let panel = if mode == Playback::Playing && t < CONTROLS_END {
            // Only the incoming controls change geometry during this second.
            // Their final frame stays put until another workbench event.
            let workbench = cx.weak_entity();
            let epoch = scene.epoch;
            let offset = scene.offset;
            let view = cx.new(|_| Arriving { workbench, epoch, offset, canvas, active, count });
            view.cached(gpui::StyleRefinement::default().absolute().size_full()).into_any_element()
        } else {
            controls.actions(self, canvas, count, cx).into_any_element()
        };
        let gear = controls
            .button("station-settings", Action::Command(SETTINGS), tr("Settings"), cx)
            .absolute()
            .right(px(14.))
            .top(px(10.))
            .size(px(42.))
            .rounded(px(18.))
            .child(self.icon("gear", 26., 22., rgb(0xb2c1dc)));
        Some(layer.child(panel).child(gear).into_any_element())
    }
}

#[derive(Clone, Copy)]
struct Canvas {
    x: f32,
    y: f32,
    s: f32,
}

fn progress(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}
fn ease(t: f32, from: f32, to: f32) -> f32 {
    let v = progress(t, from, to);
    v * v * (3. - 2. * v)
}
fn arrive(t: f32, from: f32, to: f32) -> f32 {
    1. - (1. - progress(t, from, to)).powi(3)
}

impl Canvas {
    fn at(self, x: f32, y: f32, width: f32, height: f32) -> Div {
        div()
            .absolute()
            .left(px(self.x + (x - 720. - width * 0.5) * self.s))
            .top(px(self.y + (y - 450. - height * 0.5) * self.s))
            .w(px(width * self.s))
            .h(px(height * self.s))
            .flex()
            .items_center()
            .justify_center()
    }

    fn emblem(self, t: f32, blank: bool) -> Div {
        let reveal = arrive(t, 0.45, 1.82);
        let shift = ease(t, 1.29, 2.22);
        let lift = arrive(t, 1.65, 2.4);
        let rise = ease(t, INTRO, INTRO + 1.04);
        let scale = 1. - rise * if blank { 0.399 } else { 0.454 };
        let y = 416. - rise * if blank { 114. } else { 238. };
        let logo = (48. + 229. * reveal - 83. * shift) * scale * 128. / 119.;
        let mut art = div().absolute().size_full();
        let paths: [&[u8]; 3] = [
            include_bytes!("station/fusion-0.svg"),
            include_bytes!("station/fusion-1.svg"),
            include_bytes!("station/fusion-2.svg"),
        ];
        for (i, path) in paths.into_iter().enumerate() {
            let dx = (i as f32 - 1.) * 108. * (1. - reveal);
            // Avoid re-rasterizing three SVGs at a new size on every frame.
            let ratio = logo / 300.;
            art = art.child(
                self.at(720. - 227. * shift * scale + dx, y - dx, 300., 300.)
                    .opacity(reveal)
                    .child(svg().data(path).size_full().text_color(rgb(0x8df5d4))
                        .with_transformation(gpui::Transformation::scale(gpui::size(ratio, ratio)))),
            );
        }
        let title = 211. * scale * self.s;
        let sub = (43. - rise * if blank { 9. } else { 11.5 }) * self.s;
        let base = 600. - rise * if blank { 196. } else { 325. };
        let tag = arrive(t, 1.93, 2.81);
        art.child(
            self.at(720. + 121. * scale + 38. * (1. - lift), y, 560. * scale, 240. * scale)
                .font_family("JDE Halo Display")
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xfff6e6))
                .text_size(px(title))
                .line_height(px(title))
                .opacity(lift)
                .child("JDE"),
        )
        .child(
            self.at(720., base - 16. + 18. * (1. - tag), 1080., 70.)
                .font_family("JDE Halo Display")
                .italic()
                .text_color(rgb(0xffdaad))
                .whitespace_nowrap()
                .text_size(px(sub))
                .line_height(px(sub * 1.3))
                .opacity(tag)
                .child("Next step ahead of IDE"),
        )
    }
}

struct Arriving {
    workbench: gpui::WeakEntity<Workbench>,
    epoch: Instant,
    offset: f32,
    canvas: Canvas,
    active: Option<Action>,
    count: usize,
}

impl Render for Arriving {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.offset + self.epoch.elapsed().as_secs_f32();
        if t < CONTROLS_END && window.is_visible() && window.is_window_active() {
            window.request_animation_frame();
        }
        let controls = Controls { active: self.active, scale: self.canvas.s.max(0.7), time: t - INTRO };
        let panel = self.workbench.update(cx, |w, cx| controls.actions(w, self.canvas, self.count, cx));
        div().absolute().size_full().children(panel.ok())
    }
}

struct Controls {
    active: Option<Action>,
    scale: f32,
    time: f32,
}

impl Controls {
    fn button(&self, id: impl Into<SharedString>, action: Action, label: impl Into<SharedString>, cx: &mut Context<Workbench>) -> Stateful<Div> {
        let id = id.into();
        div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .role(Role::Button)
            .aria_label(label.into())
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .border_2()
            .border_color(if self.active == Some(action) { rgba(0xfff6e6ff) } else { rgba(0) })
            .rounded(px(14.))
            .hover(move |s| s.bg(if action == Action::Command(OPEN) { rgba(0xafffe5ff) } else { rgba(0x9fe5dd22) }))
            .on_click(cx.listener(move |w, event: &ClickEvent, window, cx| {
                w.station_action(action, event.modifiers().platform || event.modifiers().control, window, cx);
                cx.stop_propagation();
            }))
    }

    fn actions(&self, w: &Workbench, c: Canvas, count: usize, cx: &mut Context<Workbench>) -> Div {
        let scale = self.scale;
        let width = (510. * scale).min(c.x * 2. - 24.);
        let y = if count == 0 { 496. } else { 362. };
        let prompt = c.y + (y - 450.) * c.s;
        let compact = c.y < 208. && count > 0;
        let start = if compact { (c.y * 0.79).max(102.) } else { prompt };
        let base = start - 31.5 * scale;
        let lift = |delay, k| px((1. - arrive(self.time, delay, delay + 0.65)) * k * scale);
        let fg = rgb(0xe2ebff);
        let button = self
            .button("station-open", Action::Command(OPEN), tr("Open Project"), cx)
            .bg(rgb(0x91f2d5))
            .rounded(px(34. * scale))
            .absolute()
            .top(lift(0.708, 70.))
            .left(px((width - 348. * scale) / 2.))
            .opacity(ease(self.time, 0.708, 1.18))
            .w(px(348. * scale))
            .h(px(63. * scale))
            .gap(px(12. * scale))
            .px(px(20. * scale))
            .text_color(rgb(0x0e2833))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(21. * scale))
            .child(w.icon("folder-opened", 26. * scale, 25. * scale, rgb(0x122c39)))
            .child(tr("Open Project"))
            .children(w.welcome_keybinding_label(OPEN).map(|key| {
                div()
                    .max_w(px(75. * scale))
                    .overflow_hidden()
                    .text_ellipsis()
                    .ml(px(12. * scale))
                    .text_size(px(17. * scale))
                    .text_color(rgb(0x224d50))
                    .child(key)
            }));
        let secondary = div()
            .absolute()
            .top(px(82. * scale) + lift(0.816, 42.))
            .w_full()
            .h(px(47. * scale))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(15. * scale))
            .opacity(ease(self.time, 0.816, 1.29))
            .text_color(fg)
            .text_size(px(18. * scale))
            .children(
                [(NEW, "new-file", tr("New File")), (CLONE, "git-branch", tr("Clone"))]
                    .into_iter()
                    .map(|(command, icon, text)| {
                        self.button(command, Action::Command(command), text, cx)
                            .h_full()
                            .gap(px(8. * scale))
                            .px(px(10. * scale))
                            .child(w.icon(icon, 22. * scale, 21. * scale, fg))
                            .child(text)
                    }),
            );
        let panel = div()
            .absolute()
            .top(px(base))
            .left(px(c.x - width * 0.5))
            .w(px(width))
            .child(button)
            .child(secondary);
        if count == 0 {
            return panel;
        }
        let max_height = c.y * 2. - base - 150. * scale - 8.;
        let row_height = if compact { 29. } else { 48. * scale };
        let header = if compact { 30. } else { 62. * scale };
        let list = div()
            .absolute()
            .top(px(150. * scale) + lift(0.85, 47.))
            .w_full()
            .h(px((header + count as f32 * row_height + 12. * scale).min(max_height.max(header + row_height))))
            .overflow_hidden()
            .flex()
            .flex_col()
            .px(px(14. * scale))
            .rounded(px(28. * scale))
            .border_1()
            .border_color(rgba(0xb2d8ff2d))
            .bg(rgba(0x15213ee0))
            .opacity(ease(self.time, 0.85, 1.38))
            .child(
                div()
                    .h(px(header))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14. * scale))
                    .text_color(rgb(0xf4f4ff))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(21. * scale))
                    .child(tr("Recent Projects"))
                    .child(
                        self.button("station-all", Action::Command(ALL), tr("Open Recent"), cx)
                            .size(px(36. * scale))
                            .child(w.icon("history", 23. * scale, 21. * scale, rgb(0xb2c1dc))),
                    ),
            )
            .child(
                div()
                    .id("station-projects")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(projects(&w.recently_opened).enumerate().map(|(i, item)| {
                        let path = recently_opened::path(item).unwrap();
                        let full = crate::quick_input::path_label(&path, None);
                        let label = recently_opened::label(item);
                        let name = super::workspace_actions::split_recent_label(&label).0;
                        let id = format!("station-recent-{i}");
                        let accent = [0xffb881, 0x86bdff, 0x89eae0][i];
                        self.button(id, Action::Recent(i), label, cx)
                            .h(px(row_height))
                            .w_full()
                            .opacity(ease(self.time, 0.978 + i as f32 * 0.068, 1.34 + i as f32 * 0.068))
                            .gap(px(12. * scale))
                            .px(px(12. * scale))
                            .text_color(rgb(0xf4f4ff))
                            .child(w.icon("folder", 32. * scale, 29. * scale, rgb(accent)))
                            .child(
                                div()
                                    .w(px(141. * scale))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(px(20. * scale))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(px(17. * scale))
                                    .text_color(rgb(0xb2c1dc))
                                    .child(full),
                            )
                            .child(w.icon("chevron-right", 20. * scale, 18. * scale, rgb(0xb2c1dc)))
                    })),
            );
        panel.child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Sample the real scene builder without activating an application or
    /// pretending a headless draw is a display refresh. Drain background tasks
    /// separately to account for async pose and asset work.
    #[cfg(all(feature = "screenshot", target_os = "macos"))]
    #[test]
    #[ignore = "isolated headless scene, packaged fonts, run in release"]
    fn station_scene_frame_time() {
        use gpui::{HeadlessAppContext, size};
        struct Probe(Backdrop, f32);
        impl Render for Probe {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.layers(self.1, Playback::Playing, window, cx)
            }
        }
        let root = std::path::PathBuf::from(std::env::var_os("JDE_TEST_APP_ROOT").unwrap());
        let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_text_system(), std::sync::Arc::new(()), gpui_platform::current_headless_renderer);
        cx.update(|app| crate::preview::register_fonts(crate::preview::load_fonts(&root).unwrap(), app));
        let scene = cx.open_window(size(px(1440.), px(900.)), |_, cx| cx.new(|_| Probe(Backdrop {
            epoch: Instant::now(), offset: 0., blank: false, mode: Playback::Playing,
            traveller: Traveller::default(), settled_mark: None, show_controls: None,
        }, 0.))).unwrap();
        cx.run_until_parked();
        for (label, ticks) in [("launch", 0..528), ("transition", 528..888), ("station", 888..1440)] {
            let mut draw = Vec::new();
            let mut total = Vec::new();
            for tick in ticks {
                cx.update(|app| scene.update(app, |probe, _, cx| {
                    probe.1 = tick as f32 / 120.;
                    cx.notify();
                }).unwrap());
                let start = Instant::now();
                cx.update_window(scene.into(), |_, window, cx| window.draw(cx).clear(cx)).unwrap();
                draw.push(start.elapsed().as_secs_f64() * 1000.);
                cx.run_until_parked();
                total.push(start.elapsed().as_secs_f64() * 1000.);
            }
            for (kind, mut ms) in [("draw", draw), ("drained", total)] {
                ms.sort_by(f64::total_cmp);
                let n = ms.len();
                eprintln!("{label} {kind} {n}: median {:.3} ms, p95 {:.3} ms, max {:.3} ms, >=8 ms {}", ms[n/2], ms[n*95/100], ms[n-1], ms.iter().filter(|v| **v >= 8.).count());
            }
        }
        cx.update_window(scene.into(), |_, window, _| window.remove_window()).unwrap();
    }

    #[test]
    fn actions_match_real_projects_and_no_placeholder_entries() {
        let mut list = recently_opened::RecentlyOpened::default();
        assert_eq!(projects(&list).count(), 0);
        assert_eq!(order(0).collect::<Vec<_>>(), [OPEN, NEW, CLONE, SETTINGS].map(Action::Command));
        list.workspaces.push(serde_json::json!({"folderUri":"other://example"}));
        for n in 0..5 {
            list.workspaces.push(recently_opened::entry(
                recently_opened::Kind::Folder,
                std::path::Path::new(&format!("/Orbit-{n}")),
                None,
            ));
        }
        let count = projects(&list).count();
        assert_eq!(count, 3);
        assert_eq!(order(count).count(), 8);
        assert_eq!(order(count).nth(5), Some(Action::Recent(2)));
        assert_eq!(order(count).nth(6), Some(Action::Command(ALL)));
    }


    #[gpui::test]
    fn station_clock_excludes_hidden_time_and_a_frozen_capture_stays_exact(app: &mut gpui::TestAppContext) {
        use crate::workbench::part_grid::tests::{open, stores};
        use std::time::Duration;
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            w.prepare_station(Entrance::First, window, cx);
            let mut scene = w.station.take().unwrap();
            scene.offset = 0.;
            let start = scene.epoch;
            let at = |seconds| start + Duration::from_secs(seconds);
            assert_eq!(scene.time(at(1), true, false), 1.);
            assert_eq!(scene.time(at(8), true, false), 1.);
            assert_eq!(scene.time(at(12), false, false), 1.);
            assert_eq!(scene.time(at(13), false, false), 2.);
            scene.seek(5.19);
            assert_eq!(scene.time(at(14), false, false), 5.19);
            assert_eq!(scene.time(at(77), true, false), 5.19);
        });
    }

    #[gpui::test]
    fn station_skips_on_escape_and_enter_creates_a_real_file(app: &mut gpui::TestAppContext) {
        use crate::workbench::part_grid::tests::{open, stores};
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            w.prepare_station(Entrance::First, window, cx);
            w.station.as_mut().unwrap().seek(0.75);
            w.run_startup_page(false, window, cx);
            assert!(w.on_station());
            cx.notify();
        });
        cx.run_until_parked();
        for key in ["escape", "tab", "tab"] {
            cx.simulate_keystrokes(key);
        }
        w.read_with(cx, |w, _| {
            let station = w.station.as_ref().unwrap();
            assert_eq!(station.offset, READY);
            assert_eq!(station.selected, Some(Action::Command(NEW)));
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            assert!(w.editors.active().is_some());
            assert!(!w.on_station());
        });
        w.update_in(cx, |w, window, cx| {
            drop(w.execute_command("workbench.action.closeActiveEditor", Vec::new(), window, cx));
        });
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            assert!(w.on_station());
            assert_eq!(w.station.as_ref().unwrap().offset, READY);
        });
    }

    #[gpui::test]
    fn pointer_and_reduced_motion_at_station(app: &mut gpui::TestAppContext) {
        use crate::workbench::part_grid::tests::{open, stores};
        let (w, cx) = open(None, &stores(), app);
        let dir = std::env::temp_dir().join(format!("jde-station-reduced-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("User")).unwrap();
        w.update_in(cx, |w, window, cx| {
            *w.settings.lock().unwrap() = config::service::Settings::load(config::registry::Registry::with_extensions(&[]), dir.join("User"), None);
            w.update_setting("workbench.reduceMotion", serde_json::json!("on"));
            w.prepare_station(Entrance::First, window, cx);
            assert_eq!(w.station.as_ref().unwrap().offset, READY);
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| drop(window.draw(cx)));
        let at = cx.all_debug_bounds().into_iter().find(|(id, _)| id == NEW).expect("station action").1.center();
        cx.simulate_mouse_down(at, MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, gpui::Modifiers::none());
        cx.run_until_parked();
        w.read_with(cx, |w, _| assert!(w.editors.active().is_some()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
