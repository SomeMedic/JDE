//! Short, interruptible entrances for the preview's built-in pages. Keep the
//! original element tree and its focus/scroll handles throughout navigation.
use super::{Curve, Swap, Workbench};
use gpui::{Styled, Window, px};
use std::time::Instant;

const ENTER_MS: u64 = 196;
const TURN_MS: u64 = 156;

#[derive(Clone, Copy, Default)]
struct Page {
    swap: Swap<Option<usize>>,
}

#[derive(Clone, Copy, Default)]
pub(in crate::workbench) struct Passage {
    remaining: f32,
    direction: f32,
}

impl Page {
    fn sample(&mut self, index: usize, now: Instant, enabled: bool) -> Passage {
        let swap = &mut self.swap;
        // An empty slot has a real starting position. A different section inside
        // the same slot instead enters from the side the reader is moving to.
        swap.current.get_or_insert(None);
        swap.update(Some(index), now, enabled, |old| (if old.is_none() { ENTER_MS } else { TURN_MS }, Curve::Enter));
        let Some(track) = swap.track else { return Passage::default() };
        let direction = match swap.previous.flatten() {
            None => 0.,
            Some(old) if old > index => -1.,
            Some(_) => 1.,
        };
        Passage { remaining: 1. - track.sample(now), direction }
    }
}

impl Passage {
    /// The title leads the content by a few milliseconds. Never hide a
    /// control or wait to install its click handler, even on the first frame.
    fn weight(self, beat: usize) -> f32 {
        (self.remaining * (1. + beat.min(3) as f32 * 0.18)).min(1.)
    }

    pub(in crate::workbench) fn fade<T: Styled>(self, element: T, beat: usize) -> T {
        if self.remaining == 0. { element } else { element.opacity(1. - 0.55 * self.weight(beat)) }
    }

    pub(in crate::workbench) fn reveal<T: Styled>(self, element: T, beat: usize) -> T {
        if self.remaining == 0. {
            return element;
        }
        let amount = self.weight(beat);
        let element = self.fade(element, beat);
        if self.direction == 0. { element.top(px(((5. + beat.min(3) as f32) * amount).round())) } else { element.left(px((9. * amount * self.direction).round())) }
    }
}

impl Workbench {
    // Only the shade survives a close. Focus, input and the editor itself
    // are released synchronously, including on an interrupted entrance.
    pub(in crate::workbench) fn modal_shade(&self, open: bool, window: &Window) -> f32 {
        let motion = &self.part_grid.motion;
        let mut shade = motion.scrim.get();
        if shade.current.unwrap_or(false) == open && shade.track.is_none() {
            return if open { 1. } else { 0. };
        }
        shade.current.get_or_insert(false);
        let enabled = self.glide_enabled() && !self.theme.kind.is_high_contrast();
        shade.update(open, motion.now(shade.track), enabled, |_| (if open { 148 } else { 108 }, Curve::Enter));
        motion.scrim.set(shade);
        let progress = shade.progress(motion, window);
        if open { progress } else { 1. - progress }
    }

    /// GPUI owns a separate, ephemeral slot per window and split. Once the page
    /// leaves the tree its state expires, so reopening the same page works too.
    pub(in crate::workbench) fn service_passage(&self, slot: &'static str, index: usize, window: &mut Window) -> Passage {
        self.page_motion(slot, index, true, window)
    }

    /// A parent already handles the first entrance of these nested controls.
    pub(in crate::workbench) fn section_passage(&self, slot: &'static str, index: usize, window: &mut Window) -> Passage {
        self.page_motion(slot, index, false, window)
    }

    fn page_motion(&self, slot: &'static str, index: usize, enter: bool, window: &mut Window) -> Passage {
        let motion = &self.part_grid.motion;
        window.with_global_id((slot, self.editors.id as usize).into(), |id, window| {
            window.with_element_state(id, |page: Option<Page>, window| {
                let animate = enter || page.is_some();
                let mut page = page.unwrap_or_default();
                if page.swap.current == Some(Some(index)) && page.swap.track.is_none() {
                    return (Passage::default(), page);
                }
                let now = motion.now(page.swap.track);
                let frame = page.sample(index, now, animate && self.glide_enabled() && !self.theme.kind.is_high_contrast());
                #[cfg(test)]
                let frame = if let Some(track) = page.swap.track
                    && motion.seek.get().is_some()
                {
                    page.sample(index, motion.now(Some(track)), true)
                } else {
                    frame
                };
                if frame.remaining > 0. {
                    motion.redraw(window);
                }
                (frame, page)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn repaint_does_not_restart_the_entrance_or_schedule_idle_work() {
        let start = Instant::now();
        let mut page = Page::default();
        let first = page.sample(0, start, true);
        assert_eq!((first.remaining, first.direction), (1., 0.));
        let mid = page.sample(0, start + Duration::from_millis(52), true);
        assert!(mid.remaining > 0. && mid.remaining < 1.);
        assert!(mid.weight(2) > mid.weight(0));
        for ms in [ENTER_MS, ENTER_MS + 1, 10_000] {
            assert_eq!(page.sample(0, start + Duration::from_millis(ms), true).remaining, 0.);
            assert!(page.swap.track.is_none());
        }
    }

    #[test]
    fn already_visible_section_turns_both_ways_and_reverses_from_partial_travel() {
        let start = Instant::now();
        let mut page = Page::default();
        assert_eq!(page.sample(1, start, false).remaining, 0.);
        let forward = page.sample(3, start, true);
        assert_eq!((forward.remaining, forward.direction), (1., 1.));
        let now = start + Duration::from_millis(42);
        let travelled = 1. - page.sample(3, now, true).remaining;
        let back = page.sample(1, now, true);
        assert_eq!(back.direction, -1.);
        assert!(back.remaining > 0. && back.remaining < 1.);
        assert!((back.remaining - travelled).abs() < 0.0001);
        assert_eq!(page.sample(1, now + Duration::from_millis(TURN_MS), true).remaining, 0.);
    }

    #[test]
    fn reduced_motion_cancels_the_active_turn_and_does_not_replay_it() {
        let now = Instant::now();
        let mut page = Page::default();
        assert_eq!(page.sample(0, now, false).remaining, 0.);
        assert_eq!(page.sample(1, now, true).remaining, 1.);
        assert_eq!(page.sample(1, now, false).remaining, 0.);
        assert_eq!(page.sample(1, now, true).remaining, 0.);
        assert!(page.swap.track.is_none());
    }
}
