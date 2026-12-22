//! AccessKit owns the content view's AX methods and omits native subviews.
//! Preserve its virtual tree and include live, unobscured WebKit panel trees.
//! The hooks run only on AX queries, never while rendering a GPUI frame.

use super::{View, gpui_view};
use gpui::Window;
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_app_kit::{NSAccessibilityUnignoredChildrenForOnlyChild, NSView};
use objc2_foundation::{NSArray, NSPoint, NSRect};
use std::{
    cell::{Cell, RefCell},
    ptr,
    rc::{Rc, Weak},
};

type Children = extern "C-unwind" fn(&NSView, Sel) -> *mut NSArray;
type Focus = extern "C-unwind" fn(&NSView, Sel) -> *mut AnyObject;
type HitTest = extern "C-unwind" fn(&NSView, Sel, NSPoint) -> *mut AnyObject;

#[derive(Clone, Copy)]
struct Originals {
    class: &'static AnyClass,
    children: Children,
    focus: Focus,
    hit_test: HitTest,
}

thread_local! {
    // Neither registry retains a window. An NSView is retained only by its
    // owning Native and temporarily by an AX query; dead entries are pruned.
    static VIEWS: RefCell<Vec<Weak<NativeAccessibility>>> = const { RefCell::new(Vec::new()) };
    static METHODS: RefCell<Vec<Originals>> = const { RefCell::new(Vec::new()) };
}

pub(super) struct NativeAccessibility {
    view: View,
    blocked: Cell<bool>,
}

impl NativeAccessibility {
    pub(super) fn set_blocked(&self, blocked: bool) {
        self.blocked.set(blocked);
    }
}

pub(super) fn register(window: &Window, view: &View) -> Option<Rc<NativeAccessibility>> {
    let content = gpui_view(window).window()?.contentView()?;
    install(&content)?;
    let state = Rc::new(NativeAccessibility {
        view: view.clone(),
        blocked: Cell::new(false),
    });
    VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        views.retain(|view| view.strong_count() > 0);
        views.push(Rc::downgrade(&state));
    });
    Some(state)
}

/// Patch only AccessKit's own content-view subclass. Never change NSView or
/// WKWebView, replace an object's class, or disturb its KVO subclass chain.
fn install(content: &NSView) -> Option<()> {
    let object: &AnyObject = content;
    let mut class = Some(object.class());
    let class = loop {
        let current = class?;
        if current
            .name()
            .to_bytes()
            .starts_with(b"AccessKitSubclassOf")
        {
            break current;
        }
        class = current.superclass();
    };
    if METHODS.with(|methods| {
        methods
            .borrow()
            .iter()
            .any(|entry| ptr::eq(entry.class, class))
    }) {
        return Some(());
    }
    let children = class.instance_method(sel!(accessibilityChildren))?;
    let focus = class.instance_method(sel!(accessibilityFocusedUIElement))?;
    let hit_test = class.instance_method(sel!(accessibilityHitTest:))?;
    // SAFETY: AccessKit's pinned SubclassingAdapter declares precisely these
    // three NSView selectors and object/NSPoint signatures. Their IMPs and this
    // statically linked bridge live for the process lifetime. Installation is
    // on AppKit's main thread, before registering any view with the bridge.
    let original = unsafe {
        Originals {
            class,
            children: std::mem::transmute::<Imp, Children>(children.implementation()),
            focus: std::mem::transmute::<Imp, Focus>(focus.implementation()),
            hit_test: std::mem::transmute::<Imp, HitTest>(hit_test.implementation()),
        }
    };
    METHODS.with(|methods| methods.borrow_mut().push(original));
    // SAFETY: The replacements have the original selectors' signatures,
    // preserve their +0 ownership conventions, and retain every live object
    // they inspect. Main-thread callbacks release the registry borrow before
    // calling AppKit or AccessKit, including during reentrant AX queries.
    unsafe {
        children.set_implementation(std::mem::transmute::<Children, Imp>(accessibility_children));
        focus.set_implementation(std::mem::transmute::<Focus, Imp>(accessibility_focus));
        hit_test.set_implementation(std::mem::transmute::<HitTest, Imp>(accessibility_hit_test));
    }
    Some(())
}

fn originals(view: &NSView) -> Option<Originals> {
    let object: &AnyObject = view;
    let mut class = Some(object.class());
    METHODS.with(|methods| {
        let methods = methods.borrow();
        while let Some(current) = class {
            if let Some(original) = methods.iter().find(|entry| ptr::eq(entry.class, current)) {
                return Some(*original);
            }
            class = current.superclass();
        }
        None
    })
}

fn eligible(blocked: bool, attached: bool, hidden: bool, visible: NSRect) -> bool {
    !blocked && attached && !hidden && visible.size.width > 0. && visible.size.height > 0.
}

fn views(content: &NSView) -> Vec<Rc<NativeAccessibility>> {
    let views = VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        views.retain(|view| view.strong_count() > 0);
        views.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()
    });
    views
        .into_iter()
        .filter(|state| {
            eligible(
                state.blocked.get(),
                state.view.isDescendantOf(content),
                state.view.isHiddenOrHasHiddenAncestor(),
                state.view.visibleRect(),
            )
        })
        .collect()
}

