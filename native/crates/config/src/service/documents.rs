//! The settings editor writes one field at a time. Never combine a recovered
//! prefix of a broken JSONC document with the last accepted configuration.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::{Settings, missing_file};
use crate::json::parse_unique_object;
use crate::model::is_override_key;

#[derive(Default)]
pub(super) struct Documents {
    valid: HashMap<PathBuf, String>,
    errors: HashMap<PathBuf, String>,
    pending: HashMap<PathBuf, [String; 2]>,
}

impl Documents {
    pub(super) fn has_error(&self, path: &Path) -> bool {
        self.errors.contains_key(path)
    }

    pub(super) fn retain(&mut self, watched: &[PathBuf]) {
        self.valid.retain(|p, _| watched.contains(p));
        self.errors.retain(|p, _| watched.contains(p));
        self.pending.retain(|p, _| watched.contains(p));
    }
}

impl Settings {
    /// Return each newly rejected document once, even when several watchers
    /// report the same save. A successful parse resets its suppression.
    pub fn take_document_errors(&mut self) -> Vec<String> {
        let language = usize::from(self.russian_messages);
        self.documents.get_mut().pending.drain().map(|(path, messages)| format!("{} — {}", path.display(), messages[language])).collect()
    }

    pub(super) fn document_content(&self, path: &Path) -> String {
        match std::fs::read_to_string(path) {
            Ok(content) => self.accept_content(path, content),
            Err(error) if missing_file(path, &error) => self.accept_content(path, "{}".into()),
            Err(error) => self.reject_document(path, [format!("Unable to read settings. {error}"), format!("Не удалось прочитать параметры. {error}")]),
        }
    }

    pub(super) fn accept_content(&self, path: &Path, content: String) -> String {
        let workspace = self.workspace_file() == Some(path);
        if !content.is_empty()
            && content != "{}"
            && let Err(english) = self.validate_in_language(&content, workspace, false)
        {
            // The UI locale may only become known after the profile was loaded.
            let russian = self.validate_in_language(&content, workspace, true).err().unwrap_or_else(|| english.clone());
            return self.reject_document(path, [english, russian]);
        }
        let mut documents = self.documents.borrow_mut();
        documents.errors.remove(path);
        documents.pending.remove(path);
        if content.is_empty() || content == "{}" {
            documents.valid.remove(path);
            "{}".into()
        } else {
            documents.valid.insert(path.to_owned(), content.clone());
            content
        }
    }

    fn reject_document(&self, path: &Path, messages: [String; 2]) -> String {
        let mut documents = self.documents.borrow_mut();
        if documents.errors.get(path) != Some(&messages[0]) {
            documents.errors.insert(path.to_owned(), messages[0].clone());
            documents.pending.insert(path.to_owned(), messages);
        }
        // An extension may have registered a schema for an unknown key since
        // the previous parse. Do not recover a snapshot which now fails it.
        documents.valid.get(path).filter(|text| self.validate_document(text, self.workspace_file() == Some(path)).is_ok()).cloned().unwrap_or_else(|| "{}".to_owned())
    }

    pub(super) fn validate_document(&self, content: &str, workspace_file: bool) -> Result<(), String> {
        self.validate_in_language(content, workspace_file, self.russian_messages)
    }

