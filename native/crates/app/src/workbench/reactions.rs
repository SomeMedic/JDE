//! One-shot decorations for confirmed operations. A task owns its launch token until
//! its first completion. A watcher reports success when it goes idle, never when killed.
//! These layers only paint in the tab action, the free space in the terminal title
//! and the status bar. They neither write to the PTY nor grab focus or input.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use gpui::{Div, PathBuilder, Rgba, canvas, div, point, prelude::*, px, rgb};

use super::{Workbench, art, transition};
use crate::testing::{ResultState, TestResult};

const SIGNATURE_MS: u64 = 440;
const PARTNER_MS: u64 = 140;
const SAVED_MS: u64 = 900;
// Preview threshold. Keep the trial value separate from the approved timing curves.
const LONG_BUILD: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Job {
    Task,
    Watcher(u32),
    Build,
    Tests,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Gesture {
    Dock,
    Catch,
    Flip,
}

impl Gesture {
    fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Dock => 820,
            Self::Catch => 1250,
            Self::Flip => 1500,
        })
    }

    fn for_job(job: Job, elapsed: Duration) -> Self {
        match job {
            Job::Task | Job::Watcher(_) => Self::Dock,
            Job::Build if elapsed < LONG_BUILD => Self::Catch,
            Job::Build | Job::Tests => Self::Flip,
        }
    }
}

/// A non-cloneable capability tied to one launched instance, not to the configured task name
/// or the terminal (which may be reused). The owner takes it when it publishes a result.
pub(super) struct Launch {
    id: u64,
    job: Job,
    started: Instant,
}

#[derive(Clone, Copy)]
struct Completion {
    id: u64,
    job: Job,
    gesture: Gesture,
    elapsed: Duration,
    start: Instant,
    end: Instant,
}

impl Completion {
    fn label(self) -> &'static str {
        match (self.job, crate::nls::is_russian()) {
            (Job::Task, true) => "Задача выполнена",
            (Job::Task, false) => "Task Completed",
            (Job::Watcher(_), true) => "Наблюдение запущено",
            (Job::Watcher(_), false) => "Watcher Ready",
            (Job::Build, true) => "Сборка завершена",
            (Job::Build, false) => "Build Completed",
            (Job::Tests, true) => "Все тесты пройдены",
            (Job::Tests, false) => "All Tests Passed",
        }
    }

    fn phase(self, now: Instant) -> Option<f32> {
        (now < self.end).then(|| now.saturating_duration_since(self.start).as_secs_f32() / self.gesture.duration().as_secs_f32())
    }
}

#[derive(Debug, Clone, Copy)]
struct Saved {
    version: u32,
    at: Instant,
}

#[derive(Default)]
pub(super) struct Reactions {
    // Save All can write many documents in the same frame. Look up by identity
    // and expire in batches instead of scanning the whole list for every tab.
    saves: HashMap<u32, Saved>,
    last_expiration: Option<Instant>,
    next_id: u64,
    // Completion order, not launch order. Keep the final result as static text until
    // the next launch. An idle window requests no animation frames.
    finished: RefCell<VecDeque<Completion>>,
    #[cfg(all(test, feature = "jde-preview"))]
    frozen: Option<Instant>,
}

impl Reactions {
    fn now(&self) -> Instant {
        #[cfg(all(test, feature = "jde-preview"))]
        if let Some(time) = self.frozen {
            return time;
        }
        Instant::now()
    }

    fn animating(&self) -> bool {
        #[cfg(all(test, feature = "jde-preview"))]
        if self.frozen.is_some() {
            return false;
        }
        true
    }

    #[cfg(all(test, feature = "jde-preview"))]
    pub(super) fn freeze_now(&mut self) {
        self.frozen = Some(Instant::now());
    }

    #[cfg(all(test, feature = "jde-preview"))]
    pub(super) fn freeze_save(&mut self, ms: u64) {
        self.frozen = Some(self.saves.values().map(|saved| saved.at).max().expect("a confirmed write") + Duration::from_millis(ms));
    }

    #[cfg(test)]
    pub(super) fn completion_count(&self) -> usize {
        self.finished.borrow().len()
    }

