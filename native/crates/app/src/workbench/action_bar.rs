//! actionbar.ts keyboard navigation: each bar's items take the focus one at a time, the arrows of the bar's
//! orientation, Home and End move it, Enter and Space press the focused item, and showHover shows its hover.
//! A bar is one tab stop (roving tabindex): the item it last focused, else its first.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, BorderStyle, Bounds, Context, Div, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Stateful, Styled, IntoElement, Window, canvas, fill, outline, px};

use super::Workbench;

#[derive(Default)]
pub(super) struct ActionBars {
    #[cfg(all(test, feature = "jde-ui"))]
    pointer_probe: Option<Rc<RefCell<Vec<FocusHandle>>>>,
    pub(super) handles: RefCell<HashMap<(&'static str, String), FocusHandle>>,
    /// Each bar's items in the last frame's order, with their bounds.
    drawn: Rc<RefCell<HashMap<&'static str, Vec<DrawnItem>>>>,
    /// Each bar's items from the last frame that drew any, for the roving tab stop of a bar cleared before its items.
    previous: RefCell<HashMap<&'static str, Vec<DrawnItem>>>,
    /// actionbar.ts `focusedItem`: the item the bar gives the focus back to.
    last: HashMap<&'static str, FocusHandle>,
    /// The names of an editor window's own bars, by the main window's name and the window's part.
    part_bars: RefCell<HashMap<(&'static str, u32), &'static str>>,
}

struct DrawnItem {
    focus: FocusHandle,
    bounds: Bounds<Pixels>,
    /// Fixed actions take part in keyboard navigation but cannot anchor a view drop.
    fixed: bool,
}

impl Workbench {
    /// The bar's container with its key handler; rendering it forgets the items the last frame drew.
    pub(super) fn action_bar(&self, bar: &'static str, vertical: bool, container: Div, cx: &mut Context<Self>) -> Div {
        self.forget_action_bar_items(bar);
        container.on_key_down(cx.listener(move |workbench, event: &KeyDownEvent, window, cx| workbench.action_bar_key(bar, vertical, event, window, cx)))
    }

    /// One item of the bar: it takes the focus, keeps a mouse press from taking it (actionViewItems.ts stops the
    /// mouse down), and draws the focused label's 1px `focusBorder` outline (workbench.css) inside it. `own_tab_stop`:
    /// the item is a tab stop of its own, as each tab's close actions (one action bar per tab).
    pub(super) fn action_bar_item(&self, bar: &'static str, key: &str, item: Stateful<Div>, cx: &App) -> Stateful<Div> {
        self.action_bar_item_with_tab_stop(bar, key, false, item, cx)
    }

    pub(super) fn action_bar_item_with_tab_stop(&self, bar: &'static str, key: &str, own_tab_stop: bool, item: Stateful<Div>, cx: &App) -> Stateful<Div> {
        self.tracked_bar_item(bar, key, own_tab_stop, false, item, cx)
    }

    #[cfg(all(feature = "jde-ui", target_os = "macos"))]
    pub(super) fn fixed_activity_item(&self, key: &str, item: Stateful<Div>, cx: &App) -> Stateful<Div> {
        self.tracked_bar_item("activity", key, false, true, item, cx)
    }

    fn tracked_bar_item(&self, bar: &'static str, key: &str, own_tab_stop: bool, fixed: bool, item: Stateful<Div>, cx: &App) -> Stateful<Div> {
        let focus = self.action_bar_focus(bar, key, cx);
        // A compact toolbar button has a 24-point target independent of its 16-point
        // glyph. Keep the text labels and terminal session title at their natural width.
        #[cfg(feature = "jde-ui")]
        let item = if matches!(bar, super::view_panes::FILE_VIEW | super::editor_view::EDITOR_ACTIONS)
            || (bar == super::terminal_view::TERMINAL_VIEW_ID && key != "single-tab")
        {
            item.min_w(px(24.)).min_h(px(24.))
        } else {
            item
        };
        // A test may observe actual GPUI dispatch without activating a destructive action.
        #[cfg(all(test, feature = "jde-ui"))]
        let item = if let Some(probe) = self.action_bars.pointer_probe.clone() {
            let target = focus.clone();
            item.on_mouse_move(move |_, _, _| probe.borrow_mut().push(target.clone()))
        } else {
            item
        };
        let tab_stop = own_tab_stop || self.is_roving_tab_stop(bar, &focus);
        let drawn = self.action_bars.drawn.clone();
        let border = self.theme.color("focusBorder");
        let painted = focus.clone();
        // `activity_item_focus_indicator` draws the activity bar's, which depends on the item being checked.
        let own_indicator = bar == "activity";
        item.relative()
            .track_focus(&focus.clone().tab_stop(tab_stop))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(
                canvas(move |bounds, _, _| drawn.borrow_mut().entry(bar).or_default().push(DrawnItem { focus, bounds, fixed }), move |bounds, _, window, _| {
                    if let Some(border) = border.filter(|_| !own_indicator && painted.is_focused(window)) {
                        window.paint_quad(outline(bounds, border, BorderStyle::Solid));
                    }
                })
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    /// actionbar.ts `setFocusable`/`focus`: the item with `tabIndex = 0`, the bar's `focusedItem`, else its first item.
    /// A bar not drawn yet makes every item a stop for its first frame.
    fn is_roving_tab_stop(&self, bar: &'static str, focus: &FocusHandle) -> bool {
        let drawn = self.action_bars.drawn.borrow();
        let previous = self.action_bars.previous.borrow();
        let Some(items) = drawn.get(bar).filter(|items| !items.is_empty()).or_else(|| previous.get(bar)) else { return true };
        let last = self.action_bars.last.get(bar).filter(|last| items.iter().any(|item| &item.focus == *last));
        last.unwrap_or(&items[0].focus) == focus
    }

    /// activityaction.css: a focused checked activity item's label has a rounded `focusBorder` outline outside it, an
    /// unchecked one the 2px `activityBar.activeBorder` indicator on its left edge.
    pub(super) fn activity_item_focus_indicator(&self, key: &str, checked: bool, cx: &App) -> impl IntoElement {
        let focus = self.action_bar_focus("activity", key, cx);
        let border = self.theme.color("focusBorder");
        let indicator = self.theme.color("activityBar.activeBorder");
        canvas(|_, _, _| {}, move |bounds, _, window, _| {
            if !focus.is_focused(window) {
                return;
            }
            let quad = match (checked, border, indicator) {
                (true, Some(border), _) => outline(bounds.dilate(px(1.)), border, BorderStyle::Solid).corner_radii(px(4.)),
                (false, _, Some(indicator)) => fill(Bounds::new(bounds.origin, gpui::size(px(2.), bounds.size.height)), indicator),
                _ => return,
            };
            window.paint_quad(quad);
        })
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(super) fn action_bar_focus(&self, bar: &'static str, key: &str, cx: &App) -> FocusHandle {
        self.action_bars.handles.borrow_mut().entry((bar, key.to_owned())).or_insert_with(|| cx.focus_handle()).clone()
    }

    /// `bar` of an editor window's part, with its own items and focus.
    pub(super) fn part_action_bar(&self, bar: &'static str, part: u32) -> &'static str {
        // shortcut: leaks one short name per bar and editor window opened; make bar names owned if windows churn.
        self.action_bars.part_bars.borrow_mut().entry((bar, part)).or_insert_with(|| format!("{bar}-{part}").leak())
    }

    /// Forgets the items the last frame drew in a bar drawn without `action_bar`'s container.
    pub(super) fn forget_action_bar_items(&self, bar: &'static str) {
        let drawn = self.action_bars.drawn.borrow_mut().insert(bar, Vec::new());
        if let Some(drawn) = drawn.filter(|items| !items.is_empty()) {
            self.action_bars.previous.borrow_mut().insert(bar, drawn);
        }
    }

    /// Where the last frame drew the bar's item `key`.
    pub(super) fn drawn_action_bar_item_bounds(&self, bar: &'static str, key: &str, cx: &App) -> Bounds<Pixels> {
        let focus = self.action_bar_focus(bar, key, cx);
        self.action_bars.drawn.borrow()[bar].iter().find(|item| item.focus == focus).expect("an item the last frame drew").bounds
    }

    /// Span of the drawn view containers, excluding fixed commands at either end.
    pub(super) fn drawn_action_bar_extent(&self, bar: &'static str) -> Option<Bounds<Pixels>> {
        let drawn = self.action_bars.drawn.borrow();
        let items = drawn.get(bar)?;
        let first = items.iter().find(|item| !item.fixed)?;
        let last = items.iter().rfind(|item| !item.fixed)?;
        Some(first.bounds.union(&last.bounds))
    }

    /// The key of the drawn view container that hosts the insertion line.
    pub(super) fn drawn_action_bar_end(&self, bar: &'static str, first: bool) -> Option<String> {
        let drawn = self.action_bars.drawn.borrow();
        let mut items = drawn.get(bar)?.iter().filter(|item| !item.fixed);
        let focus = &if first { items.next() } else { items.next_back() }?.focus;
        self.action_bars.handles.borrow().iter().find(|((handle_bar, _), handle)| *handle_bar == bar && *handle == focus).map(|((_, key), _)| key.clone())
    }

    /// The bar's items the last frame drew, in their order.
    #[cfg(test)]
    pub(super) fn drawn_action_bar_items(&self, bar: &'static str) -> Vec<FocusHandle> {
        self.action_bars.drawn.borrow().get(bar).map(|items| items.iter().map(|item| item.focus.clone()).collect()).unwrap_or_default()
    }

    /// actionbar.ts `focus()`: the item that last had the focus, else the first.
    pub(super) fn focus_action_bar(&mut self, bar: &'static str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let drawn = self.action_bars.drawn.borrow();
        let Some(items) = drawn.get(bar).filter(|items| !items.is_empty()) else { return false };
        let last = self.action_bars.last.get(bar).and_then(|last| items.iter().find(|item| &item.focus == last));
        let focus = last.unwrap_or(&items[0]).focus.clone();
        drop(drawn);
        window.focus(&focus, cx);
        self.action_bars.last.insert(bar, focus);
        true
    }

    /// actionbar.ts `onKeyDown`: the previous and next keys of the orientation loop around, Home and End jump.
    fn action_bar_key(&mut self, bar: &'static str, vertical: bool, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let drawn = self.action_bars.drawn.borrow();
        let Some(items) = drawn.get(bar) else { return };
        let Some(current) = items.iter().position(|item| item.focus.is_focused(window)) else { return };
        let (previous, next) = if vertical { ("up", "down") } else { ("left", "right") };
        let last = items.len() - 1;
        let target = match event.keystroke.key.as_str() {
            key if key == previous => if current == 0 { last } else { current - 1 },
            key if key == next => if current == last { 0 } else { current + 1 },
            "home" => 0,
            "end" => last,
            _ => return,
        };
        let focus = items[target].focus.clone();
        drop(drawn);
        cx.stop_propagation();
        window.focus(&focus, cx);
        self.action_bars.last.insert(bar, focus);
        self.dismiss_hover(cx);
        self.hover_focused_action_item(window, cx);
    }

    /// The bar holding the focused item.
    pub(super) fn focused_action_bar(&self, window: &Window) -> Option<&'static str> {
        let drawn = self.action_bars.drawn.borrow();
        drawn.iter().find(|(_, items)| items.iter().any(|item| item.focus.is_focused(window))).map(|(bar, _)| *bar)
    }

    /// The focused bar item's bounds as last drawn.
    pub(super) fn focused_action_bar_item(&self, window: &Window) -> Option<Bounds<Pixels>> {
        let drawn = self.action_bars.drawn.borrow();
        drawn.values().flatten().find(|item| item.focus.is_focused(window)).map(|item| item.bounds)
    }
}

/// Probe the actual item handlers at their center and inside all four edges. Sample
/// on physical pixel centers at both integral and fractional display scales.
#[cfg(all(test, feature = "jde-ui"))]
#[gpui::test]
fn preview_compact_action_targets_survive_fractional_scaling(app: &mut gpui::TestAppContext) {
    use super::part_grid::tests::{open, stores};
    let project = std::env::temp_dir().join(format!("jde-controls-{}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let path = project.join("orbit.rs");
    std::fs::write(&path, "fn main() {}\n").unwrap();
    let (workbench, cx) = open(Some(project.clone()), &stores(), app);
    let probe = Rc::new(RefCell::new(Vec::new()));
    workbench.update_in(cx, |w, window, cx| {
        w.part_grid.motion.seek_ms(Some(215));
        w.action_bars.pointer_probe = Some(probe.clone());
        w.open_file(path, true, window, cx);
        w.execute_command("workbench.action.terminal.new", vec![], window, cx);
        window.refresh();
    });
    let mut errors = Vec::new();
    for scale in [1.0, 1.25, 2.0] {
        cx.simulate_scale_factor_change(scale);
        for (width, height) in [(1152., 720.), (1440., 900.)] {
            cx.simulate_resize(gpui::size(px(width), px(height)));
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let items = workbench.read_with(cx, |w, _| {
                let mut items = Vec::new();
                let handles = w.action_bars.handles.borrow();
                for (bar, buttons) in w.action_bars.drawn.borrow().iter() {
                    if !matches!(*bar, super::view_panes::FILE_VIEW | super::editor_view::EDITOR_ACTIONS | super::editor_view::TAB_ACTIONS | super::terminal_view::TERMINAL_VIEW_ID | "title-actions") {
                        continue;
                    }
                    for button in buttons {
                        let b = button.bounds;
                        let key = handles.iter().find(|(_, f)| **f == button.focus).map(|((_, k), _)| k.as_str()).unwrap_or("?");
                        if key == "single-tab" || b.size.width > px(48.) {
                            continue;
                        }
                        assert!(b.size.width >= px(24.) && b.size.height >= px(24.), "{bar}/{key} {b:?}");
                        items.push((format!("{bar}/{key}"), button.focus.clone(), b));
                    }
                }
                items.sort_by(|a, b| a.0.cmp(&b.0));
                items
            });
            assert!(items.len() >= 14, "only {} controls: {:?}", items.len(), items.iter().map(|x| &x.0).collect::<Vec<_>>());
            for (name, focus, b) in &items {
                let snap = |p: Pixels| px(((f32::from(p) * scale).floor() + 0.5) / scale);
                for (x, y) in [(0.5, 0.5), (0.06, 0.5), (0.94, 0.5), (0.5, 0.06), (0.5, 0.94)] {
                    let p = gpui::point(snap(b.left() + b.size.width * x), snap(b.top() + b.size.height * y));
                    probe.borrow_mut().clear();
                    cx.simulate_mouse_move(p, None, gpui::Modifiers::none());
                    if probe.borrow().as_slice() != std::slice::from_ref(focus) {
                        errors.push(format!("{width} at {scale} {name} ({x},{y})"));
                    }
                }
            }
        }
    }
    std::fs::remove_dir_all(project).unwrap();
    assert!(errors.is_empty(), "{} unexpected hits: {:?}", errors.len(), &errors[..errors.len().min(15)]);
}
