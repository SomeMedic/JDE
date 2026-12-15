use std::collections::BTreeMap;

use serde_json::Value;

/// English message to translation; the first module translating a message wins.
// shortcut: a message two modules translate differently gets the first module's text; surfaces whose strings carry
// the reference's key use `localize_key` or `localize_in`.
pub fn translations_from(index: &str, contents: &Value) -> BTreeMap<String, String> {
    let mut translations = BTreeMap::new();
    for line in index.lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(module), Some(key), Some(message)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let Some(translated) = contents[module][key].as_str().filter(|translated| !translated.is_empty()) else { continue };
        translations.entry(unescape(message)).or_insert_with(|| translated.to_owned());
    }
    translations
}

/// A TypeScript string literal's body as text.
pub fn unescape(literal: &str) -> String {
    let mut text = String::with_capacity(literal.len());
    let mut chars = literal.chars();
    while let Some(char) = chars.next() {
        if char != '\\' {
            text.push(char);
            continue;
        }
        match chars.next() {
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                text.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
            }
            Some(other) => text.push(other),
            None => {}
        }
    }
    text
}
