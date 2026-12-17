//! Native, non-interactive artwork for the Preview. Animation time belongs to the calling
//! component, so hiding a component or reducing motion never leaves an independent timer running.
use gpui::{AnyElement, div, prelude::*};
#[cfg(feature = "jde-preview")]
use gpui::{Hsla, px, svg};

#[cfg(feature = "jde-preview")]
const GLYPHS: &str = include_str!("../../../../../port/preview/settings/pebble.tsv");

#[cfg(feature = "jde-preview")]
fn glyph(key: &str) -> &'static str {
    type Catalogue = Vec<(&'static str, &'static str)>;
    static TABLE: std::sync::OnceLock<Catalogue> = std::sync::OnceLock::new();
    let rows = TABLE.get_or_init(|| GLYPHS.lines().filter_map(|line| line.split_once('\t')).collect());
    rows[rows.binary_search_by_key(&key, |row| row.0).unwrap_or(0)].1
}

#[cfg(feature = "jde-preview")]
pub(super) fn setting_icon(key: &str, size: f32, color: Hsla) -> AnyElement {
    svg().data(glyph(key).as_bytes()).size(px(size)).flex_none().text_color(color).into_any_element()
}

#[cfg(feature = "jde-preview")]
pub(super) fn logo(size: f32) -> AnyElement {
    svg().data(include_bytes!("../../../../../port/preview/brand/Fusion.svg")).size(px(size)).flex_none().text_color(gpui::rgb(0x8df5d4)).into_any_element()
}

#[cfg(feature = "jde-preview")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Wait {
    Constellation,
    Scanner,
    Orbit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scene {
    #[cfg(feature = "jde-preview")]
    Look,
    #[cfg(feature = "jde-preview")]
    Traveller,
    #[cfg(feature = "jde-preview")]
    Constellation,
    #[cfg(feature = "jde-preview")]
    Scanner,
    #[cfg(feature = "jde-preview")]
    Orbit,
    Dock,
    Catch,
    Flip,
    Salute,
}

#[cfg(feature = "jde-preview")]
pub(super) use frames::{Playback, Traveller};

#[cfg(feature = "jde-preview")]
pub(super) fn vesper(size: f32, phase: f32) -> AnyElement {
    frame(Scene::Look, size, phase)
}

#[cfg(feature = "jde-preview")]
pub(super) fn waiting(kind: Wait, size: f32, phase: f32, _color: Hsla) -> AnyElement {
    frame(
        match kind {
            Wait::Constellation => Scene::Constellation,
            Wait::Scanner => Scene::Scanner,
            Wait::Orbit => Scene::Orbit,
        },
        size,
        phase,
    )
}

pub(super) fn partner(size: f32, phase: f32, flip: bool) -> AnyElement {
    frame(if flip { Scene::Flip } else { Scene::Catch }, size, phase)
}

pub(super) fn dock(size: f32, phase: f32) -> AnyElement {
    frame(Scene::Dock, size, phase)
}

pub(super) fn salute(size: f32, phase: f32) -> AnyElement {
    frame(Scene::Salute, size, phase)
}

#[cfg(not(feature = "jde-preview"))]
fn frame(_: Scene, _: f32, _: f32) -> AnyElement {
    div().into_any_element()
}

#[cfg(feature = "jde-preview")]
fn frame(scene: Scene, size: f32, phase: f32) -> AnyElement {
    div()
        .size(px(size))
        .flex_none()
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    frames::paint(scene, phase, bounds, window, cx);
                },
            )
            .size_full(),
        )
        .into_any_element()
}

#[cfg(feature = "jde-preview")]
mod frames {
    use super::Scene;
    use gpui::{App, Bounds, Global, Pixels, RenderImage, Window};
    use std::{
        collections::VecDeque,
        sync::{Arc, OnceLock},
    };

    impl Scene {
        fn data(self) -> &'static [u8] {
            macro_rules! clip {
                ($name:literal) => {
                    include_bytes!(concat!("../../../../../port/preview/animation/", $name, ".frames"))
                };
            }
            match self {
                Self::Look => clip!("look"),
                Self::Traveller => include_bytes!("../../../../../port/preview/sky/traveller.frames"),
                Self::Constellation => clip!("constellation"),
                Self::Scanner => clip!("scanner"),
                Self::Orbit => clip!("orbit"),
                Self::Dock => clip!("dock"),
                Self::Catch => clip!("catch"),
                Self::Flip => clip!("flip"),
                Self::Salute => clip!("salute"),
            }
        }

