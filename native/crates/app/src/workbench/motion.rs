//! JDE's workbench tracks. Commands commit the real state and focus first. Only the
//! presentation follows it, never the saved grid, editor model, scroll state or PTY.
#[cfg(feature = "jde-ui")]
mod services;
#[cfg(feature = "jde-ui")]
pub(super) use services::Passage;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, Render, Rgba, Stateful, Styled, WeakEntity, Window, div, prelude::FluentBuilder, px};

use super::Workbench;
use super::layout::{Arrangement, Part, Position};
use super::part_view::CachedPart;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Curve {
    Enter,
    Exit,
    Smooth,
}

impl Curve {
    // The blend used by the approved Workspace-02/micro.js.
    fn apply(self, t: f32) -> f32 {
        let soft = t * t * (3. - 2. * t);
        match self {
            Self::Enter => (1. - (1. - t).powi(3)) * 0.58 + soft * 0.42,
            Self::Exit => t * t * 0.36 + soft * 0.64,
            Self::Smooth => soft,
        }
    }
}

#[derive(Clone, Copy)]
struct Track {
    at: Instant,
    duration: Duration,
    curve: Curve,
    origin: f32,
}

impl Track {
    fn new(at: Instant, ms: u64, curve: Curve) -> Self {
        Self { at, duration: Duration::from_millis(ms.max(1)), curve, origin: 0. }
    }

    fn sample(self, now: Instant) -> f32 {
        let dt = now.saturating_duration_since(self.at);
        if dt >= self.duration { 1. } else { self.origin + (1. - self.origin) * self.curve.apply(dt.as_secs_f32() / self.duration.as_secs_f32()) }
    }
}

type Rect = [f32; 4];
const PARTS: [Part; 5] = [Part::ActivityBar, Part::SideBar, Part::Editor, Part::Panel, Part::AuxiliaryBar];
type Rects = [Option<Rect>; 5];

fn edge(part: Part, arrangement: Arrangement) -> Position {
    match part {
        Part::Panel => arrangement.panel,
        Part::SideBar | Part::ActivityBar => arrangement.side_bar,
        Part::AuxiliaryBar => {
            if arrangement.side_bar == Position::Left {
                Position::Right
            } else {
                Position::Left
            }
        }
        Part::Editor => match arrangement.panel {
            Position::Top => Position::Bottom,
            Position::Bottom => Position::Top,
            Position::Left => Position::Right,
            Position::Right => Position::Left,
        },
    }
}

fn collapsed([x, y, w, h]: Rect, at: Position) -> Rect {
    match at {
        Position::Left => [x, y, 0., h],
        Position::Right => [x + w, y, 0., h],
        Position::Top => [x, y, w, 0.],
        Position::Bottom => [x, y + h, w, 0.],
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Places {
    rects: Rects,
    arrangement: Arrangement,
    size: [f32; 2],
}

impl Places {
    pub(super) fn new(parts: &[(Part, Rect)], arrangement: Arrangement, size: [f32; 2]) -> Self {
        let mut rects = [None; 5];
        for &(part, rect) in parts {
            rects[part as usize] = Some(rect);
        }
        Self { rects, arrangement, size }
    }

    fn has(self, part: Part) -> bool {
        self.rects[part as usize].is_some()
    }
}

#[derive(Clone, Copy)]
struct Flight {
    from: Rects,
    extents: Rects,
    target: Places,
    timing: Track,
}

impl Flight {
    fn sample(self, now: Instant) -> Rects {
        let t = self.timing.sample(now);
        if t >= 1. {
            return self.target.rects;
        }
        std::array::from_fn(|i| {
            let at = edge(PARTS[i], self.target.arrangement);
            let (start, end) = match (self.from[i], self.target.rects[i]) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) => (a, collapsed(a, at)),
                (None, Some(b)) => (collapsed(b, at), b),
                (None, None) => return None,
            };
            // Interpolate edges, not widths, to keep the seam joined on fractional scales.
            let mix = |x: f32, y: f32| (x + (y - x) * t).round();
            let x = mix(start[0], end[0]);
            let y = mix(start[1], end[1]);
            Some([x, y, mix(start[0] + start[2], end[0] + end[2]) - x, mix(start[1] + start[3], end[1] + end[3]) - y])
        })
    }
}

#[derive(Default)]
struct GridMotion {
    previous: Option<Places>,
    flight: Option<Flight>,
}

