//! `editor.smoothScrolling` (scrollable.ts `setScrollPositionSmooth`, viewLayout.ts `SMOOTH_SCROLLING_TIME`): a
//! cursor reveal or a mouse wheel notch moves the scroll position over 125 ms. A reveal during the animation is
//! computed against its target (`getFutureViewport`). JDE on macOS separately samples pixel gestures at display time.

use std::time::{Duration, Instant};

use gpui::{Context, Task, TouchPhase, Window, WindowId};

use super::Workbench;
use crate::editor::smooth_scroll::SmoothScroll;
use crate::editor::{OpenEditor, Scroll, Viewport};
use crate::workbench::editor_options::SMOOTH_SCROLLING;

/// One animation frame at 120 Hz.
const FRAME: Duration = Duration::from_millis(8);

/// Bridge one missing display tick in a stream of pixel events. This is a deadline
/// after the last input, not a timer or an additional momentum animation.
const PIXEL_TAIL: Duration = Duration::from_millis(24);

pub(super) struct PixelScroll {
    window: WindowId,
    group: u32,
    model_id: u32,
    applied: Scroll,
    target: Scroll,
    last_event: Instant,
    sampled: Instant,
    down: bool,
    first: bool,
}

impl PixelScroll {
    fn pending(&self) -> bool {
        self.target != self.applied
    }

    fn top_at(&self, now: Instant) -> f32 {
        let deadline = self.last_event + PIXEL_TAIL;
        if now >= deadline {
            return self.target.top;
        }
        let fraction = now.saturating_duration_since(self.sampled).as_secs_f32() / (deadline - self.sampled).as_secs_f32();
        self.applied.top + ((self.target.top - self.applied.top) * fraction).round()
    }
}

pub(super) struct SmoothScrolling {
    /// The scrolled code editor: an unfocused one (a wheel over another cell, a group without the focus) included.
    group: u32,
    model_id: u32,
    animation: SmoothScroll,
    /// The position the last frame set; another one means a scroll set at once took over.
    applied: Scroll,
    _frames: Task<()>,
}

impl Workbench {
    /// Begin moving immediately and sample the remaining, already clamped
    /// distance at display time when input is slower than the display.
    pub(super) fn scroll_pixels(&mut self, x: f32, y: f32, fast: bool, phase: TouchPhase, window: &Window, cx: &mut Context<Self>) -> bool {
        let enabled = cfg!(all(target_os = "macos", feature = "jde-ui")) && window.is_window_active()
            && y != 0. && y.abs() >= x.abs() && matches!(phase, TouchPhase::Started | TouchPhase::Moved) && !self.is_motion_reduced();
        let group = self.editors.id;
        let viewport = self.editors.viewport;
        let id = window.window_handle().window_id();
        let editor = self.editors.active_mut().expect("the text area scrolls only with an editor open");
        let model_id = editor.model_id;
        let current = editor.scroll;
        let previous = self.pixel_scroll.take().filter(|s| s.window == id && s.group == group && s.model_id == model_id && s.applied == current);
        if let Some(s) = &previous {
            editor.scroll = s.target;
        }
        let moved = editor.scroll_by_wheel(x, y, fast, viewport);
        let target = editor.scroll;
        if !enabled || !moved || target == current {
            return target != current;
        }
        let now = cx.background_executor().now();
        let down = y < 0.;
        let distance = target.top - current.top;
        let prior = previous.as_ref().filter(|s| {
            phase == TouchPhase::Moved && down == s.down && now.saturating_duration_since(s.last_event) <= PIXEL_TAIL * 2
        });
        let first = prior.is_none() && distance.abs() >= 3. && previous.as_ref().is_none_or(|s| !s.pending());
        let continuous = prior.filter(|s| {
            distance.abs() >= 3. && ((!s.first && s.pending()) || now.saturating_duration_since(s.last_event) >= Duration::from_millis(12))
        });
        let pending = continuous.filter(|s| s.pending());
        if first {
            // Spending the whole first delta here leaves the display idle until
            // the second event plus one display tick. Reserve two ticks, but
            // catch up immediately if the next input already arrives at 120 Hz.
            editor.scroll.top = current.top + (distance / 3.).round();
        } else if continuous.is_some() {
            editor.scroll = current;
            cx.stop_propagation();
        }
        let stream = PixelScroll {
            window: id, group, model_id, applied: editor.scroll, target, last_event: now,
            sampled: pending.map_or(now, |s| s.sampled), down, first,
        };
        if stream.pending() && pending.is_none() {
            Self::queue_pixel_frame(&stream, window, cx);
        }
        self.pixel_scroll = Some(stream);
        continuous.is_none()
    }