        // The first offset is also the length of the little-endian offset table,
        // which has one extra entry pointing exactly past the last WebP.
        fn offset(self, index: usize) -> usize {
            let at = index * 4;
            u32::from_le_bytes(self.data()[at..at + 4].try_into().unwrap()) as usize
        }

        fn count(self) -> usize {
            self.offset(0) / 4 - 1
        }

        fn decode(self, index: usize) -> Option<Arc<RenderImage>> {
            let bytes = self.data().get(self.offset(index)..self.offset(index + 1))?;
            let mut pixels = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).ok()?.into_rgba8();
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub(crate) enum Playback {
        Playing,
        Still,
        Paused,
    }

    // One 376×376 BGRA image costs 552 KiB. At most four future poses, one
    // requested, one late and one on screen. Never retain the whole 12 s loop.
    const AHEAD: u64 = 4;
    struct Pose {
        tick: u64,
        ready: Arc<OnceLock<Arc<RenderImage>>>,
        // Dropping a slot cancels a queued decode, including on view release.
        _task: gpui::Task<()>,
    }

    #[derive(Default)]
    pub(crate) struct Traveller {
        shown: Option<(u64, Arc<RenderImage>)>,
        pending: VecDeque<Pose>,
        playing: bool,
    }

    impl Traveller {
        pub(crate) fn release(&mut self, window: &mut Window) {
            self.pending.clear();
            if let Some((_, image)) = self.shown.take() {
                let _ = window.drop_image(image);
            }
        }

        // Absolute ticks keep a late sample from the previous lap ordered correctly.
        fn tick(seconds: f32) -> u64 {
            (seconds * 120.) as u64
        }

        fn advance(&mut self, tick: u64, mode: Playback, owner: gpui::EntityId, window: &mut Window, cx: &mut App) {
            let playing = mode == Playback::Playing;
            if mode == Playback::Paused || playing != self.playing {
                self.pending.clear();
            }
            self.playing = playing;
            if mode == Playback::Paused {
                return;
            }

            if self.shown.as_ref().is_some_and(|(shown, _)| *shown > tick) {
                self.release(window);
            }
            // Only publish completed work, never block paint on a missed WebP.
            // If several frames arrived between refreshes, prefer the newest
            // non-future sample, even at the wrap from pose 1439 to pose 0.
            let latest = self.pending.iter().rev()
                .find(|pose| pose.tick <= tick && (playing || pose.tick == tick) && pose.ready.get().is_some());
            if let Some(pose) = latest {
                let image = pose.ready.get().unwrap().clone();
                if let Some((_, old)) = self.shown.replace((pose.tick, image)) {
                    let _ = window.drop_image(old);
                }
            }

            // Retain one late decode until it finishes. Constantly cancelling
            // everything older than the clock can starve a slow machine forever.
            let shown = self.shown.as_ref().map(|(t, _)| *t);
            let end = tick + if playing { AHEAD } else { 0 };
            let mut keep_late = playing;
            self.pending.retain(|pose| {
                if shown.is_some_and(|t| pose.tick <= t) || pose.tick > end {
                    return false;
                }
                pose.tick >= tick || std::mem::take(&mut keep_late)
            });
            for at in tick..=end {
                if shown == Some(at) || self.pending.iter().any(|pose| pose.tick == at) {
                    continue;
                }
                let ready = Arc::new(OnceLock::new());
                let slot = ready.clone();
                let decode = cx.background_executor().spawn(async move {
                    let index = (at % Scene::Traveller.count() as u64) as usize;
                    if let Some(frame) = Scene::Traveller.decode(index) {
                        let _ = slot.set(frame);
                    }
                });
                let task = if playing {
                    // The running backdrop already has a display-linked frame pending.
                    decode
                } else {
                    // Reduced motion and snapshot seeks need just the requested
                    // still, and exactly one wake-up when it becomes available.
                    cx.spawn(async move |cx| {
                        decode.await;
                        cx.update(|cx| cx.notify(owner));
                    })
                };
                self.pending.push_back(Pose { tick: at, ready, _task: task });
            }
        }

