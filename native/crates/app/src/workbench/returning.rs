//! «Возвращение» (Restore-02). The restored controls own layout, focus and input
//! from frame zero. Only the paint layer has an animation clock.
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use gpui::{AnyElement, Bounds, Context, PathBuilder, Pixels, Rgba, Window, canvas, div, fill, point, prelude::*, px, rgb, size};

use super::{Workbench, layout::Part};
use crate::editor::Selection;

const END: f32 = 400.;
type Rect = Bounds<Pixels>;

#[derive(Default)]
pub(super) struct Returning(Option<Rc<Journey>>);

struct Journey {
    started: Cell<Option<Instant>>,
    #[cfg(test)]
    seek: Cell<Option<u64>>,
    group: u32,
    target: Option<(u32, Selection)>,
    path: Option<PathBuf>,
    anchors: Cell<Anchors>,
}

#[derive(Clone, Copy, Default)]
struct Anchors {
    branch: [Option<(Rect, f32)>; 3],
    tab: Option<Rect>,
    focus: Option<(Rect, [f32; 3])>,
}

impl Journey {
    fn time(&self) -> f32 {
        #[cfg(test)]
        if let Some(ms) = self.seek.get() {
            return ms as f32;
        }
        self.started.get().map_or(0., |start| start.elapsed().as_secs_f32() * 1000.)
    }