impl GridMotion {
    fn update(&mut self, to: Places, now: Instant, enabled: bool) -> bool {
        let Some(old) = self.previous.replace(to) else { return false };
        if !enabled || old.size != to.size || old.arrangement != to.arrangement || old.has(Part::ActivityBar) != to.has(Part::ActivityBar) {
            self.flight = None;
            return false;
        }
        if old == to {
            return self.flight.is_some();
        }
        let from = self.flight.map_or(old.rects, |f| f.sample(now));
        let changed = |part| old.has(part) != to.has(part);
        let (ms, curve) = if changed(Part::Editor) && old.has(Part::Panel) && to.has(Part::Panel) {
            (215, Curve::Smooth)
        } else if let Some(part) = [Part::Panel, Part::SideBar, Part::AuxiliaryBar].into_iter().find(|&part| changed(part)) {
            let opening = to.has(part);
            let duration = match (part == Part::Panel, opening) {
                (true, true) => 196.,
                (true, false) => 148.,
                (false, true) => 184.,
                (false, false) => 142.,
            };
            let axis = if edge(part, to.arrangement).is_horizontal() { 3 } else { 2 };
            let extent = |r: Rects| r[part as usize].map_or(0., |r| r[axis]);
            let distance = (extent(to.rects) - extent(from)).abs();
            let fraction = distance / extent(to.rects).max(extent(old.rects)).max(1.);
            ((duration * fraction.sqrt()).round() as u64, if opening { Curve::Enter } else { Curve::Exit })
        } else {
            // Live sash drag, window layout and manual resize must follow the pointer.
            self.flight = None;
            return false;
        };
        // Preserve the actual panel's viewport even when a short reveal reverses mid-flight.
        let extents = std::array::from_fn(|i| to.rects[i].or(old.rects[i]).or_else(|| self.flight.and_then(|flight| flight.extents[i])));
        self.flight = Some(Flight { from, extents, target: to, timing: Track::new(now, ms, curve) });
        true
    }
}

// Request frames on this short-lived child, not on Workbench. A Workbench notification
// invalidates every cached part including the untouched status, title and activity bars.
pub(super) struct GridLayer(WeakEntity<Workbench>);

impl Render for GridLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |w, cx| w.moving_middle(window, cx)).unwrap_or_else(|_| div())
    }
}

#[derive(Default)]
pub(super) struct Motion {
    grid: GridMotion,
    layer: Option<Entity<GridLayer>>,
    folders: RefCell<Folders>,
    tabs: RefCell<HashMap<u32, Tabs>>,
    terminal: Cell<Swap<Terminal>>,
    panel: Cell<Swap<Option<&'static str>>>,
    panel_direction: Cell<f32>,
    #[cfg(feature = "jde-ui")]
    scrim: Cell<Swap<bool>>,
    #[cfg(test)]
    seek: Cell<Option<u64>>,
}

impl Motion {
    #[cfg(test)]
    pub(super) fn seek_ms(&self, ms: Option<u64>) {
        self.seek.set(ms);
    }

    fn now(&self, track: Option<Track>) -> Instant {
        #[cfg(test)]
        if let Some(ms) = self.seek.get()
            && let Some(track) = track
        {
            return track.at + Duration::from_millis(ms);
        }
        let _ = track;
        Instant::now()
    }

    fn redraw(&self, window: &Window) {
        #[cfg(test)]
        if self.seek.get().is_some() {
            return;
        }
        if window.is_visible() {
            window.request_animation_frame();
        }
    }
}

