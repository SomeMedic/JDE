//! Strict schema for data leaving the offline shell. This is a persistence
//! check on canonical browser URLs. The native host enforces navigation policy.
use jde_module_sdk::{Value, json};
use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};

const INVALID: &str = "invalid_data";
const BAD_URL: &str = "invalid_url";
const LIMIT: &str = "limit_exceeded";
const MAX_SNAPSHOT: usize = 155 * 1024;
const MAX_INPUT: usize = 170 * 1024;
type Result<T> = std::result::Result<T, String>;

pub(super) fn initial() -> Value {
    json!({
        "tabs":[{"id":"t1","title":"","url":""}],"active":"t1",
        "bookmarks":[], "servers":[], "history":[],
        "settings":{"home":"","search":"google","restore":true,"history":true,"zoom":100}
    })
}

fn fields(value: &Value, allowed: &[&str]) -> Result<()> {
    let object = value.as_object().ok_or(INVALID)?;
    if object.len() != allowed.len() || allowed.iter().any(|k| !object.contains_key(*k)) {
        return Err(INVALID.into());
    }
    Ok(())
}

fn text(value: &Value, limit: usize) -> Result<&str> {
    let s = value.as_str().ok_or(INVALID)?;
    if s.len() > limit || s.chars().any(char::is_control) {
        return Err(INVALID.into());
    }
    Ok(s)
}

fn array(value: &Value, limit: usize) -> Result<&[Value]> {
    let a = value.as_array().ok_or(INVALID)?;
    if a.len() > limit {
        return Err(LIMIT.into());
    }
    Ok(a)
}

fn web_url(value: &Value, allow_blank: bool, local: bool) -> Result<()> {
    let s = text(value, 4096)?;
    if allow_blank && s.is_empty() {
        return Ok(());
    }
    if s.contains('\\') || s.chars().any(char::is_whitespace) {
        return Err(BAD_URL.into());
    }
    let rest = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .ok_or(BAD_URL)?;
    let authority = rest.split(['/', '?', '#']).next().ok_or(BAD_URL)?;
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (address, suffix) = v6.split_once(']').ok_or(BAD_URL)?;
        let ip = address.parse::<Ipv6Addr>().map_err(|_| BAD_URL)?;
        if local && !ip.is_loopback() {
            return Err(BAD_URL.into());
        }
        let port = if suffix.is_empty() {
            None
        } else {
            Some(suffix.strip_prefix(':').ok_or(BAD_URL)?)
        };
        (address, port)
    } else {
        let (h, p) = authority
            .split_once(':')
            .map_or((authority, None), |(h, p)| (h, Some(p)));
        if !h
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            || (local
                && h != "localhost"
                && !h.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback()))
        {
            return Err(BAD_URL.into());
        }
        (h, p)
    };
    if host.is_empty()
        || port.is_some_and(|p| !p.bytes().all(|b| b.is_ascii_digit()) || p.parse::<u16>().is_err())
    {
        return Err(BAD_URL.into());
    }
    Ok(())
}