    fn save(&mut self, model: u32, version: u32, now: Instant) {
        if self.last_expiration.is_none_or(|last| elapsed(now, last) >= SAVED_MS) {
            self.saves.retain(|_, saved| elapsed(now, saved.at) < SAVED_MS);
            self.last_expiration = Some(now);
        }
        self.saves.insert(model, Saved { version, at: now });
    }

    pub(super) fn written(&mut self, model: u32, version: u32) {
        self.save(model, version, self.now());
    }

    pub(super) fn clear(&mut self) {
        self.saves.clear();
        self.finished.get_mut().clear();
    }

    /// The process can keep running after its initial successful cycle. A stop
    /// revokes that badge without eating the next, unrelated completion.
    pub(super) fn stop_watcher(&mut self, terminal: u32) {
        let now = self.now();
        let finished = self.finished.get_mut();
        let Some(index) = finished.iter().position(|done| done.job == Job::Watcher(terminal)) else { return };
        let stopped = finished.remove(index).expect("located above");
        let remaining = stopped.end.saturating_duration_since(stopped.start.max(now));
        for next in finished.iter_mut().skip(index) {
            next.start -= remaining;
            next.end -= remaining;
        }
    }

    pub(super) fn launch(&mut self, job: Job) -> Launch {
        let started = self.now();
        let finished = self.finished.get_mut();
        if finished.back().is_some_and(|last| last.end <= started) {
            finished.clear();
        }
        self.next_id += 1;
        Launch { id: self.next_id, job, started }
    }

    fn complete(&mut self, launch: Launch, now: Instant, reduced: bool) {
        let elapsed = now.saturating_duration_since(launch.started);
        let gesture = Gesture::for_job(launch.job, elapsed);
        let finished = self.finished.get_mut();
        if reduced {
            finished.clear();
        } else {
            while finished.front().is_some_and(|first| first.end <= now) {
                finished.pop_front();
            }
        }
        let start = finished.back().map_or(now, |last| last.end);
        let end = if reduced { start } else { start + gesture.duration() };
        finished.push_back(Completion { id: launch.id, job: launch.job, gesture, elapsed, start, end });
    }

    fn current(&self, now: Instant) -> Option<Completion> {
        let mut finished = self.finished.borrow_mut();
        while finished.len() > 1 && finished[0].end <= now {
            finished.pop_front();
        }
        finished.front().copied()
    }
}

fn elapsed(now: Instant, start: Instant) -> u64 {
    now.saturating_duration_since(start).as_millis() as u64
}