impl Workbench {
    fn glide_enabled(&self) -> bool {
        #[cfg(test)]
        {
            static STILLS: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("JDE_TEST_FRAMES").is_some());
            if *STILLS && self.part_grid.motion.seek.get().is_none() {
                return false;
            }
        }
        cfg!(feature = "jde-ui") && !self.is_motion_reduced()
    }

    pub(super) fn moving_grid(&mut self, places: Places, dragging: bool, cx: &mut Context<Self>) -> Option<Entity<GridLayer>> {
        let grid = &self.part_grid.motion.grid;
        if grid.flight.is_none() && grid.previous == Some(places) {
            self.part_grid.motion.layer = None;
            return None;
        }
        let enabled = !dragging && grid.previous.is_some() && self.glide_enabled();
        let m = &mut self.part_grid.motion;
        let now = m.now(m.grid.flight.map(|f| f.timing));
        if !m.grid.update(places, now, enabled) || m.grid.flight.is_some_and(|f| f.timing.sample(m.now(Some(f.timing))) >= 1.) {
            // A window can resume after the last frame. Do not mount a transient
            // parent for an already-finished transition and invalidate the cached parts.
            m.grid.flight = None;
            m.layer = None;
            return None;
        }
        let workbench = cx.weak_entity();
        Some(m.layer.get_or_insert_with(|| cx.new(|_| GridLayer(workbench))).clone())
    }

    fn moving_middle(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let motion = &self.part_grid.motion;
        let Some(target) = motion.grid.previous else { return div() };
        let flight = motion.grid.flight;
        let now = motion.now(flight.map(|f| f.timing));
        let flight = flight.filter(|f| f.timing.sample(now) < 1. && self.glide_enabled());
        let shown = if let Some(f) = flight {
            motion.redraw(window);
            f.sample(now)
        } else {
            self.part_grid.motion.grid.flight = None;
            target.rects
        };
        let mut section = div().relative().size_full().overflow_hidden();
        for part in PARTS {
            let index = part as usize;
            let Some([x, y, w, h]) = shown[index] else { continue };
            let content = self.part_view(CachedPart::Grid(part), cx);
            let mut slot = div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).flex();
            if let Some(f) = flight
                && f.from[index] != target.rects[index]
            {
                let at = edge(part, target.arrangement);
                let old = f.from[index].unwrap_or_default();
                let end = f.extents[index].unwrap_or_default();
                // Reveal the full panel inside an aperture. In particular a 196 ms
                // opening must not reflow the PTY through dozens of intermediate sizes.
                let full_w = old[2].max(end[2]).max(w);
                let full_h = old[3].max(end[3]).max(h);
                let dx = if at == Position::Left && part != Part::Editor { w - full_w } else { 0. };
                let dy = if at == Position::Top && part != Part::Editor { h - full_h } else { 0. };
                let opacity = if matches!(part, Part::SideBar | Part::AuxiliaryBar) { 0.52 + 0.48 * w / full_w.max(1.) } else { 1. };
                let card = div().absolute().left(px(dx)).top(px(dy)).w(px(full_w)).h(px(full_h)).flex().opacity(opacity).child(content);
                slot = slot.overflow_hidden().child(card);
                // The old pane must not receive new input while sliding offscreen.
                if !target.has(part) {
                    slot = slot.child(div().absolute().inset_0().occlude());
                }
            } else {
                slot = slot.child(content);
            }
            section = section.child(slot);
        }
        // Keep resize targets on the visible seams. Starting a drag ends interpolation.
        if let Some(grid) = self.part_grid.grid.as_ref() {
            for (sash, state, mut bounds) in grid.sashes() {
                let mut offset = 0.;
                if flight.is_some() {
                    let axis = usize::from(!sash.vertical);
                    let center = bounds[axis] + bounds[axis + 2] / 2.;
                    for (to, current) in target.rects.into_iter().zip(shown) {
                        let (Some(to), Some(current)) = (to, current) else { continue };
                        if (center - to[axis]).abs() < 1. {
                            offset = current[axis] - to[axis];
                            bounds[axis] += offset;
                            break;
                        }
                    }
                }
                section = section.child(self.part_sash(sash, state, bounds, offset, cx));
            }
        }
        let [width, height] = target.size;
        section.child(self.edge_scrollbar_gutter(width - 1., 0., 1., height, cx))
    }
}

/// Identity changes, not re-renders, start a track. The first draw and reduced
/// motion are always settled. Regular focus changes stay synchronous.
#[derive(Clone, Copy, Default)]
struct Swap<T> {
    current: Option<T>,
    previous: Option<T>,
    track: Option<Track>,
}

impl<T: Copy + PartialEq> Swap<T> {
    fn update(&mut self, value: T, now: Instant, enabled: bool, timing: impl FnOnce(T) -> (u64, Curve)) {
        if self.current != Some(value) {
            // Going straight back to the pane that is leaving returns only the distance already travelled.
            let distance = self.track.filter(|_| self.previous == Some(value)).map_or(1., |track| track.sample(now));
            self.previous = self.current.replace(value);
            self.track = self.previous.filter(|_| enabled).map(|from| {
                let (ms, curve) = timing(from);
                Track { origin: 1. - distance, ..Track::new(now, (ms as f32 * distance.sqrt()).round() as u64, curve) }
            });
        }
        if !enabled || self.track.is_some_and(|track| track.sample(now) >= 1.) {
            self.track = None;
            self.previous = None;
        }
    }

