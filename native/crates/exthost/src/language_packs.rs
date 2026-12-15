//! Language packs (platform/languagePacks/node/languagePacks.ts) and the display language the window starts with
//! (base/node/nls.ts `resolveNLSConfiguration`). `languagepacks.json` in the user data folder maps each language
//! to the installed extensions contributing `localizations` and their translation files by id.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use md5::Digest;
use serde_json::{Map, Value, json};

use crate::scan::ScannedExtension;

/// `INLSConfiguration` fields the port reads: the language the window shows and its translation files by id.
#[derive(Clone, Debug, PartialEq)]
pub struct Nls {
    pub user_locale: String,
    /// `resolvedLanguage`: the language pack's language, else "en".
    pub language: String,
    /// The language pack's `translations` (id to file path); empty for "en".
    pub translations: Map<String, Value>,
}

impl Nls {
    pub fn english(user_locale: &str) -> Nls {
        Nls { user_locale: user_locale.into(), language: "en".into(), translations: Map::new() }
    }
}

static NLS: OnceLock<Nls> = OnceLock::new();
// Only accessed for Russian. Extension hosts request the same bundle as the manifest scanner.
static RUSSIAN: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../../i18n/ru/extensions.json")).expect("bundled Russian translations"));

fn russian_extension(id: &str) -> Option<&'static Value> {
    RUSSIAN.get(id.to_ascii_lowercase())
}

/// Set once at startup: the display language changes only with a restart, as upstream.
pub fn set_nls(nls: Nls) {
    let _ = NLS.set(nls);
}

/// `MainThreadLocalization`: `$fetchBuiltInBundleUri` answers the translation file's URI or undefined,
/// `$fetchBundleContents` the file's text, rejecting as `fileService.readFile` does when it cannot be read.
pub fn serve_localization(method: &str, args: &[Value]) -> Result<Value, Value> {
    match method {
        "$fetchBuiltInBundleUri" => {
            let (Some(id), Some(language)) = (args.first().and_then(Value::as_str), args.get(1).and_then(Value::as_str)) else { return Ok(Value::Null) };
            if language == "ru" && russian_extension(id).is_some_and(|contents| contents["bundle"].is_object()) {
                return Ok(json!({ "scheme": "jde-l10n", "path": format!("/{id}") }));
            }
            Ok(Value::Null)
        }
        "$fetchBundleContents" => {
            if let Some(uri) = args.first().filter(|uri| uri["scheme"] == "jde-l10n") {
                let contents = uri["path"].as_str().and_then(|path| path.strip_prefix('/')).and_then(russian_extension)
                    .ok_or_else(|| crate::main_thread::serialized_error("Unknown built-in translation bundle"))?;
                return Ok(Value::String(json!({ "contents": contents }).to_string()));
            }
            let path = args.first().map(config::uri::json_fs_path).unwrap_or_default();
            std::fs::read_to_string(&path).map(Value::String).map_err(|error| crate::main_thread::serialized_error(&format!("Unable to read file '{path}' ({error})")))
        }
        _ => Ok(Value::Null),
    }
}

/// `platform.language` and the NLS configuration of this process.
pub fn nls() -> &'static Nls {
    NLS.get_or_init(|| Nls::english("en"))
}

/// `LanguagePacksCache.languagePacksFilePath`.
pub fn language_packs_file(user_data: &Path) -> PathBuf {
    user_data.join("languagepacks.json")
}

/// The cached language packs, `{}` when the file is missing or broken (`withLanguagePacks`).
pub fn read_language_packs(user_data: &Path) -> Map<String, Value> {
    let text = std::fs::read_to_string(language_packs_file(user_data)).unwrap_or_default();
    serde_json::from_str::<Map<String, Value>>(&text).unwrap_or_default()
}

/// `LanguagePacksCache.update`: the packs rebuilt from the installed extensions, written back.
pub fn update_language_packs(user_data: &Path, installed: &[ScannedExtension]) -> anyhow::Result<Map<String, Value>> {
    let packs = language_packs_from(installed);
    std::fs::write(language_packs_file(user_data), serde_json::to_string(&packs)?)?;
    Ok(packs)
}

/// Whether installing or uninstalling `extension` changes the language packs (`postInstallExtension`, `postUninstallExtension`).
pub fn contributes_localizations(extension: &ScannedExtension) -> bool {
    extension.description["contributes"]["localizations"].as_array().is_some_and(|localizations| !localizations.is_empty())
}

