//! The UI font belongs to the window. Keep editor and terminal metrics independent.
use config::service::Settings;
use gpui::{SharedString, Window};
use serde_json::Value;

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

    /// Embedded views use the same normalized UI font without changing code or terminal metrics.
    pub(super) fn webview_styles(&self, mut data: Value) -> Value {
        let family = self.family.as_deref().unwrap_or("JDE Halo Sans").replace('\\', "\\\\").replace('"', "\\\"");
        data["styles"]["vscode-font-family"] = format!("\"{family}\", -apple-system, BlinkMacSystemFont, sans-serif").into();
        data["styles"]["vscode-font-size"] = format!("{}px", (DEFAULT_SIZE * self.scale).round()).into();
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_fonts_share_native_size_bounds_and_keep_editor_metrics() {
        for (size, expected) in [(None, 14), (Some(8.), 12), (Some(99.), 18), (Some(15.6), 16), (Some(f64::NAN), 14)] {
            let styles = UiFont::new(None, size).webview_styles(serde_json::json!({"styles": {"vscode-editor-font-size": "17px", "vscode-editor-font-family": "Code Font"}}));
            assert_eq!(styles["styles"]["vscode-font-family"], "\"JDE Halo Sans\", -apple-system, BlinkMacSystemFont, sans-serif");
            assert_eq!(styles["styles"]["vscode-font-size"], format!("{expected}px"));
            assert_eq!(styles["styles"]["vscode-editor-font-size"], "17px");
            assert_eq!(styles["styles"]["vscode-editor-font-family"], "Code Font");
        }
    }

    #[test]
    fn webview_fonts_quote_the_selected_native_family_and_reject_controls() {
        let styles = UiFont::new(Some(r#""Studio \ "Lab" Sans", monospace"#), None).webview_styles(serde_json::json!({"styles": {}}));
        assert_eq!(styles["styles"]["vscode-font-family"], r#""Studio \\ \"Lab\" Sans", -apple-system, BlinkMacSystemFont, sans-serif"#);
        let styles = UiFont::new(Some("Bad\nFont"), None).webview_styles(serde_json::json!({"styles": {}}));
        assert_eq!(styles["styles"]["vscode-font-family"], "\"JDE Halo Sans\", -apple-system, BlinkMacSystemFont, sans-serif");
    }
}