    fn validate_in_language(&self, content: &str, workspace_file: bool, ru: bool) -> Result<(), String> {
        let object_error = || {
            if ru { "В параметрах ожидается объект JSONC." } else { "Expected a JSONC settings object." }
        };
        let raw = parse_unique_object(content).map_err(|key| match (ru, key) {
            (true, Some(key)) => format!("Ключ «{key}» повторяется. Параметры не применены."),
            (false, Some(key)) => format!("Duplicate key '{key}'. Settings were not applied."),
            (true, None) => "Ошибка в JSONC. Параметры не применены.".into(),
            (false, None) => "Invalid JSONC. Settings were not applied.".into(),
        })?;
        let settings = if workspace_file {
            let Some(section) = raw.get("settings") else {
                return Ok(());
            };
            section.as_object().ok_or_else(object_error)?
        } else {
            &raw
        };
        let check = |fields: &Map<String, Value>| -> Result<(), String> {
            for (key, value) in fields {
                let Some(property) = self.registry.property(key) else {
                    continue;
                };
                // A profile must be readable before configuration_migration.rs
                // can convert old controls. The terminal still consumes both
                // booleans directly (terminal.rs check_paste).
                if property.source.is_none() && value.is_boolean() && accepts_legacy_boolean(key) {
                    continue;
                }
                if let Some(reason) = constraint_error(&property.schema, value, ru) {
                    return Err(format!("{key} — {reason}"));
                }
            }
            Ok(())
        };
        check(settings)?;
        for (key, value) in settings {
            if is_override_key(key) {
                let block = value.as_object().ok_or_else(|| format!("{key} — {}", object_error()))?;
                check(block).map_err(|error| format!("{key} {error}"))?;
            }
        }
        Ok(())
    }
}

fn accepts_legacy_boolean(key: &str) -> bool {
    matches!(
        key,
        "terminal.integrated.enableMultiLinePasteWarning"
            | "workbench.editor.doubleClickTabToToggleEditorGroupSizes"
            | "workbench.editor.showTabs"
            | "debug.autoExpandLazyVariables"
            | "extensions.autoUpdate"
            | "editor.wordWrap"
            | "editor.lineNumbers"
            | "editor.renderWhitespace"
            | "editor.renderLineHighlight"
            | "editor.acceptSuggestionOnEnter"
            | "editor.tabCompletion"
            | "editor.autoIndent"
            | "editor.matchBrackets"
            | "editor.renderFinalNewline"
            | "editor.cursorSmoothCaretAnimation"
            | "editor.occurrencesHighlight"
            | "editor.wordBasedSuggestions"
            | "editor.defaultColorDecorators"
            | "editor.minimap.autohide"
            | "editor.autoClosingBrackets"
            | "editor.lightbulb.enabled"
            | "editor.hover.enabled"
    )
}

/// Non-coercing scalar checks for raw JSON values. Keep the same bounds and
/// error literals as the settings controls. Unknown settings stay untouched.
pub fn constraint_error(schema: &Value, value: &Value, ru: bool) -> Option<String> {
    let kind = schema["type"].as_str()?;
    match kind {
        "number" | "integer" => {
            let Some(number) = value.as_f64() else {
                return Some(if ru { "Значение должно быть числом." } else { "Value must be a number." }.into());
            };
            if let Some(min) = schema["minimum"].as_f64()
                && number < min
            {
                return Some(if ru {
                    format!("Значение должно быть не меньше {min}.")
                } else {
                    format!("Value must be greater than or equal to {min}.")
                });
            }
            if let Some(max) = schema["maximum"].as_f64()
                && number > max
            {
                return Some(if ru { format!("Значение не должно превышать {max}.") } else { format!("Value must be less than or equal to {max}.") });
            }
            if kind == "integer" && number.fract() != 0. {
                return Some(if ru { "Значение должно быть целым числом." } else { "Value must be an integer." }.into());
            }
        }
        "string" => {
            let Some(text) = value.as_str() else {
                return Some(if ru { "Ожидается строка." } else { "Incorrect type. Expected \"string\"." }.into());
            };
            if let Some(pattern) = schema["pattern"].as_str()
                && let Ok(regex) = regex::Regex::new(pattern)
                && !regex.is_match(text)
            {
                if let Some(message) = schema["patternErrorMessage"].as_str() {
                    if ru && message.starts_with("Default path for file dialogs must") {
                        return Some("Путь по умолчанию для файловых диалогов должен быть абсолютным.".to_owned());
                    }
                    return Some(message.to_owned());
                }
                return Some(if ru {
                    format!("Значение должно соответствовать выражению `{pattern}`.")
                } else {
                    format!("Value must match regex `{pattern}`.")
                });
            }
        }
        "boolean" if !value.is_boolean() => {
            return Some(if ru { "Ожидается логическое значение." } else { "Incorrect type. Expected \"boolean\"." }.into());
        }
        _ => {}
    }
    None
}