    fn queue_pixel_frame(stream: &PixelScroll, window: &Window, cx: &Context<Self>) {
        let weak = cx.weak_entity();
        let (group, model_id, sampled) = (stream.group, stream.model_id, stream.sampled);
        window.on_next_frame(move |window, cx| {
            let _ = weak.update(cx, |workbench, cx| {
                // A cancelled gesture can still have a callback in the window's queue.
                let Some(s) = &workbench.pixel_scroll else { return };
                if !s.pending() || (s.group, s.model_id, s.sampled) != (group, model_id, sampled) || s.window != window.window_handle().window_id() {
                    return;
                }
                // Avoid collecting the list of groups or swapping editor state on each ordinary tick.
                if workbench.editors.id == group && workbench.editors.active().is_some_and(|e| e.model_id == model_id) {
                    workbench.pixel_frame(window, cx);
                } else if workbench.editors.id != group && workbench.editors.group(group).is_none() {
                    workbench.pixel_scroll = None;
                } else {
                    workbench.with_group(group, |w| w.with_code_editor(model_id, |w| w.pixel_frame(window, cx)));
                }
            });
        });
    }

    fn pixel_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(s) = &mut self.pixel_scroll else { return };
        let viewport = self.editors.viewport;
        let Some(editor) = self.editors.active_mut().filter(|e| e.model_id == s.model_id && e.scroll == s.applied) else {
            self.pixel_scroll = None;
            return;
        };
        let now = cx.background_executor().now();
        let top = if window.is_window_active() { s.top_at(now) } else { s.target.top };
        let changed = editor.set_scroll(top, s.target.left, viewport);
        s.sampled = now;
        s.applied = editor.scroll;
        if top != editor.scroll.top || s.target.left != editor.scroll.left {
            self.pixel_scroll = None;
        } else if s.pending() {
            Self::queue_pixel_frame(s, window, cx);
        }
        if changed {
            self.editor_scrolled(cx);
        }
    }

    /// Runs `scroll` on the active editor from the future scroll position and, with `editor.smoothScrolling`,
    /// animates from the current one to where it lands. Returns whether the editor scrolled.
    pub(super) fn scroll_smoothly(&mut self, cx: &mut Context<Self>, scroll: impl FnOnce(&mut OpenEditor, Viewport)) -> bool {
        self.pixel_scroll = None;
        let smooth = self.active_editor_option(&SMOOTH_SCROLLING);
        let viewport = self.editors.viewport;
        let running = self.smooth_scrolling.take();
        let editor = self.editors.active_mut().expect("an editor scrolls only while open");
        let current = editor.scroll;
        let running = running.filter(|running| running.model_id == editor.model_id && running.applied == current);
        if let Some(running) = &running {
            editor.scroll = Scroll { top: running.animation.to.0, left: running.animation.to.1 };
        }
        let future = editor.scroll;
        scroll(editor, viewport);
        let target = editor.scroll;
        if !smooth || target == current {
            return target != current;
        }
        editor.scroll = current;
        if let Some(running) = running.filter(|_| target == future) {
            self.smooth_scrolling = Some(running);
            return false;
        }
        let model_id = editor.model_id;
        let animation = SmoothScroll::start((current.top, current.left), (target.top, target.left), (viewport.height, viewport.width), cx.background_executor().now());
        let frames = cx.spawn(async move |workbench, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let Ok(true) = workbench.update(cx, |workbench, cx| workbench.smooth_scroll_frame(cx)) else { break };
            }
        });
        self.smooth_scrolling = Some(SmoothScrolling { group: self.editors.id, model_id, animation, applied: current, _frames: frames });
        false
    }

    /// A scroll already made from `current` (a find reveal), animated as `scroll_smoothly` would.
    pub(super) fn animate_scroll_from(&mut self, current: Scroll, cx: &mut Context<Self>) -> bool {
        let editor = self.editors.active_mut().expect("an editor scrolls only while open");
        let target = std::mem::replace(&mut editor.scroll, current);
        self.scroll_smoothly(cx, |editor, _| editor.scroll = target)
    }

    /// Moves the editor to the animation's position now; false once it is done or another scroll took over.
    fn smooth_scroll_frame(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(&SmoothScrolling { group, model_id, .. }) = self.smooth_scrolling.as_ref() else { return false };
        if !self.editors.group_ids_mru().contains(&group) {
            self.smooth_scrolling = None;
            return false;
        }
        self.with_group(group, |workbench| workbench.with_code_editor(model_id, |workbench| workbench.smooth_scroll_step(cx)))
    }

    fn smooth_scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        let viewport = self.editors.viewport;
        let Some(running) = &mut self.smooth_scrolling else { return false };
        let Some(editor) = self.editors.active_mut().filter(|editor| editor.model_id == running.model_id && editor.scroll == running.applied) else {
            self.smooth_scrolling = None;
            return false;
        };
        let (top, left, done) = running.animation.tick(cx.background_executor().now());
        editor.set_scroll(top, left, viewport);
        running.applied = editor.scroll;
        if done {
            self.smooth_scrolling = None;
        }
        self.editor_scrolled(cx);
        !done
    }
}

#[cfg(test)]
mod tests;