        pub(crate) fn frame<T: 'static>(&mut self, age: f32, mode: Playback, window: &mut Window, cx: &mut gpui::Context<T>) -> Option<Arc<RenderImage>> {
            self.advance(Self::tick(age), mode, cx.entity_id(), window, cx);
            self.shown.as_ref().map(|(_, image)| image.clone())
        }
    }

    // Short, independently driven feedback clips have their own cache.
    type Pending = (usize, Arc<OnceLock<Arc<RenderImage>>>);
    struct Cursor {
        window: gpui::WindowId,
        scene: Scene,
        index: usize,
        image: Arc<RenderImage>,
        next: VecDeque<Pending>,
    }

    #[derive(Default)]
    struct Recent(VecDeque<Cursor>);
    impl Global for Recent {}

    pub(super) fn paint(scene: Scene, phase: f32, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let n = scene.count();
        let index = ((n as f32 * phase.clamp(0., 1.)) as usize).min(n - 1);
        let id = window.window_handle().window_id();
        let cache = &mut cx.default_global::<Recent>().0;
        let old = cache.iter().position(|v| v.window == id && v.scene == scene).and_then(|i| cache.remove(i));
        let mut next = VecDeque::new();
        let ahead = 1;
        let current = if let Some(cursor) = old {
            if cursor.index == index {
                let _ = window.paint_image(bounds, bounds, Default::default(), cursor.image.clone(), 0, false);
                cache.push_front(cursor);
                return;
            }
            let _ = window.drop_image(cursor.image);
            next = cursor.next;
            let ready = next.iter().find(|(i, _)| *i == index).and_then(|(_, slot)| slot.get().cloned());
            next.retain(|(i, _)| (1..=ahead).contains(&((*i + n - index) % n)));
            ready
        } else {
            None
        };
        let Some(image) = current.or_else(|| scene.decode(index)) else { return };
        let _ = window.paint_image(bounds, bounds, Default::default(), image.clone(), 0, false);
        for step in 1..=ahead {
            let at = (index + step) % n;
            if next.iter().any(|(i, _)| *i == at) {
                continue;
            }
            let slot = Arc::new(OnceLock::new());
            next.push_back((at, slot.clone()));
            cx.background_executor().spawn(async move {
                if Arc::strong_count(&slot) > 1 && let Some(frame) = scene.decode(at) {
                    let _ = slot.set(frame);
                }
            }).detach();
        }
        let cache = &mut cx.default_global::<Recent>().0;
        cache.push_front(Cursor { window: id, scene, index, image, next });
        if cache.len() > 8
            && let Some(expired) = cache.pop_back()
            && expired.window == id
        {
            let _ = window.drop_image(expired.image);
        }
    }

    #[gpui::test]
    fn traveller_misses_do_not_decode_in_paint_and_lookahead_is_bounded(app: &mut gpui::TestAppContext) {
        let (owner, cx) = app.add_window_view(|_, _| gpui::EmptyView);
        let mut rig = Traveller::default();
        let id = owner.entity_id();
        cx.update(|window, cx| {
            rig.advance(1439, Playback::Playing, id, window, cx);
            assert!(rig.shown.is_none(), "a cold paint never decodes synchronously");
            assert_eq!(rig.pending.len(), AHEAD as usize + 1);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            rig.advance(1440, Playback::Playing, id, window, cx);
            let (tick, image) = rig.shown.as_ref().unwrap();
            assert_eq!(*tick, 1440);
            assert!(image.as_bytes(0) == Scene::Traveller.decode(0).unwrap().as_bytes(0));
            for tick in [1455, 1474, 1500, 1640] {
                rig.advance(tick, Playback::Playing, id, window, cx);
                assert!(rig.pending.len() <= AHEAD as usize + 2);
            }
            assert!(rig.shown.as_ref().is_some_and(|(tick, _)| *tick >= 1440));
            rig.advance(1641, Playback::Paused, id, window, cx);
            assert!(rig.pending.is_empty());
            assert!(rig.shown.is_some());
            rig.release(window);
            assert!(rig.shown.is_none());
        });
    }

    // Give the background executor its turn between refreshes. This tests
    // presentation order and queue depth, not the physical refresh rate.
    #[gpui::test]
    fn traveller_streams_a_full_loop_and_changes_refresh_cadence(app: &mut gpui::TestAppContext) {
        let (owner, cx) = app.add_window_view(|_, _| gpui::EmptyView);
        let id = owner.entity_id();
        let mut rig = Traveller::default();
        cx.update(|window, cx| rig.advance(0, Playback::Playing, id, window, cx));
        let end = Scene::Traveller.count() as u64;
        for tick in (0..=end).chain([end + 2, end + 4, end + 7, end + 10, end + 11]) {
            cx.run_until_parked();
            cx.update(|window, cx| {
                rig.advance(tick, Playback::Playing, id, window, cx);
                assert_eq!(rig.shown.as_ref().map(|(shown, _)| *shown), Some(tick));
                assert_eq!(rig.pending.len(), AHEAD as usize);
            });
        }
        cx.update(|window, _| rig.release(window));
    }

    #[gpui::test]
    fn traveller_pause_is_idle_and_snapshot_only_requests_the_exact_pose(app: &mut gpui::TestAppContext) {
        let (owner, cx) = app.add_window_view(|_, _| gpui::EmptyView);
        let mut rig = Traveller::default();
        let id = owner.entity_id();
        let tick = Traveller::tick(7.32 - 4.4);
        assert_eq!(tick, 350);
        cx.update(|window, cx| {
            rig.advance(tick, Playback::Paused, id, window, cx);
            assert!(rig.shown.is_none() && rig.pending.is_empty());
            rig.advance(tick, Playback::Still, id, window, cx);
            rig.advance(tick, Playback::Still, id, window, cx);
            assert_eq!(rig.pending.len(), 1);
            assert!(rig.shown.is_none());
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            rig.advance(tick, Playback::Still, id, window, cx);
            let exact = rig.shown.as_ref().unwrap().1.clone();
            assert!(exact.as_bytes(0) == Scene::Traveller.decode(350).unwrap().as_bytes(0));
            assert!(rig.pending.is_empty());
            rig.advance(tick, Playback::Still, id, window, cx);
            rig.advance(tick + 1, Playback::Paused, id, window, cx);
            assert!(rig.pending.is_empty() && Arc::ptr_eq(&exact, &rig.shown.as_ref().unwrap().1));
            rig.release(window);
        });
    }

    #[test]
    fn traveller_rig_supplies_distinct_frames_at_120_hz() {
        let scene = Scene::Traveller;
        assert_eq!(scene.count(), 12 * 120);
        let frame = |i| &scene.data()[scene.offset(i)..scene.offset(i + 1)];
        for i in 0..scene.count() {
            assert!(frame(i) != frame((i + 1) % scene.count()), "repeated frame {i}");
        }
    }

    #[test]
    fn preview_frames_have_valid_offsets_and_decodable_alpha() {
        for scene in [Scene::Look, Scene::Traveller, Scene::Constellation, Scene::Scanner, Scene::Orbit, Scene::Dock, Scene::Catch, Scene::Flip, Scene::Salute] {
            let count = scene.count();
            assert!(count >= 24);
            assert_eq!(scene.offset(count), scene.data().len());
            for n in 0..count {
                let image = scene.decode(n).unwrap();
                let pixels = image.as_bytes(0).unwrap();
                assert!(pixels.chunks_exact(4).any(|p| p[3] == 0));
                if n == count / 2 {
                    assert!(pixels.chunks_exact(4).any(|p| p[3] > 220), "{scene:?}");
                }
            }
        }
    }
}

#[cfg(all(test, feature = "jde-preview"))]
#[test]
fn preview_individual_pebble_glyphs_and_extension_fallback() {
    let mut drawings = std::collections::HashSet::new();
    let mut last = "";
    for row in GLYPHS.lines().skip(1) {
        let (key, svg) = row.split_once('\t').unwrap();
        assert!(key > last && drawings.insert(svg));
        assert_eq!(glyph(key), svg);
        last = key;
    }
    assert_eq!(drawings.len(), 2151);
    assert_eq!(glyph("custom.extension.future"), glyph(""));
}