pub(super) fn checked(mut value: Value) -> Result<Value> {
    let mut size = value.to_string().len();
    if size > MAX_INPUT {
        return Err(LIMIT.into());
    }
    fields(
        &value,
        &[
            "tabs",
            "active",
            "bookmarks",
            "servers",
            "history",
            "settings",
        ],
    )?;
    let settings = &value["settings"];
    fields(settings, &["home", "search", "restore", "history", "zoom"])?;
    web_url(&settings["home"], true, false)?;
    if !matches!(
        settings["search"].as_str(),
        Some("google" | "duckduckgo" | "bing" | "yandex")
    ) || !settings["zoom"]
        .as_u64()
        .is_some_and(|z| (25..=500).contains(&z))
        || !settings["restore"].is_boolean()
        || !settings["history"].is_boolean()
    {
        return Err(INVALID.into());
    }
    let mut ids = HashSet::new();
    for tab in array(&value["tabs"], 16)? {
        fields(tab, &["id", "title", "url"])?;
        let id = text(&tab["id"], 64)?;
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || !ids.insert(id)
        {
            return Err(INVALID.into());
        }
        text(&tab["title"], 160)?;
        web_url(&tab["url"], true, false)?;
    }
    if !ids.contains(text(&value["active"], 64)?) {
        return Err(INVALID.into());
    }
    let mut references = HashSet::new();
    for bookmark in array(&value["bookmarks"], 300)? {
        if let Some(reference) = bookmark.get("ref") {
            fields(bookmark, &["url", "title", "ref"])?;
            let id = text(reference, 44)?;
            let mut parts = id.strip_prefix('b').ok_or(INVALID)?.split('-');
            if parts.clone().count() != 4
                || !parts.all(|n| n.bytes().all(|v| v.is_ascii_digit()) && n.parse::<u32>().is_ok())
                || !references.insert(id)
            {
                return Err(INVALID.into());
            }
        } else {
            fields(bookmark, &["url", "title"])?;
        }
        text(&bookmark["title"], 160)?;
        web_url(&bookmark["url"], false, false)?;
    }
    for server in array(&value["servers"], 32)? {
        fields(server, &["url", "name"])?;
        if text(&server["name"], 64)?.trim().is_empty() {
            return Err(INVALID.into());
        }
        web_url(&server["url"], false, true)?;
    }
    for entry in array(&value["history"], 500)? {
        fields(entry, &["title", "url", "at"])?;
        text(&entry["title"], 160)?;
        web_url(&entry["url"], false, false)?;
        if entry["at"]
            .as_u64()
            .is_none_or(|t| t > 8_640_000_000_000_000)
        {
            return Err(INVALID.into());
        }
    }
    if settings["history"] == false {
        value["history"] = json!([]);
        size = value.to_string().len();
    }
    // The history is newest first. Never silently drop a user's bookmark or tab.
    let history = value["history"].as_array_mut().ok_or(INVALID)?;
    while size > MAX_SNAPSHOT {
        let removed = history.pop().ok_or(LIMIT)?;
        size -= removed.to_string().len() + usize::from(!history.is_empty());
    }
    Ok(value)
}

// Avoid persisting common callback credentials even when the user asks to
// restore tabs. Explicit bookmark URLs undergo the same check as history.
fn clean_url(value: &mut Value) {
    let Some(url) = value.as_str() else { return };
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let Some((base, suffix)) = url.split_once(['?', '#']) else {
        return;
    };
    if suffix.split(['&', '?', '#', ';']).any(|part| {
        let Some((key, _)) = part.split_once('=') else {
            return false;
        };
        let key = key.to_ascii_lowercase();
        key.contains('%')
            || key.contains("token")
            || key.contains("password")
            || key.contains("secret")
            || key.contains("signature")
            || matches!(
                key.as_str(),
                "code"
                    | "state"
                    | "session"
                    | "sessionid"
                    | "sid"
                    | "jwt"
                    | "auth"
                    | "apikey"
                    | "api_key"
                    | "key"
                    | "sig"
                    | "pwd"
                    | "samlresponse"
            )
    }) {
        *value = Value::String(base.to_owned());
    }
}

pub(super) fn snapshot(live: &Value) -> Value {
    let mut out = live.clone();
    if out["settings"]["restore"] == false {
        let mut blank = initial();
        out["tabs"] = blank["tabs"].take();
        out["active"] = blank["active"].take();
    }
    for group in ["tabs", "history", "bookmarks", "servers"] {
        if let Some(items) = out[group].as_array_mut() {
            for item in items {
                // A page with no title can use its URL as the visible label.
                // Apply the same treatment to that fallback on disk.
                for label in ["title", "name"] {
                    if let Some(text) = item.get_mut(label) {
                        clean_url(text);
                    }
                }
                clean_url(&mut item["url"]);
            }
        }
    }
    clean_url(&mut out["settings"]["home"]);
    out
}

#[cfg(test)]
mod tests;
