//! Evergreen is a paint-only sibling of the grid. A weather tick invalidates this entity,
//! never the workbench, editor, tree or terminal. All dimensions below are logical pixels.
mod paint;
mod snow;

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AppContext, Context, Entity, IntoElement, MouseMoveEvent, Render, ScrollHandle,
    Styled, Subscription, Task, Window, canvas,
};

use super::{SideBarView, Workbench, layout::Part};
use snow::{Breeze, Sky};

#[derive(Default)]
pub(super) struct Winter {
    layer: Option<Entity<Layer>>,
    #[cfg(test)]
    seek: Option<u64>,
}

#[cfg(test)]
impl Winter {
    pub(super) fn seek_ms(&mut self, ms: Option<u64>) {
        self.seek = ms;
    }
}

type Rect = [f32; 4];

#[derive(Default, Debug, Clone, Copy, PartialEq)]
struct Geometry {
    width: f32,
    height: f32,
    title: f32,
    status: f32,
    rail: Option<Rect>,
    side: Option<Rect>,
    editor: Option<Rect>,
    panel: Option<Rect>,
    auxiliary: Option<Rect>,
}

impl Workbench {
    pub(super) fn winter_layer(
        &mut self,
        enabled: bool,
        snow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !enabled {
            self.winter.layer = None;
            return None;
        }
        let grid = self.part_grid.grid.as_ref()?;
        let title = if self.shows_custom_title_bar(window) { self.title_bar_height(false) } else { 0. };
        let status = if self.is_status_bar_visible() { self.status_bar_height() } else { 0. };
        let [width, middle] = grid.dimensions();
        let height = f32::from(window.viewport_size().height);
        let mut geometry = Geometry { width, height, title, status, ..Default::default() };
        for (part, mut rect) in grid.bounds() {
            rect[1] += height - status - middle;
            let slot = match part {
                Part::ActivityBar => &mut geometry.rail,
                Part::SideBar => &mut geometry.side,
                Part::Editor => &mut geometry.editor,
                Part::Panel => &mut geometry.panel,
                Part::AuxiliaryBar => &mut geometry.auxiliary,
            };
            *slot = Some(rect);
        }
        let reduced = self.is_motion_reduced() || cx.reduce_motion();
        let explorer = (self.side_bar_view == SideBarView::Explorer && self.folder.is_some()).then(|| self.explorer.scroll.clone());
        let terminal = self.terminal_view_visible();
        #[cfg(test)]
        let seek = self.winter.seek;
        let layer = self.winter.layer.get_or_insert_with(|| cx.new(|cx| Layer::new(window, cx)));
        layer.update(cx, |layer, _| {
            layer.geometry = geometry;
            layer.explorer = explorer;
            layer.terminal = terminal;
            layer.configure(snow, reduced);
            #[cfg(test)]
            layer.seek(seek);
        });
        Some(layer.clone().into_any_element())
    }
}

struct Layer {
    geometry: Geometry,
    explorer: Option<ScrollHandle>,
    terminal: bool,
    sky: Option<Sky>,
    breeze: Breeze,
    decor: paint::Decor,
    reduced: bool,
    previous: Option<Instant>,
    pending: Option<Task<()>>,
    _visibility: Subscription,
    #[cfg(test)]
    fixed_frame: Option<u64>,
    #[cfg(test)]
    timer_wakes: usize,
}

impl Layer {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            geometry: Geometry::default(),
            explorer: None,
            terminal: false,
            sky: None,
            breeze: Breeze::default(),
            decor: paint::Decor::default(),
            reduced: false,
            previous: None,
            pending: None,
            _visibility: cx.observe_window_visibility(window, |this, _, window, cx| {
                this.stop();
                if window.is_visible() {
                    cx.notify();
                }
            }),
            #[cfg(test)]
            fixed_frame: None,
            #[cfg(test)]
            timer_wakes: 0,
        }
    }

    fn stop(&mut self) {
        self.pending = None;
        self.previous = None;
        self.breeze = Breeze::default();
    }

    fn configure(&mut self, snow: bool, reduced: bool) {
        if reduced != self.reduced || snow != self.sky.is_some() {
            self.stop();
        }
        self.reduced = reduced;
        if reduced {
            self.decor = paint::Decor::default();
        }
        if snow {
            self.sky.get_or_insert_with(Sky::default).layout(self.geometry);
        } else {
            // Disabling snow clears even a hidden or reduced-motion window's banks.
            self.sky = None;
        }
    }

    #[cfg(test)]
    fn seek(&mut self, ms: Option<u64>) {
        if self.fixed_frame == ms { return; }
        self.fixed_frame = ms;
        self.stop();
        self.decor = paint::Decor::default();
        if let Some(ms) = ms {
            if let Some(sky) = self.sky.as_mut() {
                *sky = Sky::default();
                sky.layout(self.geometry);
            }
            for frame in 0..(ms.min(60_000) * 30 / 1000) {
                let x = self.geometry.width - 372. + (frame as f32 - 420.) * 10.;
                let pointer = (420..442).contains(&frame).then_some([x, 38.]);
                self.step(1. / 30., pointer);
            }
        }
    }

    fn step(&mut self, dt: f32, pointer: Option<[f32; 2]>) -> bool {
        self.breeze.track(pointer, dt);
        if let Some(sky) = self.sky.as_mut() {
            sky.advance(dt, self.breeze);
        }
        self.decor.advance(dt, self.breeze, self.geometry) || self.sky.is_some()
    }
}

impl Render for Layer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let animate = window.is_visible() && !self.reduced && !cx.reduce_motion();
        #[cfg(test)]
        let animate = animate && self.fixed_frame.is_none();
        let mut watch_pointer = false;
        if animate {
            let now = Instant::now();
            let dt = self.previous.replace(now).map_or(1. / 30., |last| (now - last).as_secs_f32().min(0.05));
            let p = window.mouse_position();
            let moving = self.step(dt, window.is_window_hovered().then(|| [p.x.into(), p.y.into()]));
            if moving && self.pending.is_none() {
                // Speeds are time based. Cap the decorative wake-ups even on ProMotion.
                self.pending = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(Duration::from_millis(32)).await;
                    let _ = view.update(cx, |layer, cx| {
                        layer.pending = None;
                        #[cfg(test)]
                        {
                            layer.timer_wakes += 1;
                        }
                        cx.notify();
                    });
                }));
            } else if !moving {
                self.previous = None;
                watch_pointer = true;
            }
        } else {
            self.pending = None;
            self.previous = None;
        }
        let layer = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                // No hitbox or event cancellation. Drag, text selection and resize see their original targets.
                if watch_pointer {
                    let weak = layer.downgrade();
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
                        if phase.capture() {
                            let _ = weak.update(cx, |_, cx| cx.notify());
                        }
                    });
                }
                let view = layer.read(cx);
                let still = view.reduced || cx.reduce_motion();
                if !still && let Some(sky) = view.sky.as_ref() {
                    sky.paint(window, cx);
                }
                view.decor.paint(view, window, cx);
            },
        ).absolute().inset_0().size_full()
    }
}

#[cfg(test)]
mod tests;