    fn progress(self, m: &Motion, window: &Window) -> f32 {
        if let Some(track) = self.track {
            let t = track.sample(m.now(Some(track)));
            if t < 1. {
                m.redraw(window);
            }
            t
        } else {
            1.
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Terminal {
    first: Option<u32>,
    count: usize,
    groups: usize,
}

impl Terminal {
    fn is_split_change(self, old: Self) -> bool {
        self.count != old.count && self.groups == old.groups
    }

    fn timing(self, old: Self) -> (u64, Curve) {
        match (self.is_split_change(old), old.count < self.count) {
            (true, true) => (168, Curve::Enter),
            (true, false) => (125, Curve::Exit),
            _ => (132, Curve::Enter),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct PaneGlide {
    offset: f32,
    split: bool,
    arriving: bool,
    fade: f32,
}

impl PaneGlide {
    pub(super) fn pane(self, pane: Stateful<Div>, last: bool, stacked: bool) -> Stateful<Div> {
        if self.offset == 0. || self.split && self.arriving && !last {
            return pane;
        }
        let offset = if self.split && self.arriving { gpui::relative(self.offset) } else { px(self.offset).into() };
        let pane = pane.opacity(1. - self.fade);
        if self.split && !stacked { pane.left(offset) } else { pane.top(offset) }
    }
}

impl Workbench {
    pub(super) fn panel_glide(&self, active: Option<&'static str>, body: Div, window: &Window) -> Div {
        if !cfg!(feature = "jde-ui") {
            return body;
        }
        let m = &self.part_grid.motion;
        let mut swap = m.panel.get();
        if swap.current == Some(active) && swap.track.is_none() {
            return body;
        }
        swap.update(active, m.now(swap.track), self.glide_enabled(), |from| {
            let backwards = from.zip(active).is_some_and(|(old, new)| {
                let tabs = self.part_tabs(Part::Panel);
                let idx = |key| tabs.iter().position(|tab| tab.id == key);
                idx(old) > idx(new)
            });
            m.panel_direction.set(if backwards { -1. } else { 1. });
            (132, Curve::Enter)
        });
        m.panel.set(swap);
        if swap.track.is_none() {
            return body;
        }
        let t = swap.progress(m, window);
        let direction = m.panel_direction.get();
        body.left(px((12. * direction * (1. - t)).round())).opacity((t / 0.8).min(1.))
    }

    pub(super) fn pane_glide(&self, first: Option<u32>, count: usize, groups: usize, window: &Window) -> PaneGlide {
        if !cfg!(feature = "jde-ui") {
            return PaneGlide::default();
        }
        let m = &self.part_grid.motion;
        let mut swap = m.terminal.get();
        let new = Terminal { first, count, groups };
        if swap.current == Some(new) && swap.track.is_none() {
            return PaneGlide::default();
        }
        swap.update(new, m.now(swap.track), self.glide_enabled(), |old| new.timing(old));
        m.terminal.set(swap);
        let Some(old) = swap.previous else { return PaneGlide::default() };
        let remaining = 1. - swap.progress(m, window);
        if new.is_split_change(old) {
            let arriving = old.count < count;
            let offset = if arriving { remaining / count as f32 } else { -9. * remaining };
            PaneGlide { offset, fade: 0.4 * remaining, split: true, arriving }
        } else {
            let direction = if old.groups > groups { -1. } else { 1. };
            PaneGlide { offset: (12. * direction * remaining).round(), fade: 0.8 * remaining, ..Default::default() }
        }
    }
}

#[derive(Default)]
struct Folders {
    // At most the rows inside the viewport plus overscan, even in a very large tree.
    rows: Vec<(PathBuf, bool)>,
    first: usize,
    count: usize,
    track: Option<Track>,
    transition: FolderTransition,
}

#[derive(Clone, Copy, Default)]
pub(super) struct FolderTransition {
    index: usize,
    children: usize,
    height: f32,
    opening: bool,
    remaining: f32,
    arrow_from: f32,
}

impl FolderTransition {
    pub(super) fn at(self, index: usize, sticky: bool) -> RowGlide {
        if self.remaining == 0. || sticky || index < self.index {
            return RowGlide::default();
        }
        if index == self.index {
            let end = if self.opening { 0.25 } else { 0. };
            return RowGlide { arrow: Some(end + (self.arrow_from - end) * self.remaining), ..Default::default() };
        }
        if self.opening && index - self.index <= self.children {
            return RowGlide { y: -6. * self.remaining, fade: self.remaining, ..Default::default() };
        }
        let shift = self.height * self.children.min(4) as f32 * self.remaining;
        RowGlide { y: if self.opening { -shift } else { shift }, ..Default::default() }
    }
}

#[derive(Default)]
pub(super) struct RowGlide {
    arrow: Option<f32>,
    y: f32,
    fade: f32,
}

impl RowGlide {
    pub(super) fn apply(&self, row: Stateful<Div>) -> Stateful<Div> {
        if self.y == 0. && self.fade == 0. { row } else { row.top(px(self.y.round())).opacity(1. - self.fade) }
    }

    pub(super) fn chevron(&self, w: &Workbench, name: &str, color: Rgba) -> Div {
        match self.arrow {
            Some(turns) => w.turned_icon("chevron-right", 16., 16., color, turns),
            None => w.icon(name, 16., 16., color),
        }
    }
}

impl Folders {
    fn update(&mut self, visible: &[crate::explorer::Row], first: usize, count: usize, height: f32, enabled: bool, now: Instant) {
        if !enabled || first != self.first {
            self.track = None;
        } else {
            for (local, ((path, open), row)) in self.rows.iter().zip(visible).enumerate() {
                if *path != row.path {
                    break;
                }
                if *open == row.expanded {
                    continue;
                }
                let index = first + local;
                let opening = row.expanded;
                let mut arrow_from = if opening { 0. } else { 0.25 };
                if let Some(track) = self.track
                    && self.transition.index == index
                {
                    let end = if opening { 0. } else { 0.25 };
                    arrow_from = end + (self.transition.arrow_from - end) * (1. - track.sample(now));
                }
                self.track = Some(Track::new(now, if opening { 136 } else { 106 }, Curve::Enter));
                self.transition = FolderTransition { index, children: self.count.abs_diff(count), height, opening, remaining: 1., arrow_from };
                break;
            }
        }
        self.first = first;
        self.count = count;
        self.rows.truncate(visible.len());
        for (index, row) in visible.iter().enumerate() {
            if let Some((path, expanded)) = self.rows.get_mut(index) {
                if *path != row.path {
                    path.clone_from(&row.path);
                }
                *expanded = row.expanded;
            } else {
                self.rows.push((row.path.clone(), row.expanded));
            }
        }
    }
}

impl Workbench {
    pub(super) fn folder_motion(&self, rows: &[crate::explorer::Row], height: f32, window: &Window) -> FolderTransition {
        if !cfg!(feature = "jde-ui") {
            return FolderTransition::default();
        }
        let first = ((-f32::from(self.explorer.scroll.offset().y) / height) as usize).min(rows.len());
        let last = (first + (f32::from(window.viewport_size().height) / height) as usize + 2).min(rows.len());
        let m = &self.part_grid.motion;
        let mut folders = m.folders.borrow_mut();
        let now = m.now(folders.track);
        // Avoid a settings/OS query on ordinary typing, hover and scrolling frames.
        folders.update(&rows[first..last], first, rows.len(), height, true, now);
        if let Some(track) = folders.track {
            if !self.glide_enabled() {
                folders.track = None;
                return FolderTransition::default();
            }
            let t = track.sample(m.now(Some(track)));
            if t < 1. {
                m.redraw(window);
                return FolderTransition { remaining: 1. - t, ..folders.transition };
            }
            folders.track = None;
        }
        FolderTransition::default()
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
struct DocumentState {
    count: usize,
    active: Option<u32>,
}

#[derive(Default)]
struct Tabs {
    selection: Swap<DocumentState>,
    remaining: f32,
    changed: usize,
    width: f32,
    order: Vec<u32>,
}

impl Tabs {
    fn timing(old: DocumentState, new: DocumentState) -> (u64, Curve) {
        let ms = if new.count == 0 {
            202
        } else if old.count == 0 {
            144
        } else if old.count < new.count {
            148
        } else if old.count > new.count {
            112
        } else {
            102
        };
        (ms, Curve::Enter)
    }
}

impl Workbench {
    pub(super) fn group_glide(&self, group: u32, window: &Window) -> f32 {
        if !cfg!(feature = "jde-ui") {
            return 1.;
        }
        let m = &self.part_grid.motion;
        let mut states = m.tabs.borrow_mut();
        let (tabs, active) = self.editors.group_tabs(group);
        let current = DocumentState { count: tabs.len(), active: active.map(|index| tabs[index].model_id) };
        let state = states.entry(group).or_default();
        if state.selection.current != Some(current) || state.selection.track.is_some() {
            if state.selection.current != Some(current) {
                let changed = state.order.iter().zip(tabs).position(|(id, tab)| *id != tab.model_id).unwrap_or(tabs.len().min(state.order.len()));
                state.changed = changed;
                state.width =
                    if state.order.len() > tabs.len() { self.tab_scroll(group, false).handle.bounds_for_item(changed).map_or(0., |b| f32::from(b.size.width)) } else { 0. };
                state.order.clear();
                state.order.extend(tabs.iter().map(|tab| tab.model_id));
            }
            state.selection.update(current, m.now(state.selection.track), self.glide_enabled(), |old| Tabs::timing(old, current));
            state.remaining = 1. - state.selection.progress(m, window);
        }
        if current.count == 0 || state.selection.previous.is_some_and(|p| p.count == 0) { 1. - state.remaining } else { 1. }
    }

    pub(super) fn forget_group_motion(&self, group: u32) {
        self.part_grid.motion.tabs.borrow_mut().remove(&group);
    }

    pub(super) fn tab_glide(&self, index: usize, active: bool, tab: Div) -> Div {
        if !cfg!(feature = "jde-ui") {
            return tab;
        }
        let states = self.part_grid.motion.tabs.borrow();
        let Some(state) = states.get(&self.editors.id) else { return tab };
        let Some(old) = state.selection.previous else { return tab };
        let new_tab = old.count < self.editors.editors.len() && index == state.changed;
        let dx = if index >= state.changed { state.width * state.remaining } else { 0. };
        let dy = if active { (if new_tab { 8. } else { 3. }) * state.remaining } else { 0. };
        tab.relative().left(px(dx.round())).top(px(dy.round())).when(new_tab, |tab| tab.opacity(1. - state.remaining))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(side: bool, bottom: f32) -> Places {
        let x = if side { 300. } else { 0. };
        let mut parts = Vec::new();
        if side {
            parts.push((Part::SideBar, [0., 0., x, 700.]));
        }
        if bottom < 700. {
            parts.push((Part::Editor, [x, 0., 1000. - x, 700. - bottom]));
        }
        if bottom > 0. {
            parts.push((Part::Panel, [x, 700. - bottom, 1000. - x, bottom]));
        }
        Places::new(&parts, Arrangement::default(), [1000., 700.])
    }

    #[test]
    fn side_and_terminal_share_a_seam_reverse_in_place_and_stop_on_resize_or_reduced_motion() {
        let start = Instant::now();
        for (off, on, part, open, close) in [(layout(false, 0.), layout(true, 0.), Part::SideBar, 184, 142), (layout(true, 0.), layout(true, 200.), Part::Panel, 196, 148)] {
            let mut grid = GridMotion::default();
            assert!(!grid.update(off, start, true));
            assert!(grid.update(on, start, true));
            let reveal = grid.flight.unwrap();
            assert_eq!(reveal.timing.duration, Duration::from_millis(open));
            assert_eq!(reveal.sample(start + reveal.timing.duration), on.rects);
            let half = start + Duration::from_millis(open / 2);
            let frame = reveal.sample(half);
            let editor = frame[Part::Editor as usize].unwrap();
            let pane = frame[part as usize].unwrap();
            match part {
                Part::SideBar => assert_eq!(pane[0] + pane[2], editor[0]),
                _ => assert_eq!(pane[1], editor[1] + editor[3]),
            }
            assert!(grid.update(off, half, true));
            let reversed = grid.flight.unwrap();
            assert_eq!(reversed.sample(half), frame);
            assert_eq!(reversed.extents[part as usize], on.rects[part as usize]);
            assert!(reversed.timing.duration < Duration::from_millis(close));
            assert_eq!(reversed.sample(half + reversed.timing.duration), off.rects);
            assert!(!grid.update(on, half, false));
            assert!(grid.flight.is_none());
            assert!(grid.update(off, half, true));
            assert_eq!(grid.flight.unwrap().timing.duration, Duration::from_millis(close));
            let resized = Places { size: [999., 700.], ..off };
            assert!(!grid.update(resized, half, true));
            assert!(grid.flight.is_none());
        }
    }

    #[test]
    fn maximize_and_restore_finish_exactly_on_the_configured_frame() {
        let mut m = Motion::default();
        let now = Instant::now();
        let normal = layout(true, 200.);
        let maximized = layout(true, 700.);
        assert!(!m.grid.update(normal, now, true));
        for (index, target) in [maximized, normal].into_iter().enumerate() {
            assert!(m.grid.update(target, now + Duration::from_millis(index as u64 * 215), true));
            let f = m.grid.flight.unwrap();
            assert_eq!(f.timing.curve, Curve::Smooth);
            assert_eq!(f.timing.duration, Duration::from_millis(215));
            m.seek_ms(Some(91));
            assert_ne!(f.sample(m.now(Some(f.timing))), target.rects);
            m.seek_ms(Some(215));
            assert_eq!(f.sample(m.now(Some(f.timing))), target.rects);
        }
    }

    #[test]
    fn terminal_groups_and_tabs_do_not_restart_on_new_output_or_typing() {
        let start = Instant::now();
        let one = Terminal { first: Some(1), count: 1, groups: 1 };
        let split = Terminal { count: 2, ..one };
        let next = Terminal { first: Some(3), groups: 2, ..one };
        for (old, new, ms) in [(one, split, 168), (split, one, 125), (split, next, 132), (next, one, 132)] {
            let mut state = Swap::default();
            state.update(old, start, true, |_| unreachable!());
            assert!(state.track.is_none());
            state.update(new, start, true, |previous| new.timing(previous));
            let track = state.track.unwrap();
            assert_eq!(track.duration, Duration::from_millis(ms));
            state.update(new, start + Duration::from_millis(50), true, |_| unreachable!());
            assert_eq!(state.track.unwrap().at, start);
            state.update(new, start + track.duration, true, |_| unreachable!());
            assert!(state.track.is_none() && state.previous.is_none());
            state.update(old, start + track.duration, false, |_| unreachable!());
            assert!(state.track.is_none() && state.previous.is_none());
        }
        let tabs = |count, active| DocumentState { count, active };
        let (empty, a, b, c) = (tabs(0, None), tabs(1, Some(3)), tabs(2, Some(9)), tabs(2, Some(3)));
        for (from, to, ms) in [(a, b, 148), (b, c, 102), (c, a, 112), (a, empty, 202), (empty, a, 144)] {
            assert_eq!(Tabs::timing(from, to).0, ms);
        }
    }

    #[test]
    fn returning_to_the_previous_panel_reverses_the_current_offset() {
        let start = Instant::now();
        let mut panel = Swap::default();
        panel.update("issues", start, true, |_| unreachable!());
        panel.update("output", start, true, |_| (132, Curve::Enter));
        let mid = start + Duration::from_millis(45);
        let travelled = panel.track.unwrap().sample(mid);
        panel.update("issues", mid, true, |_| (132, Curve::Enter));
        let back = panel.track.unwrap();
        assert_eq!(back.sample(mid), 1. - travelled);
        assert!(back.duration < Duration::from_millis(132));
        panel.update("issues", mid + back.duration, true, |_| unreachable!());
        assert!(panel.track.is_none());
    }

    #[test]
    fn only_a_visible_folder_twist_animates_and_scroll_or_reduced_motion_cancel_it() {
        let mut f = Folders::default();
        let mut row =
            crate::explorer::Row { path: "src".into(), name: "src".into(), depth: 1, is_dir: true, has_nests: false, expanded: false, is_new: false, compressed: Vec::new() };
        let now = Instant::now();
        f.update(std::slice::from_ref(&row), 0, 1, 25., true, now);
        assert!(f.track.is_none());
        row.expanded = true;
        f.update(std::slice::from_ref(&row), 0, 99_000, 25., true, now);
        assert_eq!(f.rows.len(), 1);
        let t = f.track.unwrap();
        assert_eq!(t.duration, Duration::from_millis(136));
        let half = now + Duration::from_millis(68);
        let opening = FolderTransition { remaining: 1. - t.sample(half), ..f.transition };
        assert!(opening.at(0, true).arrow.is_none());
        assert!(opening.at(1, false).fade > 0.);
        row.expanded = false;
        f.update(std::slice::from_ref(&row), 0, 1, 25., true, half);
        assert_eq!(f.track.unwrap().duration, Duration::from_millis(106));
        assert_eq!(opening.at(0, false).arrow, f.transition.at(0, false).arrow);
        f.update(std::slice::from_ref(&row), 1, 1, 25., true, half);
        assert!(f.track.is_none());
        row.expanded = true;
        f.update(&[row], 1, 99_000, 25., false, half);
        assert!(f.track.is_none());
    }

    #[cfg(feature = "jde-ui")]
    fn moving_window<'a>(app: &'a mut gpui::TestAppContext, name: &str, ms: u64) -> (PathBuf, Entity<Workbench>, &'a mut gpui::VisualTestContext) {
        use super::super::part_grid::tests::{open, stores};
        use config::registry::Registry;
        use config::service::Settings;
        let dir = std::env::temp_dir().join(format!("jde-motion-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("User")).unwrap();
        let settings = Settings::load(Registry::with_extensions(&[]), dir.join("User"), None);
        let stores = stores();
        stores.workspace.lock().unwrap().set("workbench.panelpart.activepanelid", super::super::output_view::OUTPUT_VIEW_ID.to_string());
        let (w, cx) = open(None, &stores, app);
        w.update(cx, |w, cx| {
            *w.settings.lock().unwrap() = settings;
            w.update_setting("workbench.reduceMotion", serde_json::json!("off"));
            assert!(!w.is_motion_reduced());
            w.part_grid.motion.seek_ms(Some(ms));
            cx.notify();
        });
        cx.update(|window, cx| drop(window.draw(cx)));
        (dir, w, cx)
    }

    #[cfg(feature = "jde-ui")]
    #[gpui::test]
    fn closing_settings_during_entrance_releases_the_editor_before_the_shade(app: &mut gpui::TestAppContext) {
        let (dir, w, cx) = moving_window(app, "settings", 38);
        cx.update(|window, cx| {
            w.update(cx, |w, cx| {
                w.execute_command("workbench.action.openSettings2", vec![], window, cx);
                assert!(w.modal_group_open());
            });
            drop(window.draw(cx));
        });
        w.read_with(cx, |w, _| {
            let shade = w.part_grid.motion.scrim.get();
            assert!(shade.current == Some(true) && shade.track.is_some());
        });
        cx.update(|window, cx| {
            w.update(cx, |w, cx| w.close_modal_group(window, cx));
            drop(window.draw(cx));
        });
        w.update(cx, |w, cx| {
            assert!(!w.modal_group_open());
            let shade = w.part_grid.motion.scrim.get();
            assert!(shade.current == Some(false) && shade.track.is_some());
            w.part_grid.motion.seek_ms(Some(200));
            cx.notify();
        });
        cx.update(|window, cx| drop(window.draw(cx)));
        w.read_with(cx, |w, _| assert!(w.part_grid.motion.scrim.get().track.is_none()));
        cx.update(|window, _| window.remove_window());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "jde-ui")]
    #[gpui::test]
    fn grabbing_the_panel_during_reveal_starts_dragging_at_the_drawn_seam(app: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton, point};
        let (dir, w, cx) = moving_window(app, "sash", 120);
        cx.simulate_keystrokes(&crate::keybindings::primary_keys("secondary-j"));
        cx.update(|window, cx| drop(window.draw(cx)));
        let (position, y) = w.read_with(cx, |w, _| {
            let m = &w.part_grid.motion;
            let flight = m.grid.flight.unwrap();
            let index = Part::Panel as usize;
            let [x, y, width, _] = flight.sample(m.now(Some(flight.timing)))[index].unwrap();
            assert!(y > flight.target.rects[index].unwrap()[1]);
            (point(px(x + width / 2.), px(w.title_bar_height(false) + y)), y)
        });
        cx.simulate_mouse_move(position, None, Modifiers::none());
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        w.read_with(cx, |w, _| {
            let grid = w.part_grid.grid.as_ref().unwrap();
            assert!(grid.dragged_sash().is_some());
            assert!((grid.part_bounds(Part::Panel).unwrap()[1] - y).abs() <= 1.);
        });
        let up = position - point(px(0.), px(32.));
        cx.simulate_mouse_move(up, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(up, MouseButton::Left, Modifiers::none());
        w.read_with(cx, |w, _| {
            let grid = w.part_grid.grid.as_ref().unwrap();
            assert!(grid.dragged_sash().is_none() && w.part_grid.motion.grid.flight.is_none());
            assert!((grid.part_bounds(Part::Panel).unwrap()[1] - (y - 32.)).abs() <= 1.);
        });
        cx.update(|window, _| window.remove_window());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "jde-ui")]
    #[gpui::test]
    fn sidebar_frames_leave_the_status_bar_cached_and_shortcuts_and_reduced_motion_take_effect_at_once(app: &mut gpui::TestAppContext) {
        let (dir, w, cx) = moving_window(app, "grid", 0);
        let draw = |cx: &mut gpui::VisualTestContext| cx.update(|window, cx| drop(window.draw(cx)));
        let renders = |cx: &mut gpui::VisualTestContext| w.read_with(cx, |w, cx| w.part_view_entity(CachedPart::StatusBar).unwrap().read(cx).renders);
        let key = crate::keybindings::primary_keys("secondary-b");
        cx.simulate_keystrokes(&key);
        draw(cx);
        let before = renders(cx);
        let presented = w.update(cx, |w, cx| {
            assert!(w.is_part_visible(Part::SideBar));
            let m = &w.part_grid.motion;
            m.seek_ms(Some(70));
            let layer = m.layer.as_ref().unwrap();
            gpui::App::notify(cx, layer.entity_id());
            let f = m.grid.flight.unwrap();
            f.sample(m.now(Some(f.timing)))
        });
        draw(cx);
        assert_eq!(renders(cx), before);
        cx.simulate_keystrokes(&key);
        draw(cx);
        w.update(cx, |w, cx| {
            assert!(!w.is_part_visible(Part::SideBar));
            assert_eq!(w.part_grid.motion.grid.flight.unwrap().from, presented);
            w.update_setting("workbench.reduceMotion", serde_json::json!("on"));
            assert!(w.is_motion_reduced());
            cx.notify();
        });
        draw(cx);
        cx.simulate_keystrokes(&key);
        draw(cx);
        w.read_with(cx, |w, _| {
            assert!(w.is_part_visible(Part::SideBar));
            assert!(w.part_grid.motion.grid.flight.is_none() && w.part_grid.motion.layer.is_none());
        });
        cx.update(|window, _| window.remove_window());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