/// `createLanguagePacksFromExtensions`.
pub fn language_packs_from(installed: &[ScannedExtension]) -> Map<String, Value> {
    let mut packs = Map::new();
    for extension in installed.iter().filter(|extension| contributes_localizations(extension)) {
        let manifest = &extension.description;
        let identifier = json!({ "id": extension.id, "uuid": manifest["uuid"].as_str().or(manifest["__metadata"]["id"].as_str()) });
        let version = manifest["version"].clone();
        for localization in manifest["contributes"]["localizations"].as_array().into_iter().flatten().filter(|localization| is_valid_localization(localization)) {
            let language = localization["languageId"].as_str().expect("validated");
            let pack = packs.entry(language).or_insert_with(|| {
                let label = localization["localizedLanguageName"].as_str().or(localization["languageName"].as_str());
                json!({ "hash": "", "extensions": [], "translations": {}, "label": label })
            });
            let extensions = pack["extensions"].as_array_mut().expect("created with an array");
            match extensions.iter_mut().find(|entry| entry["extensionIdentifier"]["id"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(&extension.id))) {
                Some(entry) => entry["version"] = version.clone(),
                None => extensions.push(json!({ "extensionIdentifier": identifier, "version": version })),
            }
            for translation in localization["translations"].as_array().into_iter().flatten() {
                let path = extension.location.join(translation["path"].as_str().expect("validated"));
                pack["translations"][translation["id"].as_str().expect("validated")] = json!(path.to_string_lossy());
            }
        }
    }
    for pack in packs.values_mut() {
        let mut md5 = md5::Md5::new();
        for extension in pack["extensions"].as_array().into_iter().flatten() {
            let identifier = &extension["extensionIdentifier"];
            md5.update(identifier["uuid"].as_str().or(identifier["id"].as_str()).unwrap_or_default());
            md5.update(extension["version"].as_str().unwrap_or_default());
        }
        pack["hash"] = json!(md5.finalize().iter().map(|byte| format!("{byte:02x}")).collect::<String>());
    }
    packs
}

fn is_valid_localization(localization: &Value) -> bool {
    let translations = localization["translations"].as_array();
    localization["languageId"].is_string()
        && translations.is_some_and(|translations| !translations.is_empty() && translations.iter().all(|translation| translation["id"].is_string() && translation["path"].is_string()))
        && (localization["languageName"].is_null() || localization["languageName"].is_string())
        && (localization["localizedLanguageName"].is_null() || localization["localizedLanguageName"].is_string())
}

/// JDE supports two display languages independently of installed language packs. Keep
/// the original locale for callers that need regional preferences.
pub fn display_language(locale: &str) -> &'static str {
    match locale.trim().split(['-', '_', '.', '@']).next() {
        Some(tag) if tag.eq_ignore_ascii_case("ru") => "ru",
        _ => "en",
    }
}

pub fn resolve_nls(user_locale: &str) -> Nls {
    Nls { user_locale: user_locale.into(), language: display_language(user_locale).into(), translations: Map::new() }
}

/// A few bundled manifests ship literal labels instead of %key% references. Scope
/// substitutions to display properties of those manifests. Do not rewrite command IDs,
/// configuration values, examples or names contributed by installed extensions.
pub(crate) fn localize_builtin_labels(id: &str, manifest: &mut Value) {
    fn visit(value: &mut Value, literals: &Map<String, Value>) {
        match value {
            Value::Object(object) => {
                for (field, child) in object {
                    if matches!(field.as_str(), "category" | "description" | "displayName" | "markdownDescription" | "title" | "shortTitle")
                        && let Some(label) = child.as_str().and_then(|label| literals.get(label))
                    {
                        *child = label.clone();
                    } else if !matches!(field.as_str(), "default" | "examples" | "configurationDefaults") {
                        visit(child, literals);
                    }
                }
            }
            Value::Array(values) => values.iter_mut().for_each(|item| visit(item, literals)),
            _ => {}
        }
    }

    if let Some(literals) = russian_extension(id).and_then(|contents| contents["literals"].as_object()) {
        visit(manifest, literals);
    }
}

/// `getLocalizedMessages`: the messages `%key%` placeholders take, the defaults of package.nls.json overlaid with
/// the language pack's `contents.package` for this id, else with `package.nls.<locale>.json` (trying shorter locales).
pub fn localized_messages(folder: &Path, id: &str, nls: &Nls, is_builtin: bool) -> Option<Map<String, Value>> {
    let read = |path: &Path| std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok());
    let defaults_path = folder.join("package.nls.json");
    if is_builtin && nls.language == "ru"
        && let Some(package) = russian_extension(id).and_then(|contents| contents["package"].as_object())
    {
        let mut messages = read(&defaults_path).unwrap_or_default();
        messages.extend(package.clone());
        return Some(messages);
    }
    let translation = nls.translations.get(id).and_then(Value::as_str);
    if let Some(translation) = translation {
        let mut messages = read(&defaults_path).unwrap_or_default();
        let bundle = read(Path::new(translation)).unwrap_or_default();
        if let Some(package) = bundle.get("contents").and_then(|contents| contents.get("package")).and_then(Value::as_object) {
            messages.extend(package.clone());
        }
        return Some(messages);
    }
    let mut messages = read(&defaults_path)?;
    let mut locale = nls.language.as_str();
    loop {
        if let Some(localized) = read(&folder.join(format!("package.nls.{locale}.json"))) {
            messages.extend(localized);
            break;
        }
        let Some(index) = locale.rfind('-') else { break };
        locale = &locale[..index];
    }
    Some(messages)
}

#[cfg(test)]
mod tests;