/// TestResult::mark_complete turns unfinished tasks into Skipped. Check every
/// task state, because a Passed item can hide a skipped attempt in another task.
/// Group nodes with no state are containers, but missing selected leaves are not.
pub(super) fn all_passed(result: &TestResult) -> bool {
    result.completed_at.is_some()
        && !result.items.is_empty()
        && !result.tasks.is_empty()
        && result.tasks.iter().all(|task| !task.running)
        && result.request["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|target| target["testIds"].as_array().into_iter().flatten())
            .all(|id| id.as_str().is_some_and(|id| result.items.contains_key(id)))
        && result.items.values().all(|item| {
            !item.retired
                && (item.own_state == ResultState::Passed || (!item.children.is_empty() && item.own_state == ResultState::Unset))
                && item.tasks.iter().all(|task| matches!(task.state, ResultState::Unset | ResultState::Passed))
        })
}

impl Workbench {
    /// Sample the real timeline for deterministic preview captures without scheduling
    /// further frames or touching the filesystem, process, terminal, or test host.
    #[cfg(all(test, feature = "jde-preview"))]
    pub(super) fn preview_reaction_frame(&mut self, name: &str, ms: u64) {
        self.reactions = Reactions::default();
        let now = Instant::now();
        if name == "save" {
            let Some(tab) = self.editors.active_tab() else { return };
            let model = self.editors.editor_model(tab);
            self.reactions.save(model.model_id, model.text_model().version_id, now);
        } else {
            let (job, duration) = match name {
                "fold" => (Job::Task, 860),
                "catch" => (Job::Build, 3240),
                "flip" => (Job::Tests, 8460),
                _ => return,
            };
            let mut launch = self.reactions.launch(job);
            launch.started = now.checked_sub(Duration::from_millis(duration)).unwrap_or(now);
            self.reactions.complete(launch, now, false);
        }
        self.reactions.frozen = Some(now + Duration::from_millis(ms));
    }

    pub(super) fn finish_reaction(&mut self, launch: Option<Launch>, success: bool) {
        let Some(launch) = launch else { return };
        if !success || self.has_save_conflict() {
            self.reactions.clear();
            return;
        }
        let reduced = self.is_motion_reduced();
        self.reactions.complete(launch, self.reactions.now(), reduced);
    }

    /// The saved model must still represent this revision. Redisplay of a cached tab,
    /// changing focus or switching groups does not restart the signature.
    pub(super) fn save_tab_signature(&self, index: usize) -> Option<Div> {
        if self.reactions.saves.is_empty() || self.has_save_conflict() {
            return None;
        }
        let tab = &self.editors.editors[index];
        let model = self.editors.editor_model(tab);
        let saved = self.reactions.saves.get(&model.model_id)?;
        let ms = elapsed(self.reactions.now(), saved.at);
        if ms >= SIGNATURE_MS
            || tab.sticky
            || model.is_dirty()
            || self.tab_shows_dirty(index)
            || model.text_model().version_id != saved.version
            || self.is_motion_reduced()
        {
            return None;
        }
        let t = ms as f32 / SIGNATURE_MS as f32;
        let accent = self.foreground_or("statusBar.focusBorder");
        let foreground = self.foreground_or("tab.activeForeground");
        Some(
            signature(t, accent, self.theme.kind == crate::theme::ThemeKind::Light)
                .debug_selector(|| "jde-save-signature".into())
                .relative()
                .when(t < 0.18, |el| el.child(self.icon("circle-filled", 20., 16., foreground).absolute().top_0().left_0().opacity(1. - ease(t, 0., 0.18))))
                .when(t > 0.87, |el| el.child(self.icon("close-small", 20., 16., foreground).absolute().top_0().left_0().opacity(ease(t, 0.87, 1.))))
                .when(self.reactions.animating(), |el| el.child(transition::next_frame())),
        )
    }

    pub(super) fn reaction_status(&self) -> Option<Div> {
        if !cfg!(feature = "jde-preview") || self.has_save_conflict() {
            return None;
        }
        let now = self.reactions.now();
        if let Some(saved) = self.save_status(now) {
            return Some(saved);
        }
        if self.terminal_view_visible() && self.active_panel_id() == Some(super::terminal_view::TERMINAL_VIEW_ID) && !self.narrow_panel_title(super::terminal_view::TERMINAL_VIEW_ID) {
            return None;
        }
        self.reactions.current(now).map(|done| self.job_result(done, now, true))
    }

    fn save_status(&self, now: Instant) -> Option<Div> {
        if self.reactions.saves.is_empty() {
            return None;
        }
        let active = self.editors.active_tab()?;
        let editor = self.editors.editor_model(active);
        let saved = self.reactions.saves.get(&editor.model_id)?;
        let ms = elapsed(now, saved.at);
        if ms >= SAVED_MS || self.is_motion_reduced() {
            return None;
        }
        if editor.text_model().version_id != saved.version || editor.is_dirty() || self.editor_shows_dirty(active) {
            return None;
        }
        let ru = crate::nls::is_russian();
        let accent = self.foreground_or("statusBar.focusBorder");
        let body = div()
            .h_full()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(6.))
            .text_color(accent)
            .when(self.reactions.animating(), |el| el.child(transition::next_frame()));
        if ms < PARTNER_MS {
            return Some(body.child(self.icon("check", 14., 14., accent)).child(if ru { "Готово" } else { "Ready" }));
        }
        let t = (ms - PARTNER_MS) as f32 / (SAVED_MS - PARTNER_MS) as f32;
        let y = 27. * (1. - ease(t, 0., 0.27) + ease(t, 0.78, 1.));
        let partner =
            div().w(px(32.)).h_full().flex_none().relative().overflow_hidden().child(div().absolute().top(px(y - 1.)).left_0().child(art::salute(32., t)));
        let tick = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .opacity(ease(t, 0.09, 0.24) * (1. - ease(t, 0.73, 0.92)))
            .child(self.icon("check", 15., 15., accent))
            .child(if ru { "Сохранено" } else { "Saved" });
        Some(body.debug_selector(|| "jde-save-partner".into()).child(partner).child(tick))
    }

    pub(super) fn reaction_terminal_title(&self) -> Option<Div> {
        if !cfg!(feature = "jde-preview") || self.has_save_conflict() || self.narrow_panel_title(super::terminal_view::TERMINAL_VIEW_ID) {
            return None;
        }
        let now = self.reactions.now();
        let done = self.reactions.current(now)?;
        // This is the flexible gap between the tabs and actions, never a layer over
        // live terminal cells. It can shrink all the way to zero on a side panel.
        Some(div().flex_1().min_w_0().h_full().overflow_hidden().flex().items_center().justify_center().child(self.job_result(done, now, false)))
    }

    fn job_result(&self, done: Completion, now: Instant, compact: bool) -> Div {
        let accent = self.foreground_or("statusBar.focusBorder");
        let edge = if compact { 22. } else { 35. };
        let phase = done.phase(now).filter(|_| !self.is_motion_reduced());
        let mark = match phase {
            Some(t) => {
                let artwork = match done.gesture {
                    Gesture::Dock => art::dock(edge, t),
                    Gesture::Catch => art::partner(edge, t, false),
                    Gesture::Flip => art::partner(edge, t, true),
                };
                div().size(px(edge)).child(artwork).when(self.reactions.animating(), |el| el.child(transition::next_frame()))
            }
            None => self.icon("check", 16., 16., accent),
        };
        let message = if self.jde_compact_layout && !compact && done.job == Job::Tests {
            if crate::nls::is_russian() { "Тесты пройдены" } else { "Tests Passed" }
        } else {
            done.label()
        };
        let mut label = div().min_w_0().overflow_hidden().child(div().min_w_0().truncate().child(message));
        if !compact && !self.jde_compact_layout {
            let time = format!("{:.2}", done.elapsed.as_secs_f32());
            let text = if crate::nls::is_russian() { format!("  ·  {} с", time.replace('.', ",")) } else { format!("  ·  {time} s") };
            label = label.child(div().min_w_0().truncate().text_color(self.foreground_or("descriptionForeground")).child(text));
        }
        div()
            .debug_selector(move || format!("jde-complete-{}", done.id))
            .h_full()
            .flex()
            .items_center()
            .min_w_0()
            .px(px(4.))
            .gap(px(5.))
            .text_color(accent)
            .text_size(px(12.))
            .child(mark.flex_none())
            .child(label.flex().items_center().whitespace_nowrap())
    }
}

