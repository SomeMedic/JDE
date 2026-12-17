//! JDE has two offline display languages. The preview can switch the native UI in place.
//! The build script compiles the Russian pack into sorted, immutable lookup tables.
//! Look up module#key first for contextual labels. Only known UI text should use tr/text.
//! User paths, identifiers, contributed names and process output must pass through unchanged.

use std::borrow::Cow;
use std::path::Path;

use config::json::{self, ParseOptions, Segment};
use config::json_edit::{FormattingOptions, apply_edits, set_property};
use serde_json::Value;

include!(concat!(env!("OUT_DIR"), "/ru.rs"));

#[cfg(test)]
mod index;
#[cfg(test)]
use index::{translations_from, unescape};

#[cfg(test)]
const INDEX: &str = include_str!(concat!(env!("OUT_DIR"), "/nls_index.tsv"));

// Keep the extension host's startup language immutable. All native windows share the override,
// while parallel GPUI tests use their own pack. The flag publishes no other data.
#[cfg(all(feature = "jde-preview", not(test)))]
static UI_RUSSIAN: std::sync::OnceLock<std::sync::atomic::AtomicBool> = std::sync::OnceLock::new();

#[cfg(feature = "jde-preview")]
pub fn set_ui_russian(russian: bool) {
    #[cfg(test)]
    test_pack::RUSSIAN.set(Some(russian));
    #[cfg(not(test))]
    UI_RUSSIAN.get_or_init(|| std::sync::atomic::AtomicBool::new(russian)).store(russian, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_russian() -> bool {
    #[cfg(test)]
    if let Some(russian) = test_pack::RUSSIAN.get() {
        return russian;
    }
    #[cfg(all(feature = "jde-preview", not(test)))]
    if let Some(russian) = UI_RUSSIAN.get() {
        return russian.load(std::sync::atomic::Ordering::Relaxed);
    }
    exthost::language_packs::nls().language == "ru"
}

pub fn system_language() -> &'static str {
    static SYSTEM: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    SYSTEM.get_or_init(|| exthost::language_packs::display_language(&os_locale()))
}

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table.binary_search_by(|(name, _)| name.cmp(&key)).ok().map(|index| table[index].1)
}

/// Only an explicit key can localize identifiers that double as an option label.
pub fn keyed_message(key: &str) -> Option<&'static str> {
    if is_russian() { lookup(KEYS, key) } else { None }
}

/// Native UI literals. A borrowed result avoids allocations on the render path.
pub fn tr(english: &'static str) -> &'static str {
    if is_russian() { lookup(MESSAGES, english).unwrap_or(english) } else { english }
}

pub fn text(english: &str) -> Cow<'_, str> {
    Cow::Borrowed(if is_russian() { lookup(MESSAGES, english).unwrap_or(english) } else { english })
}

/// Substitute indexed parameters in a single pass so literal braces in a filename or
/// a user-entered search term are never interpreted as additional arguments.
pub fn format(english: &'static str, args: &[&str]) -> String {
    let template = tr(english);
    let mut result = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        result.push_str(before);
        if let Some((number, tail)) = after.split_once('}')
            && let Ok(index) = number.parse::<usize>()
            && let Some(value) = args.get(index)
        {
            result.push_str(value);
            rest = tail;
        } else {
            result.push('{');
            rest = after;
        }
    }
    result.push_str(rest);
    result
}

/// `localize` of the call `key` (`module#key`) names: the pack's text for it, else `english`; with no key, the
/// English message's text.
pub fn localize_key<'a>(key: Option<&str>, english: &'a str) -> Cow<'a, str> {
    #[cfg(test)]
    if let (Some(key), Some(contents)) = (key, test_pack::CONTENTS.with_borrow(Clone::clone)) {
        return Cow::Owned(keyed(&contents, key, english).into_owned());
    }
    if is_russian() && let Some(value) = key.and_then(|key| lookup(KEYS, key)) {
        return Cow::Borrowed(value);
    }
    text(english)
}

/// `localize` of a menu bar item or a view title: the reference's key for `english` in `scope` (a menu bar menu, view
/// or view container id; port/tools/ref-commands `nlsKeys`), else `english`: a title the reference has no call for,
/// such as a folder's name or an extension's view, stays as it is.
pub fn localize_in<'a>(scope: &str, english: &'a str) -> Cow<'a, str> {
    #[cfg(test)]
    if let Some(contents) = test_pack::CONTENTS.with_borrow(Clone::clone) {
        return Cow::Owned(scoped(&contents, scope, english).into_owned());
    }
    if is_russian()
        && let Some(key) = crate::command_palette::REFERENCE["nlsKeys"][scope][english].as_str()
    {
        return localize_key(Some(key), english);
    }
    Cow::Borrowed(english)
}

#[cfg(test)]
fn scoped<'a>(contents: &Value, scope: &str, english: &'a str) -> Cow<'a, str> {
    match crate::command_palette::REFERENCE["nlsKeys"][scope][english].as_str() {
        Some(key) => keyed(contents, key, english),
        None => Cow::Borrowed(english),
    }
}

