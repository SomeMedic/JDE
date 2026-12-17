//! The reveal belongs to the session, not to the result list. Only the small illustration
//! requests repeating frames. A new query discards its pending wake-up with its scene.
use std::time::{Duration, Instant};

use crate::workbench::{
    Workbench,
    art::{self, Wait},
};
use gpui::{Animation, AnimationExt, AnyElement, AnyView, AppContext, Context, Entity, Hsla, Render, StyleRefinement, Task, Window, div, prelude::*, px};

pub(super) const OPEN: Duration = Duration::from_millis(180);
pub(super) const CLOSE: Duration = Duration::from_millis(120);
const PAUSE: Duration = Duration::from_millis(420);
pub(crate) const LONG: Duration = Duration::from_millis(1200);

#[derive(Clone, Copy, Default)]
pub(super) struct Curtain {
    start: Option<Instant>,
    from: f32,
    to: f32,
    duration: Duration,
}

impl Curtain {
    pub(super) fn turn(&mut self, now: Instant, open: bool, instant: bool) {
        let from = self.at(now);
        let to = if open { 1. } else { 0. };
        let duration = if instant { Duration::ZERO } else { (if open { OPEN } else { CLOSE }).mul_f32((from - to).abs()) };
        *self = Self { start: Some(now), from, to, duration };
    }

    pub(super) fn at(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return self.to;
        }
        let t = (now.saturating_duration_since(self.start.unwrap_or(now)).as_secs_f32() / self.duration.as_secs_f32()).min(1.);
        self.from + (self.to - self.from) * (1. - (1. - t).powi(3))
    }

    pub(super) fn remaining(&self, now: Instant) -> Duration {
        self.duration.saturating_sub(now.saturating_duration_since(self.start.unwrap_or(now)))
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub(in crate::workbench) enum Cue {
    Empty,
    Waiting(Wait),
}

impl Cue {
    fn delay(self) -> Duration {
        if self == Self::Empty { PAUSE } else { LONG }
    }

    fn period(self) -> Duration {
        if self == Self::Empty { Duration::from_millis(4800) } else { Duration::from_secs(6) }
    }

    fn paint(self, size: f32, phase: f32, color: Hsla) -> AnyElement {
        match self {
            Self::Empty => art::vesper(size, phase),
            Self::Waiting(kind) => art::waiting(kind, size, phase, color),
        }
    }
}

struct Illustration {
    cue: Cue,
    size: f32,
    color: Hsla,
    since: Instant,
}

impl Render for Illustration {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let period = self.cue.period();
        let elapsed = cx.background_executor().now().saturating_duration_since(self.since);
        let phase = (elapsed.as_secs_f32() / period.as_secs_f32()).fract();
        let layer = div().size_full().child(self.cue.paint(self.size, phase, self.color));
        // No detached repaint timer. Removing the cached child also ends its frame requests.
        if window.is_window_active() {
            layer.with_animation("jde-story-loop", Animation::new(period).repeat().with_max_fps(30.), |frame, _| frame).into_any_element()
        } else {
            layer.into_any_element()
        }
    }
}

pub(crate) struct Story {
    pub(in crate::workbench) cue: Cue,
    start: Instant,
    actor: Entity<Illustration>,
    _wake: Option<Task<()>>,
    #[cfg(all(test, feature = "screenshot"))]
    pub(crate) frozen: Option<f32>,
}

impl Story {
    pub(in crate::workbench) fn new(cue: Cue, since: Instant, size: f32, color: Hsla, cx: &mut Context<Workbench>) -> Self {
        let start = since + cue.delay();
        let actor = cx.new(|_| Illustration { cue, size, color, since: start });
        let wake = (start > cx.background_executor().now()).then(|| {
            cx.spawn(async move |owner, cx| {
                cx.background_executor().timer(start.saturating_duration_since(cx.background_executor().now())).await;
                let _ = owner.update(cx, |_, cx| cx.notify());
            })
        });
        Self {
            cue,
            start,
            actor,
            _wake: wake,
            #[cfg(all(test, feature = "screenshot"))]
            frozen: None,
        }
    }

    pub(crate) fn visible(&self, now: Instant) -> bool {
        #[cfg(all(test, feature = "screenshot"))]
        if let Some(phase) = self.frozen {
            return phase >= 0.;
        }
        now >= self.start
    }

