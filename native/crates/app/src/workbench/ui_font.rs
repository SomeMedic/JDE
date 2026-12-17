//! The UI font belongs to the window. Keep editor and terminal metrics independent.
use config::service::Settings;
use gpui::{SharedString, Window};

pub(super) const DEFAULT_SIZE: f32 = 14.;
pub(super) const MIN_SIZE: f32 = 12.;
pub(super) const MAX_SIZE: f32 = 18.;
const CHROME: &[&str] = &["JDE Halo Sans", "JDE Halo Display"];

pub(super) struct UiFont {
    family: Option<SharedString>,
    scale: f32,
}

impl UiFont {
    pub(super) fn read(settings: &Settings) -> Self {
        let family = settings.get_value(Some("jde.ui.fontFamily"), &Default::default());
        let size = settings.get_value(Some("jde.ui.fontSize"), &Default::default());
        Self::new(family.as_ref().and_then(|v| v.as_str()), size.as_ref().and_then(|v| v.as_f64()))
    }

    fn new(family: Option<&str>, size: Option<f64>) -> Self {
        let family = family
            .and_then(|name| name.split(',').next())
            .map(|name| name.trim().trim_matches(['\'', '"']).trim())
            .filter(|name| !name.is_empty() && !name.chars().any(char::is_control))
            .map(|name| SharedString::from(name.to_owned()));
        let size = size.filter(|value| value.is_finite()).map_or(DEFAULT_SIZE, |value| (value as f32).round().clamp(MIN_SIZE, MAX_SIZE));
        Self { family, scale: size / DEFAULT_SIZE }
    }

    pub(super) fn apply(&self, window: &mut Window) {
        window.set_text_font_override(CHROME, self.family.clone(), self.scale);
    }
}
