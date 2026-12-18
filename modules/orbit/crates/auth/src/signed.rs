//! Credentials are applied only after the method, URL, headers and body are final.
//! The HTTP transport disables redirects and automatic retries for this path.
mod digest;
mod jwt;
mod keys;
mod mac;
#[cfg(test)]
mod tests;

use super::{Result, parse_url};
use reqwest::{
    Request,
    header::{AUTHORIZATION, HOST, HeaderMap, HeaderValue},
};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};
use time::{OffsetDateTime, macros::format_description};

fn required<'a>(auth: &'a Value, key: &str) -> Result<&'a str> {
    auth[key]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 16_384)
        .ok_or_else(|| format!("Missing or invalid auth field {key}"))
}

fn optional<'a>(auth: &'a Value, key: &str) -> &'a str {
    auth[key].as_str().unwrap_or_default()
}

fn nonce() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot generate nonce")?;
    Ok(hex::encode(bytes))
}

fn authorize(request: &mut Request, authorization: String) -> Result<()> {
    if authorization.len() > 64 * 1024 {
        return Err("Authorization header exceeds 64 KiB".into());
    }
    let mut value =
        HeaderValue::from_str(&authorization).map_err(|_| "Invalid authorization header")?;
    value.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(())
}

fn body(request: &Request) -> Result<&[u8]> {
    match request.body() {
        Some(body) => body
            .as_bytes()
            .ok_or_else(|| "This auth type requires a buffered body".into()),
        None => Ok(&[]),
    }
}

fn query(request: &mut Request, key: &str, value: &str) -> Result<()> {
    if key.trim().is_empty()
        || key.chars().any(char::is_control)
        || request
            .url()
            .query_pairs()
            .any(|(name, _)| name.eq_ignore_ascii_case(key))
    {
        return Err("Use a unique, non-empty auth query parameter".into());
    }
    request.url_mut().query_pairs_mut().append_pair(key, value);
    if request.url().as_str().len() > 16 * 1024 {
        return Err("Authenticated URL exceeds 16 KiB".into());
    }
    Ok(())
}

/// Prepare one request. Only Digest needs a single replay after a 401 challenge.
pub fn prepare_signed(request: &mut Request, auth: &Value) -> Result<Option<Request>> {
    parse_url(request.url().as_str()).map_err(
        |_| "Authentication requires HTTPS or loopback HTTP without URL credentials or fragments",
    )?;
    if request.headers().contains_key(AUTHORIZATION) || request.headers().contains_key(HOST) {
        return Err("Remove manual Authorization and Host headers before signing".into());
    }
    let kind = required(auth, "type")?;
    let header = match kind {
        "digest" => {
            required(auth, "username")?;
            required(auth, "token")?;
            return request
                .try_clone()
                .ok_or_else(|| "Digest requires a replayable request body".into())
                .map(Some);
        }
        "key" if auth["placement"] == "query" => {
            query(request, required(auth, "header")?, required(auth, "token")?)?;
            return Ok(None);
        }
        "jwt" => {
            let token = jwt::token(auth)?;
            if auth["placement"] == "query" {
                query(request, required(auth, "header")?, &token)?;
                return Ok(None);
            }
            let prefix = match optional(auth, "prefix") {
                "" => "Bearer",
                prefix
                    if prefix
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
                {
                    prefix
                }
                _ => return Err("Invalid JWT authorization prefix".into()),
            };
            format!("{prefix} {token}")
        }
        "edgegrid" => {
            let stamp = OffsetDateTime::now_utc()
                .format(format_description!(
                    "[year][month][day]T[hour]:[minute]:[second]+0000"
                ))
                .map_err(|_| "Invalid system clock")?;
            mac::edgegrid(request, auth, &stamp, &nonce()?)?
        }
        "oauth1" | "hawk" => {
            let seconds = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "Invalid system clock")?
                .as_secs();
            if kind == "oauth1" {
                mac::oauth1(request, auth, seconds, &nonce()?)?
            } else {
                mac::hawk(request, auth, seconds, &nonce()?)?
            }
        }
        _ => return Err("Unknown request authentication type".into()),
    };
    authorize(request, header)?;
    Ok(None)
}

/// Use the original cloned request, never a URL supplied by the challenge.
pub fn answer_digest(request: &mut Request, auth: &Value, headers: &HeaderMap) -> Result<bool> {
    let Some(header) = digest::answer(request, auth, headers, &nonce()?)? else {
        return Ok(false);
    };
    authorize(request, header)?;
    Ok(true)
}