fn ease(t: f32, start: f32, end: f32) -> f32 {
    let v = ((t - start) / (end - start)).clamp(0., 1.);
    v * v * (3. - 2. * v)
}

/// Corners of the approved Fusion A mark in its 128-unit coordinate system.
/// Each ribbon arrives slightly after the preceding one on the same timeline.
fn signature(t: f32, accent: Rgba, light: bool) -> Div {
    const RIBBONS: [[(f32, f32); 4]; 3] = [
        [(5., 59.), (42., 22.), (77., 22.), (40., 59.)],
        [(5., 106.), (89., 22.), (124., 22.), (40., 106.)],
        [(52., 106.), (124., 34.), (124., 73.), (91., 106.)],
    ];
    let canvas = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            for (i, ribbon) in RIBBONS.iter().enumerate() {
                let shift = i as f32;
                let enter = ease(t, 0.03 + shift * 0.08, 0.31 + shift * 0.08);
                let exit = ease(t, 0.80 + shift * 0.018, 0.91 + shift * 0.014);
                let delta = 5.5 * (1. - enter) - 3. * exit;
                let mut color = if light { [rgb(0x09655b), accent, rgb(0x21937d)][i] } else { [rgb(0xdffff4), accent, rgb(0x64ceb1)][i] };
                color.a *= enter * (1. - exit);
                if color.a == 0. {
                    continue;
                }
                let mut path = PathBuilder::fill();
                for (j, &(x, y)) in ribbon.iter().enumerate() {
                    let p = at(x * 0.15625 - delta, y * 0.15625 + delta);
                    if j == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
            let flash = 2.6 * ease(t, 0.39, 0.61) * (1. - ease(t, 0.73, 0.87));
            if flash > 0. {
                let mut path = PathBuilder::fill();
                for i in 0..8 {
                    let angle = std::f32::consts::FRAC_PI_4 * i as f32;
                    let r = if i % 2 == 0 { flash } else { flash * 0.34 };
                    let p = at(20. + r * angle.cos(), 2. + r * angle.sin());
                    if i == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, if light { rgb(0x9b6507) } else { rgb(0xffecbd) });
                }
            }
        },
    )
    .size_full();
    div().size(px(20.)).child(canvas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_shot_timelines_have_exact_endpoints_and_follow_completion_order() {
        let mut feedback = Reactions::default();
        let first = feedback.launch(Job::Task);
        let second = feedback.launch(Job::Build);
        let (a, b) = (first.id, second.id);
        assert_ne!(a, b);
        let now = second.started + Duration::from_secs(3);
        let at = |ms| now + Duration::from_millis(ms);
        feedback.complete(second, now, false);
        feedback.complete(first, now, false);
        assert_eq!(feedback.current(now).unwrap().id, b);
        assert_eq!(feedback.current(at(1249)).unwrap().id, b);
        assert_eq!(feedback.current(at(1250)).unwrap().id, a);
        assert!(feedback.current(at(2069)).unwrap().phase(at(2069)).is_some());
        assert_eq!(feedback.current(at(2070)).unwrap().phase(at(2070)), None);
        assert_eq!(feedback.completion_count(), 1);
        let tests = feedback.launch(Job::Tests);
        feedback.complete(tests, at(2080), true);
        let last = feedback.current(at(2080)).unwrap();
        assert_eq!(last.job, Job::Tests);
        assert!(last.phase(at(2080)).is_none());
    }

    #[test]
    fn build_duration_and_result_select_the_approved_gesture() {
        assert_eq!(Gesture::for_job(Job::Task, LONG_BUILD), Gesture::Dock);
        assert_eq!(Gesture::for_job(Job::Build, LONG_BUILD - Duration::from_millis(1)), Gesture::Catch);
        assert_eq!(Gesture::for_job(Job::Build, LONG_BUILD), Gesture::Flip);
        assert_eq!(Gesture::for_job(Job::Tests, Duration::ZERO), Gesture::Flip);
        assert_eq!(Gesture::Flip.duration(), Duration::from_millis(1500));
    }

    #[test]
    fn saving_several_files_does_not_replace_another_tabs_signature() {
        let mut feedback = Reactions::default();
        let now = Instant::now();
        feedback.save(1, 4, now);
        feedback.save(2, 1, now);
        feedback.save(1, 5, now + Duration::from_millis(12));
        assert_eq!(feedback.saves.len(), 2);
        assert_eq!(feedback.saves[&1].version, 5);
        assert_eq!(feedback.saves[&2].version, 1);
        feedback.save(3, 5, now + Duration::from_millis(900));
        assert_eq!(feedback.saves.len(), 2);
        assert!(!feedback.saves.contains_key(&2));
        feedback.clear();
        assert!(feedback.saves.is_empty());
    }

    #[test]
    fn tests_must_all_finish_and_pass_even_when_a_group_is_green() {
        use ResultState::*;
        let mut run = TestResult::new("x".into(), json!({"targets":[{"testIds":["group"]}]}));
        run.add_task(&json!({"id":"first"}));
        run.add_chain(&[json!({"extId":"group"}), json!({"extId":"one"})]);
        run.add_chain(&[json!({"extId":"group"}), json!({"extId":"two"})]);
        run.update_state("one", "first", Passed, None);
        for state in [Unset, Queued, Running, Failed, Skipped, Errored, Passed] {
            let mut attempt = run.clone();
            attempt.update_state("two", "first", state, None);
            assert!(!all_passed(&attempt));
            attempt.mark_complete(0);
            assert_eq!(all_passed(&attempt), state == Passed, "{state:?}");
        }
        run.update_state("two", "first", Passed, None);
        let mut skipped = run.clone();
        skipped.add_task(&json!({"id":"second"}));
        skipped.update_state("one", "second", Skipped, None);
        skipped.mark_complete(1);
        assert!(!all_passed(&skipped), "a pass does not cancel a skip on the same item");
        run.mark_complete(1);
        assert!(all_passed(&run));
        run.request["targets"][0]["testIds"] = json!(["group", "missing"]);
        assert!(!all_passed(&run));
        let mut empty = TestResult::new("empty".into(), json!({}));
        empty.mark_complete(0);
        assert!(!all_passed(&empty));
    }
}