    pub(crate) fn draw(&self, reduced: bool, cx: &mut Context<Workbench>) -> Option<AnyElement> {
        if !self.visible(cx.background_executor().now()) {
            return None;
        }
        let actor = self.actor.read(cx);
        #[cfg(all(test, feature = "screenshot"))]
        if let Some(phase) = self.frozen {
            return Some(actor.cue.paint(actor.size, phase, actor.color));
        }
        if reduced {
            return Some(actor.cue.paint(actor.size, 0., actor.color));
        }
        Some(AnyView::from(self.actor.clone()).cached(StyleRefinement::default().size(px(actor.size)).flex_none()).into_any_element())
    }
}

impl Workbench {
    pub(crate) fn new_progress_story(&mut self, since: Instant, title: &str, cx: &mut Context<Self>) -> Story {
        let title = title.to_lowercase();
        let kind = if ["index", "search", "индекс", "поиск"].iter().any(|needle| title.contains(needle)) {
            Wait::Scanner
        } else {
            self.quick_inputs.long_waits = self.quick_inputs.long_waits.wrapping_add(1);
            if self.quick_inputs.long_waits.is_multiple_of(10) { Wait::Orbit } else { Wait::Constellation }
        };
        Story::new(Cue::Waiting(kind), since, 90., self.color("focusBorder").into(), cx)
    }

    pub(crate) fn long_progress_story(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.quick_inputs.current().is_some() || self.auxiliary_windows.active().is_some() {
            return None;
        }
        let now = cx.background_executor().now();
        let story = self.notifications.progress.values().filter_map(|task| task.story.as_ref()).filter(|s| s.visible(now)).max_by_key(|s| s.start);
        #[cfg(all(test, feature = "screenshot"))]
        let story = self.quick_inputs.capture_wait.as_ref().or(story);
        let layer = story?.draw(self.is_motion_reduced(), cx)?;
        Some(div().absolute().bottom(px(self.status_bar_height() + 8.)).right(px(24.)).child(layer))
    }

    pub(in crate::workbench) fn palette_cue(&mut self, id: i64, value: &str, cue: Option<Cue>, cx: &mut Context<Self>) {
        if self.quick_inputs.visible != Some(id) {
            return;
        }
        let now = cx.background_executor().now();
        let color = self.color("focusBorder").into();
        let inputs = &mut self.quick_inputs;
        if inputs.typed.as_ref().is_none_or(|(last, _)| last != value) {
            inputs.typed = Some((value.to_owned(), now));
            inputs.story = None;
        }
        if inputs.story.as_ref().map(|s| s.cue) != cue {
            let since = inputs.typed.as_ref().map_or(now, |(_, time)| *time);
            inputs.story = cue.map(|cue| Story::new(cue, since, 186., color, cx));
        }
    }

    #[cfg(all(test, feature = "screenshot"))]
    pub(in crate::workbench) fn capture_palette_stage(&mut self, value: &str, reveal: f32, phase: f32, window: &mut Window, cx: &mut Context<Self>) {
        if value.is_empty() {
            self.hide_quick_input(true, window, cx);
            self.flush_quick_input_events(window, cx);
            self.quick_inputs.closing = None;
            self.quick_inputs.curtain = Curtain::default();
        } else {
            self.show_quick_access(value, false, false, window, cx);
            self.quick_inputs.curtain = Curtain { to: reveal, ..Default::default() };
            if let Some(story) = &mut self.quick_inputs.story {
                story.frozen = Some(phase);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversible_shutter_preserves_position_and_deadline() {
        let start = Instant::now();
        let mut shutter = Curtain::default();
        shutter.turn(start, true, false);
        assert_eq!(shutter.at(start), 0.);
        assert_eq!(shutter.at(start + OPEN), 1.);
        shutter.turn(start + OPEN, false, false);
        let mid = start + OPEN + CLOSE / 2;
        let here = shutter.at(mid);
        assert!(here > 0. && here < 1.);
        assert_eq!(shutter.at(start + OPEN + CLOSE), 0.);
        shutter.turn(mid, true, false);
        assert_eq!(shutter.at(mid), here);
        assert_eq!(shutter.at(mid + OPEN), 1.);
        shutter.turn(mid, false, true);
        assert_eq!(shutter.at(mid), 0.);
        shutter.turn(mid, true, true);
        assert_eq!(shutter.at(mid), 1.);
    }
}