    // Only the two nearest ancestors, the file, the active tab and the primary
    // cursor line contribute. Never scan a tree, measure text again or move it.
    fn anchor(self: &Rc<Self>, set: impl FnOnce(&mut Anchors, Rect) + 'static) -> AnyElement {
        let journey = self.clone();
        canvas(
            move |bounds, window, _| {
                let clip = window.content_mask().bounds;
                if bounds.intersects(&clip) {
                    let mut anchors = journey.anchors.get();
                    set(&mut anchors, bounds.intersect(&clip));
                    journey.anchors.set(anchors);
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

impl Returning {
    #[cfg(test)]
    pub(super) fn seek_ms(&self, ms: Option<u64>) {
        if let Some(journey) = &self.0 {
            journey.seek.set(ms);
        }
    }

    pub(super) fn tracks(&self, group: u32, model: u32) -> bool {
        self.0.as_ref().is_some_and(|j| j.group == group && j.target.is_some_and(|(id, _)| id == model))
    }

    pub(super) fn branch(&self, path: &Path, indent: f32) -> Option<AnyElement> {
        let j = self.0.as_ref()?;
        let i = 2 - j.path.as_ref()?.ancestors().take(3).position(|p| p == path)?;
        let x = if i == 2 { 16. } else { 6. + indent };
        Some(j.anchor(move |a, b| a.branch[i] = Some((b, x))))
    }

    pub(super) fn tab(&self, group: u32, model: u32) -> Option<AnyElement> {
        let j = self.0.as_ref()?;
        self.tracks(group, model).then(|| j.anchor(|a, b| a.tab = Some(b)))
    }

    pub(super) fn selection(&self, left: f32, right: f32, caret: f32) -> AnyElement {
        self.0.as_ref().expect("tracks the primary cursor").anchor(move |a, b| a.focus = Some((b, [left, right, caret])))
    }
}

impl Workbench {
    pub(crate) fn begin_returning(&mut self) {
        let editor = self.editors.active();
        self.returning.0 = Some(Rc::new(Journey {
            started: Cell::new(None),
            #[cfg(test)]
            seek: Cell::new(None),
            group: self.editors.id,
            target: editor.map(|e| (e.model_id, e.selection())),
            path: editor.map(|e| e.document().path.clone()),
            anchors: Cell::default(),
        }));
    }

    pub(super) fn returning_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let j = self.returning.0.as_ref()?;
        if j.time() >= END || self.is_motion_reduced() || self.editors.id != j.group || self.editors.active().map(|e| (e.model_id, e.selection())) != j.target {
            self.returning.0 = None;
            return None;
        }
        let parts = self.part_grid.grid.as_ref()?.bounds();
        let above = self.banner_height() + if self.shows_custom_title_bar(window) { self.title_bar_height(false) } else { 0. };
        let inset = if self.theme.color("window.activeBorder").is_some() { 1. } else { 0. };
        let panels = [
            (Part::ActivityBar, "activityBar.background", 0., 130., 0.32),
            (Part::SideBar, "sideBar.background", 0., 147., 0.47),
            (Part::AuxiliaryBar, "sideBar.background", 0., 147., 0.47),
            (Part::Panel, "panel.background", 16., 180., 0.44),
        ]
        .map(|(part, key, start, end, fade)| {
            let [x, y, w, h] = parts.iter().find(|(visible, _)| *visible == part)?.1;
            Some(Shade { bounds: rect(inset + x, inset + above + y, w, h), color: self.color(key), start, end, fade })
        });
        let layer = Light { journey: j.clone(), panels, light: self.theme.kind == crate::theme::ThemeKind::Light };
        Some(div().absolute().inset_0().child(cx.new(|_| layer)).into_any_element())
    }
}

#[derive(Clone, Copy)]
struct Shade {
    bounds: Rect,
    color: Rgba,
    start: f32,
    end: f32,
    fade: f32,
}

// Requesting frames on this view keeps the editor, Explorer and terminal cached.
struct Light {
    journey: Rc<Journey>,
    panels: [Option<Shade>; 4],
    light: bool,
}

impl Render for Light {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let j = self.journey.clone();
        if j.started.get().is_none() {
            j.started.set(Some(Instant::now()));
        }
        let t = j.time();
        #[cfg(test)]
        let frozen = j.seek.get().is_some();
        #[cfg(not(test))]
        let frozen = false;
        if t < END && !frozen && window.is_visible() {
            window.request_animation_frame();
        }
        let panels = self.panels;
        let light = self.light;
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                if t >= END || (!frozen && !window.is_visible()) {
                    return;
                }
                if t < 180. {
                    for Shade { bounds, color, start, end, fade } in panels.into_iter().flatten() {
                        paint(window, bounds, color, fade * (1. - ramp(t, start, end)), 0.);
                    }
                }
                let a = j.anchors.get();
                let mint = rgb(if light { 0x09725f } else { 0x99f4d9 });
                if t < 265. {
                    route(window, a.branch, mint, t);
                    if let Some(tab) = a.tab {
                        tab_light(window, tab, mint, t);
                    }
                }
                if t > 190.
                    && let Some((line, range)) = a.focus
                {
                    focus(window, line, range, mint, light, t);
                }
            },
        )
        .size_full()
    }
}

fn ramp(t: f32, start: f32, end: f32) -> f32 {
    let v = ((t - start) / (end - start)).clamp(0., 1.);
    v * v * (3. - 2. * v)
}

fn peak(t: f32, start: f32, at: f32, end: f32) -> f32 {
    ramp(t, start, at) * (1. - ramp(t, at, end))
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

fn paint(window: &mut Window, bounds: Rect, mut color: Rgba, opacity: f32, radius: f32) {
    if opacity > 0. && bounds.size.width > px(0.) && bounds.size.height > px(0.) {
        color.a *= opacity;
        window.paint_quad(fill(bounds, color).corner_radii(px(radius)));
    }
}

fn glow(window: &mut Window, x: f32, y: f32, color: Rgba, radius: f32, opacity: f32) {
    for step in (1..=8).rev() {
        let r = step as f32 * radius / 8.;
        paint(window, rect(x - r, y - r, 2. * r, 2. * r), color, opacity * (9 - step) as f32 / 32., r);
    }
}

fn route(window: &mut Window, branch: [Option<(Rect, f32)>; 3], mut mint: Rgba, t: f32) {
    let mut stops = [(0., 0.); 3];
    let mut count = 0;
    for (i, row) in branch.iter().enumerate() {
        let Some((b, indent)) = row else { continue };
        let j = i as f32;
        let a = peak(t, 7. + j * 38., 50. + j * 43., 133. + j * 51.);
        paint(window, *b, mint, 0.16 * a, 11.);
        stops[count] = (f32::from(b.left()) + indent, f32::from(b.center().y));
        count += 1;
    }
    let a = peak(t, 15., 99., 195.);
    if count == 0 || a <= 0. || branch[2].is_none() {
        return;
    }
    let p = ((t - 20.) / 110.).clamp(0., 1.) * (count - 1) as f32;
    let (mut x, mut y) = stops[0];
    for (i, &(nx, ny)) in stops[1..count].iter().enumerate() {
        let local = p - i as f32;
        let tx = x + (nx - x) * ramp(local, 0.58, 1.);
        let ty = y + (ny - y) * ramp(local, 0., 0.72);
        paint(window, rect(x - 0.75, y, 1.5, ty - y), mint, a, 0.75);
        paint(window, rect(tx.min(x), ty - 0.75, (tx - x).abs(), 1.5), mint, a, 0.75);
        (x, y) = (tx, ty);
        if local < 1. {
            break;
        }
    }
    glow(window, x, y, mint, 22., 0.55 * a);
    let mut star = PathBuilder::fill();
    for i in 0..8 {
        let angle = std::f32::consts::FRAC_PI_4 * i as f32 + 0.33 * (2. - p);
        let r = if i % 2 == 0 { 6.5 } else { 2. };
        let at = point(px(x + r * angle.cos()), px(y + r * angle.sin()));
        if i == 0 { star.move_to(at) } else { star.line_to(at) }
    }
    star.close();
    if let Ok(path) = star.build() {
        mint.a *= a;
        window.paint_path(path, mint);
    }
}

fn tab_light(window: &mut Window, tab: Rect, mint: Rgba, t: f32) {
    let a = peak(t, 119., 189., 265.);
    if a <= 0. {
        return;
    }
    let width = f32::from(tab.size.width);
    let x = f32::from(tab.left()) + 18. + (width - 36.) * ramp(t, 119., 253.);
    let y = f32::from(tab.top()) + 1.6;
    glow(window, x, y + 3., mint, 32., 0.25 * a);
    window.with_content_mask(Some(gpui::ContentMask { bounds: tab }), |window| {
        for i in -14..14 {
            let offset = i as f32 * 4.;
            paint(window, rect(x + offset, y - 1.4, 4., 2.8), mint, a * (1. - offset.abs() / 56.), 0.);
        }
    });
}

fn focus(window: &mut Window, line: Rect, [left, right, caret]: [f32; 3], mint: Rgba, light: bool, t: f32) {
    let a = peak(t, 190., 268., END);
    let inset = 1. + 88. * (1. - ((t - 190.) / 180.).clamp(0., 1.)).powi(3);
    let (x, y) = (f32::from(line.left()), f32::from(line.top()));
    let h = f32::from(line.size.height);
    let color = rgb(if light { 0x356acb } else { 0xabcaff });
    window.with_content_mask(Some(gpui::ContentMask { bounds: line }), |window| {
        paint(window, line, color, 0.07 * a, 0.);
        paint(window, rect(x + 18., y + 3., 3., h - 6.), mint, a, 1.5);
        paint(window, rect(x + left, y, right - left, h), color, 0.25 * a, 3.);
        glow(window, x + caret, y + h / 2., color, 15., 0.52 * a);
        for (start, d) in [(left, -1.), (right, 1.)] {
            for i in 0..10 {
                let u = i as f32;
                let tx = x + start + d * (inset - 4. * u) - 2.;
                for ty in [y, y + h - 1.4] {
                    paint(window, rect(tx, ty, 4., 1.4), color, a * (1. - u / 10.), 0.);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Position;
    use crate::workbench::part_grid::tests::{open, stores};
    use config::{registry::Registry, service::Settings};

    #[test]
    fn route_tab_and_focus_finish_within_four_hundred_ms() {
        for (start, high, end) in [(15., 99., 195.), (119., 189., 265.), (190., 268., END)] {
            assert_eq!(peak(start, start, high, end), 0.);
            assert_eq!(peak(high, start, high, end), 1.);
            assert_eq!(peak(end, start, high, end), 0.);
            assert_eq!(peak(END, start, high, end), 0.);
        }
        assert_eq!(END, 400.);
    }

    #[gpui::test]
    fn restoring_tracks_real_controls_and_lets_the_first_keystroke_replace_the_selection(app: &mut gpui::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("jde-returning-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("User")).unwrap();
        let file = dir.join("flight.txt");
        std::fs::write(&file, "orbit").unwrap();
        let (w, cx) = open(Some(dir.clone()), &stores(), app);
        let selected = Selection { anchor: Position::new(0, 1), head: Position::new(0, 4) };
        w.update_in(cx, |w, window, cx| {
            *w.settings.lock().unwrap() = Settings::load(Registry::with_extensions(&[]), dir.join("User"), None);
            w.update_setting("workbench.reduceMotion", serde_json::json!("off"));
            w.open_file(file, true, window, cx);
            w.editors.active_mut().unwrap().set_selections(vec![selected]);
            w.editor_focus.focus(window, cx);
            w.begin_returning();
            w.returning.seek_ms(Some(98));
            cx.notify();
        });
        cx.run_until_parked();
        for at in [98, 189, 268] {
            w.update(cx, |w, cx| {
                w.returning.seek_ms(Some(at));
                cx.notify();
            });
            cx.update(|window, cx| drop(window.draw(cx)));
            w.read_with(cx, |w, _| {
                let anchors = w.returning.0.as_ref().unwrap().anchors.get();
                assert!(anchors.branch[2].is_some(), "the active file is visible");
                assert!(anchors.tab.is_some(), "the active tab is visible");
                let (_, [left, right, _]) = anchors.focus.expect("selection is visible");
                assert!(right > left);
                assert_eq!(w.editors.active().unwrap().selection(), selected);
            });
        }
        cx.simulate_keystrokes("x");
        cx.run_until_parked();
        w.read_with(cx, |w, _| assert_eq!(w.editors.active().unwrap().document().lines[0], "oxt"));
        w.update_in(cx, |w, window, cx| {
            assert!(w.returning_layer(window, cx).is_none());
            w.begin_returning();
            w.returning.seek_ms(Some(400));
            assert!(w.returning_layer(window, cx).is_none());
            w.update_setting("workbench.reduceMotion", serde_json::json!("on"));
            w.begin_returning();
            w.returning.seek_ms(Some(0));
            assert!(w.returning_layer(window, cx).is_none());
            assert!(w.returning.0.is_none());
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui::test]
    fn snow_and_returning_allow_text_selection_and_resizing(app: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton, VisualTestContext};

        let dir = std::env::temp_dir().join(format!("jde-winter-hit-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("User")).unwrap();
        let file = dir.join("flight.txt");
        std::fs::write(&file, "orbital").unwrap();
        let (w, cx) = open(Some(dir.clone()), &stores(), app);
        w.update_in(cx, |w, window, cx| {
            // Exercise both overlays even if the host requests reduced motion.
            *w.settings.lock().unwrap() = Settings::load(Registry::with_extensions(&[]), dir.join("User"), None);
            w.update_setting("workbench.reduceMotion", serde_json::json!("off"));
            w.open_file(file, true, window, cx);
            // Start the drag outside this range. A press on selected text moves it.
            w.editors.active_mut().unwrap().set_selections(vec![Selection { anchor: Position::new(0, 3), head: Position::new(0, 7) }]);
            w.editor_focus.focus(window, cx);
            w.theme.settings_id = "JDE Evergreen".into();
            w.winter.seek_ms(Some(14_000));
            w.begin_returning();
            w.returning.seek_ms(Some(268));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| drop(window.draw(cx)));
        let (line, [left, right, _]) = w.read_with(cx, |w, _| {
            let journey = w.returning.0.as_ref().expect("return animation is active");
            journey.anchors.get().focus.expect("selection is visible")
        });
        let drag = |cx: &mut VisualTestContext, from, to| {
            cx.simulate_mouse_move(from, None, Modifiers::none());
            cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
            cx.run_until_parked();
        };
        let col = |i: f32| point(line.left() + px(left + (right - left) * (i - 3.) / 4.), line.center().y);
        drag(cx, col(1.), col(5.));
        w.read_with(cx, |w, _| {
            let selection = w.editors.active().unwrap().selection();
            assert_eq!(selection.anchor, Position::new(0, 1));
            assert_eq!(selection.head, Position::new(0, 5));
        });
        let side = |cx: &mut VisualTestContext| w.read_with(cx, |w, _| w.part_grid.grid.as_ref().unwrap().part_bounds(Part::SideBar).unwrap());
        let [x, _, width, _] = side(cx);
        let edge = point(px(x + width), px(300.));
        drag(cx, edge, edge + point(px(40.), px(0.)));
        assert_eq!(side(cx)[2], width + 40.);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