#[cfg(test)]
fn keyed<'a>(contents: &Value, key: &str, english: &'a str) -> Cow<'a, str> {
    let (module, key) = key.split_once('#').expect("a module#key");
    match contents[module][key].as_str().filter(|translated| !translated.is_empty()) {
        Some(translated) => Cow::Owned(translated.to_owned()),
        None => Cow::Borrowed(english),
    }
}

/// `getUserDefinedLocale` then `app.getLocale()`: `--locale`, argv.json `locale`, else the OS's first preferred
/// language, lowercased; Chinese becomes zh-cn or zh-tw (`processZhLocale`).
pub fn user_locale(locale_flag: Option<&str>, argv_file: &Path) -> String {
    let argv_locale = || {
        let content = std::fs::read_to_string(argv_file).ok()?;
        let argv = json::parse(&content, &mut Vec::new(), ParseOptions::default())?;
        argv["locale"].as_str().map(str::to_owned)
    };
    match locale_flag.map(str::to_owned).or_else(argv_locale) {
        Some(locale) => locale.to_lowercase(),
        None => process_zh_locale(&os_locale().to_lowercase()),
    }
}

#[cfg(target_os = "macos")]
fn os_locale() -> String {
    let languages = objc2_foundation::NSLocale::preferredLanguages();
    languages.firstObject().map_or_else(|| "en".to_owned(), |language| language.to_string())
}

/// Chromium's locale on Linux: the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is set, `C` and `POSIX` as en-US.
#[cfg(target_os = "linux")]
fn os_locale() -> String {
    let variable = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()));
    let locale = variable.as_deref().unwrap_or("C").split(['.', '@']).next().unwrap_or_default();
    match locale {
        "" | "C" | "POSIX" => "en-US".to_owned(),
        locale => locale.replace('_', "-"),
    }
}

/// Chromium's locale on Windows: the first of the user's preferred UI languages (`GetUserPreferredUILanguages`).
#[cfg(target_os = "windows")]
fn os_locale() -> String {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut length) = (0, 0);
    // SAFETY: a null buffer asks for the length, written to `length`.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut length) } == 0 {
        return "en-US".to_owned();
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: `buffer` holds the `length` units the first call asked for.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buffer.as_mut_ptr(), &mut length) } == 0 {
        return "en-US".to_owned();
    }
    let first = buffer.split(|&unit| unit == 0).next().unwrap_or_default();
    if first.is_empty() { "en-US".to_owned() } else { String::from_utf16_lossy(first) }
}

pub fn process_zh_locale(locale: &str) -> String {
    if !locale.starts_with("zh") {
        return locale.to_owned();
    }
    match locale.split('-').nth(1) {
        Some("hans" | "cn" | "sg" | "my") => "zh-cn".into(),
        _ => "zh-tw".into(),
    }
}

/// localeService.ts `writeLocaleValue`: argv.json `locale` set, or removed for `None`.
pub fn write_argv_locale(argv_file: &Path, locale: Option<&str>, options: impl FnOnce(&str) -> FormattingOptions) -> std::io::Result<()> {
    let original = match std::fs::read_to_string(argv_file) {
        Ok(content) => Some(content),
        Err(error) if !cfg!(feature = "jde-preview") || error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let content = original.as_deref().unwrap_or_default();
    #[cfg(feature = "jde-preview")]
    {
        let mut errors = Vec::new();
        let argv = json::parse(content, &mut errors, ParseOptions { allow_empty_content: true, ..Default::default() });
        if !errors.is_empty() || argv.is_some_and(|value| !value.is_object()) {
            let message = if is_russian() { "Проверьте синтаксис файла argv.json." } else { "Check the syntax of argv.json." };
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, message));
        }
    }
    let value = locale.map(Value::from);
    let edits = set_property(content, &[Segment::Key("locale".into())], value.as_ref(), &options(content));
    if let Some(folder) = argv_file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let updated = apply_edits(content, &edits);
    #[cfg(feature = "jde-preview")]
    {
        crate::workbench::localization::write_preview_argv(argv_file, original.as_deref(), &updated)
    }
    #[cfg(not(feature = "jde-preview"))]
    std::fs::write(argv_file, updated)
}

/// Simulated packs stay local to the current test thread. Production has two built-in languages.
#[cfg(test)]
pub mod test_pack {
    use std::cell::{Cell, RefCell};

    use serde_json::Value;

    thread_local! {
        pub(super) static RUSSIAN: Cell<Option<bool>> = const { Cell::new(None) };
        pub(super) static CONTENTS: RefCell<Option<Value>> = const { RefCell::new(None) };
    }

    /// Answers `localize_key` and `localize_in` from the pack's `contents` on this thread (gpui tests run on one)
    /// until the guard drops.
    pub fn set(contents: Value) -> impl Drop {
        CONTENTS.set(Some(contents));
        Reset
    }

    pub fn russian() -> impl Drop {
        let previous = RUSSIAN.replace(Some(true));
        ResetRussian(previous)
    }

    struct ResetRussian(Option<bool>);

    impl Drop for ResetRussian {
        fn drop(&mut self) {
            RUSSIAN.set(self.0);
        }
    }

    struct Reset;

    impl Drop for Reset {
        fn drop(&mut self) {
            CONTENTS.set(None);
        }
    }
}

#[cfg(test)]
mod tests;
