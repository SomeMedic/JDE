//! RFC 7616. A fresh nonce count and cnonce are used for each challenge.
use super::{Result, body, required};
use md5::{Digest as _, Md5};
use reqwest::{
    Request,
    header::{HeaderMap, WWW_AUTHENTICATE},
};
use serde_json::Value;
use sha2::{Digest as _, Sha256, Sha512_256};
use std::collections::BTreeMap;
use url::Position;

type Params = BTreeMap<String, String>;

// Split challenge fields, preserving commas and quoted-pairs in realm, qop and opaque.
fn parts(header: &str) -> impl Iterator<Item = &str> {
    let (mut quote, mut escape) = (false, false);
    header
        .split(move |c| {
            if escape {
                escape = false;
            } else if c == '\\' && quote {
                escape = true;
            } else if c == '"' {
                quote = !quote;
            } else if c == ',' && !quote {
                return true;
            }
            false
        })
        .map(str::trim)
}

fn unquote(raw: &str) -> Option<String> {
    if !raw.starts_with('"') {
        return (!raw.is_empty() && !raw.contains(['"', '\\', ' ', '\t'])).then(|| raw.into());
    }
    let mut value = String::new();
    let mut chars = raw.strip_prefix('"')?.strip_suffix('"')?.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => value.push(chars.next()?),
            '"' => return None,
            c => value.push(c),
        }
    }
    Some(value)
}

fn challenges(header: &str) -> Vec<Params> {
    let mut list = Vec::new();
    let mut current = None;
    for part in parts(header) {
        let split = part.find([' ', '\t', '=']).unwrap_or(part.len());
        let (first, rest) = part.split_at(split);
        let rest = rest.trim_start();
        let field = if rest.starts_with('=') {
            part
        } else {
            if let Some(params) = current.take() {
                list.push(params);
            }
            if first.eq_ignore_ascii_case("Digest") {
                current = Some(Params::new());
            }
            rest
        };
        if let Some(params) = &mut current {
            let item = field.split_once('=').and_then(|(name, v)| {
                let key = name.trim().to_ascii_lowercase();
                let value = unquote(v.trim())?;
                if key.is_empty()
                    || params.len() >= 32
                    || value.chars().any(char::is_control)
                    || params.insert(key, value).is_some()
                {
                    return None;
                }
                Some(())
            });
            if item.is_none() {
                current = None;
            }
        }
    }
    if let Some(params) = current {
        list.push(params);
    }
    list
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn algorithm(params: &Params) -> Option<(u8, String, &'static str)> {
    params.get("realm")?;
    params.get("nonce").filter(|s| !s.is_empty())?;
    let algorithm = params
        .get("algorithm")
        .map_or("MD5".into(), |s| s.to_ascii_uppercase());
    let strength = match algorithm.strip_suffix("-SESS").unwrap_or(&algorithm) {
        "MD5" => 1,
        "SHA-256" => 2,
        "SHA-512-256" => 3,
        _ => return None,
    };
    let qop = match params.get("qop") {
        None => "",
        Some(q) => {
            let supports = |v| q.split(',').any(|s| s.trim().eq_ignore_ascii_case(v));
            if supports("auth") {
                "auth"
            } else if supports("auth-int") {
                "auth-int"
            } else {
                return None;
            }
        }
    };
    Some((strength, algorithm, qop))
}

pub(super) fn answer(
    request: &Request,
    auth: &Value,
    headers: &HeaderMap,
    cnonce: &str,
) -> Result<Option<String>> {
    let mut length: usize = 0;
    let mut candidates = Vec::new();
    for field in headers.get_all(WWW_AUTHENTICATE) {
        length = length.saturating_add(field.len());
        if length > 64 * 1024 {
            return Err("Digest challenge exceeds 64 KiB".into());
        }
        if let Ok(value) = std::str::from_utf8(field.as_bytes()) {
            candidates.extend(challenges(value));
        }
    }
    let Some((params, (strength, algorithm, qop))) = candidates
        .into_iter()
        .filter_map(|params| algorithm(&params).map(|algo| (params, algo)))
        .max_by_key(|(_, (strength, ..))| *strength)
    else {
        return Ok(None);
    };
    let hash = |input: &[u8]| match strength {
        3 => hex::encode(Sha512_256::digest(input)),
        2 => hex::encode(Sha256::digest(input)),
        // Legacy servers default to MD5 when no algorithm is advertised.
        _ => hex::encode(Md5::digest(input)),
    };
    let user = required(auth, "username")?;
    let password = required(auth, "token")?;
    let realm = &params["realm"];
    let nonce = &params["nonce"];
    let uri = &request.url()[Position::BeforePath..Position::AfterQuery];
    let mut ha1 = hash(format!("{user}:{realm}:{password}").as_bytes());
    let session = algorithm.ends_with("-SESS");
    if session {
        ha1 = hash(format!("{ha1}:{nonce}:{cnonce}").as_bytes());
    }
    let mut a2 = format!("{}:{uri}", request.method());
    if qop == "auth-int" {
        a2.push(':');
        a2.push_str(&hash(body(request)?));
    }
    let ha2 = hash(a2.as_bytes());
    let response = if qop.is_empty() {
        hash(format!("{ha1}:{nonce}:{ha2}").as_bytes())
    } else {
        hash(format!("{ha1}:{nonce}:00000001:{cnonce}:{qop}:{ha2}").as_bytes())
    };
    let userhash = params
        .get("userhash")
        .is_some_and(|s| s.eq_ignore_ascii_case("true"));
    let name = if userhash {
        hash(format!("{user}:{realm}").as_bytes())
    } else {
        user.to_owned()
    };
    let mut header = format!(
        "Digest username={}, realm={}, nonce={}, uri={}, algorithm={}, response=\"{response}\"",
        quoted(&name),
        quoted(realm),
        quoted(nonce),
        quoted(uri),
        algorithm.replace("-SESS", "-sess")
    );
    if userhash {
        header.push_str(", userhash=true");
    }
    if let Some(opaque) = params.get("opaque") {
        header.push_str(&format!(", opaque={}", quoted(opaque)));
    }
    if !qop.is_empty() {
        header.push_str(&format!(", qop={qop}, nc=00000001"));
    }
    if session || !qop.is_empty() {
        header.push_str(&format!(", cnonce={}", quoted(cnonce)));
    }
    Ok(Some(header))
}
