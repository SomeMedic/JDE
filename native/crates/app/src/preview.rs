//! Process-local resources of the isolated JDE Preview build.

use std::borrow::Cow;
use std::path::Path;
use std::thread::JoinHandle;

pub const PROFILE: &str = ".jde-preview-14";

type FontLoad = JoinHandle<std::io::Result<Vec<Cow<'static, [u8]>>>>;

/// Read the packaged faces alongside extension discovery. No system font installation or frame-time I/O.
pub fn load_fonts(root: &Path) -> std::io::Result<FontLoad> {
    let directory = root.join("extensions/jde-design/fonts");
    std::thread::Builder::new().name("halo-fonts".into()).spawn(move || {
        let mut fonts = Vec::with_capacity(24);
        for family in ["Sans", "Mono", "Display"] {
            for face in ["Regular", "Italic", "Medium", "MediumItalic", "SemiBold", "SemiBoldItalic", "Bold", "BoldItalic"] {
                fonts.push(Cow::Owned(std::fs::read(directory.join(format!("JDEHalo{family}-{face}.ttf")))?));
            }
        }
        Ok(fonts)
    })
}

pub fn register_fonts(fonts: FontLoad, cx: &gpui::App) {
    let result = fonts.join().map_err(|_| anyhow::anyhow!("font loader stopped")).and_then(|faces| cx.text_system().add_fonts(faces?));
    if let Err(error) = result {
        eprintln!("JDE Halo unavailable, using system fallback: {error:#}");
    }
}

#[test]
fn preview_does_not_open_the_installed_profile() {
    let data = super::default_user_data().unwrap();
    assert_eq!(data, super::home_dir().unwrap().join(".jde-preview-14"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-13"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-12"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-11"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-10"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-09"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-08"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-06"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-03"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview-02"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde"));
    assert_ne!(data, super::home_dir().unwrap().join(".jde-preview"));
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entrance {
    #[default]
    Normal,
    First,
    Restore,
}

/// Shared between profiles and windows, but never carried by a project's configuration.
/// An addressed launch also consumes the introduction. Existing installations with
/// recent history go directly to their project list after an update.
pub(crate) fn first_run(shared: &mut storage::Storage) -> bool {
    const KEY: &str = "jde.launch.seen";
    if shared.get(KEY).is_some() {
        return false;
    }
    let fresh = shared.get(crate::recently_opened::STORAGE_KEY).is_none();
    shared.set(KEY, "true".into());
    fresh
}

#[test]
fn launch_once_across_windows_and_upgrade() {
    let mut store = storage::Storage::in_memory();
    assert!(first_run(&mut store));
    assert!(!first_run(&mut store));
    let mut previous = storage::Storage::in_memory();
    previous.set(crate::recently_opened::STORAGE_KEY, r#"{"entries":[]}"#.into());
    assert!(!first_run(&mut previous));
    assert!(!first_run(&mut previous));
}
