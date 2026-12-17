//! Shared paint for floating JDE surfaces. Call after a widget has applied its
//! existing colors. The owning widget still lays out and hit-tests its rows.
use super::{ThemeKind, Workbench};
use gpui::{BoxShadow, Styled, point, px, rgba};

/// Explicit label measurements run before the corresponding div is drawn.
/// Use its declared family and the same per-window scaling as the text stack.
pub(super) fn label_font(window: &gpui::Window, size: f32) -> (gpui::Font, gpui::Pixels) {
    if cfg!(feature = "jde-preview") {
        let (family, size) = window.adjusted_text_font("JDE Halo Sans", px(size));
        (gpui::font(family), size)
    } else {
        (window.text_style().font(), px(size))
    }
}

/// Hover changes only the overlay. GPUI tracks this entity while drawing an
/// open menu, so its notification refreshes the window without notifying
/// every cached PartView that observes the Workbench.
#[cfg(feature = "jde-preview")]
pub(super) struct MenuPaint(gpui::Entity<()>);

#[cfg(feature = "jde-preview")]
impl MenuPaint {
    pub(super) fn new(cx: &mut gpui::App) -> Self {
        use gpui::AppContext;
        Self(cx.new(|_| ()))
    }

    pub(super) fn track(&self, cx: &gpui::App) {
        self.0.read(cx);
    }

    pub(super) fn redraw(&self, cx: &mut gpui::App) {
        cx.notify(self.0.entity_id());
    }
}

fn high_contrast(w: &Workbench) -> bool {
    matches!(w.theme.kind, ThemeKind::HighContrastDark | ThemeKind::HighContrastLight)
}

pub(super) const fn control_radius(standard: f32) -> f32 {
    if cfg!(feature = "jde-preview") { 8. } else { standard }
}

pub(super) fn surface<T: Styled>(element: T, w: &Workbench, radius: f32) -> T {
    if !cfg!(feature = "jde-preview") {
        return element;
    }
    let element = element.rounded(px(radius));
    if high_contrast(w) {
        return element.border_1().border_color(w.theme.color("contrastBorder").unwrap_or_else(|| w.color("foreground")));
    }
    let light = matches!(w.theme.kind, ThemeKind::Light);
    let shadow = |offset, blur, color| BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(offset)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    let edge = w.theme.color("contrastBorder").unwrap_or_else(|| w.color("foreground").opacity(if light { 0.13 } else { 0.105 }));
    let element = element.border_1().border_color(edge).shadow(vec![
        shadow(2., 4., if light { 0x11223b0f } else { 0x060b1633 }),
        shadow(10., 26., if light { 0x11223b24 } else { 0x060b1663 }),
    ]);
    if w.theme.settings_id.starts_with("JDE ") {
        element.bg(w.color("editorWidget.background"))
    } else {
        element
    }
}

pub(super) fn row<T: Styled>(element: T, w: &Workbench, active: bool) -> T {
    if !cfg!(feature = "jde-preview") {
        return element;
    }
    let element = element.rounded(px(8.));
    if active && !high_contrast(w) && w.theme.settings_id.starts_with("JDE ") {
        element.bg(w.color("quickInputList.focusBackground"))
    } else {
        element
    }
}