extern "C-unwind" fn accessibility_children(content: &NSView, selector: Sel) -> *mut NSArray {
    let Some(original) = originals(content) else {
        return ptr::null_mut();
    };
    let children = (original.children)(content, selector);
    let views = views(content);
    if views.is_empty() {
        return children;
    }
    // SAFETY: The original NSView selector returns a live NSArray or nil,
    // valid for this autorelease pool. Iteration retains each object.
    let mut combined = unsafe { children.as_ref() }
        .map(|children| children.iter().collect::<Vec<_>>())
        .unwrap_or_default();
    for state in views {
        // SAFETY: This is a retained WKWebView on the main thread. AppKit
        // flattens ignored native containers using the WebKit AX protocol.
        let native = unsafe { NSAccessibilityUnignoredChildrenForOnlyChild(&state.view) };
        for child in native.iter() {
            if !combined
                .iter()
                .any(|existing| ptr::eq(&**existing, &*child))
            {
                combined.push(child);
            }
        }
    }
    Retained::autorelease_return(NSArray::from_retained_slice(&combined))
}

extern "C-unwind" fn accessibility_focus(content: &NSView, selector: Sel) -> *mut AnyObject {
    let Some(original) = originals(content) else {
        return ptr::null_mut();
    };
    for state in views(content) {
        let Some(responder) = state
            .view
            .window()
            .and_then(|window| window.firstResponder())
        else {
            continue;
        };
        let Some(responder) = responder.downcast_ref::<NSView>() else {
            continue;
        };
        if responder.isDescendantOf(&state.view) {
            // SAFETY: A visible retained WKWebView implements this NSView AX
            // selector. It returns its focused native descendant at +0.
            let focus: *mut AnyObject =
                unsafe { msg_send![&*state.view, accessibilityFocusedUIElement] };
            if !focus.is_null()
                && !ptr::eq(
                    focus.cast_const(),
                    content as *const NSView as *const AnyObject,
                )
            {
                return focus;
            }
        }
    }
    (original.focus)(content, selector)
}

fn contains(rect: NSRect, point: NSPoint) -> bool {
    point.x >= rect.origin.x
        && point.y >= rect.origin.y
        && point.x < rect.origin.x + rect.size.width
        && point.y < rect.origin.y + rect.size.height
}

fn native_hit_allowed(rect: NSRect, point: NSPoint, routed_to_native: bool) -> bool {
    routed_to_native && contains(rect, point)
}

extern "C-unwind" fn accessibility_hit_test(
    content: &NSView,
    selector: Sel,
    point: NSPoint,
) -> *mut AnyObject {
    let Some(original) = originals(content) else {
        return ptr::null_mut();
    };
    // GPUI's normal NSView hit test consults its painted scene before falling
    // through to a native view. Preserve that per-point decision: a toast,
    // hover or action widget may cover only a small part of a WebKit panel.
    // NSView::hitTest takes coordinates in the view's superview, unlike the
    // accessibility selector, which takes a point in screen coordinates.
    let recipient = content.window().and_then(|window| {
        let point = window.convertPointFromScreen(point);
        // SAFETY: This main-thread AX query retains the owning NSWindow, so
        // the attached content view's parent is alive; objc2 retains it here.
        let parent = unsafe { content.superview() };
        let point = parent.map_or(point, |parent| parent.convertPoint_fromView(point, None));
        content.hitTest(point)
    });
    for state in views(content).into_iter().rev() {
        let Some(window) = state.view.window() else {
            continue;
        };
        let local = state
            .view
            .convertPoint_fromView(window.convertPointFromScreen(point), None);
        let routed_to_native = recipient
            .as_ref()
            .is_some_and(|recipient| recipient.isDescendantOf(&state.view));
        if native_hit_allowed(state.view.visibleRect(), local, routed_to_native) {
            // SAFETY: A visible retained WKWebView implements this NSView AX
            // selector and accepts the original point in screen coordinates.
            let hit: *mut AnyObject =
                unsafe { msg_send![&*state.view, accessibilityHitTest: point] };
            if !hit.is_null()
                && !ptr::eq(
                    hit.cast_const(),
                    content as *const NSView as *const AnyObject,
                )
            {
                return hit;
            }
        }
    }
    (original.hit_test)(content, selector, point)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSSize;

    #[test]
    fn hidden_covered_detached_and_fully_clipped_panels_are_excluded() {
        let shown = NSRect::new(NSPoint::new(0., 0.), NSSize::new(100., 80.));
        assert!(eligible(false, true, false, shown));
        assert!(!eligible(true, true, false, shown));
        assert!(!eligible(false, false, false, shown));
        assert!(!eligible(false, true, true, shown));
        assert!(!eligible(false, true, false, NSRect::ZERO));
    }

    #[test]
    fn native_hit_testing_respects_the_visible_clip_and_window_point() {
        let clipped = NSRect::new(NSPoint::new(20., 30.), NSSize::new(100., 80.));
        assert!(contains(clipped, NSPoint::new(20., 30.)));
        assert!(contains(clipped, NSPoint::new(119., 109.)));
        for point in [
            NSPoint::new(19., 40.),
            NSPoint::new(25., 29.),
            NSPoint::new(120., 40.),
            NSPoint::new(25., 110.),
            NSPoint::new(f64::NAN, 40.),
        ] {
            assert!(!contains(clipped, point));
        }
    }

    #[test]
    fn a_host_overlay_recipient_wins_inside_a_webview() {
        let visible = NSRect::new(NSPoint::new(0., 0.), NSSize::new(100., 80.));
        let point = NSPoint::new(50., 40.);
        assert!(native_hit_allowed(visible, point, true));
        assert!(!native_hit_allowed(visible, point, false));
        assert!(!native_hit_allowed(visible, NSPoint::new(100., 40.), true));
    }
}
