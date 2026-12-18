//! Request-bound MACs. Only use SHA-1 for protocols that explicitly request it.
use super::{Result, body, optional, required};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Request, header::CONTENT_TYPE};
use ring::{digest, hmac};
use serde_json::Value;
use url::{Position, form_urlencoded};

fn content_type(request: &Request) -> String {
    request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

fn mac(algorithm: hmac::Algorithm, key: &str, data: &str) -> String {
    STANDARD.encode(hmac::sign(
        &hmac::Key::new(algorithm, key.as_bytes()),
        data.as_bytes(),
    ))
}

// OAuth percent encoding uses %20 for spaces and keeps '~' unescaped.
fn encode(raw: &str) -> String {
    let mut encoded = String::new();
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            encoded.push(b as char);
        } else {
            encoded.push('%');
            encoded.push(HEX[(b >> 4) as usize] as char);
            encoded.push(HEX[(b & 15) as usize] as char);
        }
    }
    encoded
}

pub(super) fn oauth1(request: &Request, auth: &Value, ts: u64, nonce: &str) -> Result<String> {
    let key = required(auth, "consumerKey")?;
    let token = optional(auth, "token");
    let token_secret = optional(auth, "tokenSecret");
    let algorithm = match optional(auth, "algorithm") {
        "" => "HMAC-SHA1",
        alg => alg,
    };
    let hash = match algorithm {
        "HMAC-SHA1" => Some(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY),
        "HMAC-SHA256" => Some(hmac::HMAC_SHA256),
        "HMAC-SHA512" => Some(hmac::HMAC_SHA512),
        "RSA-SHA256" | "RSA-SHA384" | "RSA-SHA512" => None,
        _ => return Err("Unsupported OAuth 1.0 signature method".into()),
    };
    let mut oauth = vec![
        ("oauth_consumer_key", encode(key)),
        ("oauth_nonce", encode(nonce)),
        ("oauth_signature_method", algorithm.to_owned()),
        ("oauth_timestamp", ts.to_string()),
    ];
    if !token.is_empty() {
        oauth.push(("oauth_token", encode(token)));
    }
    if auth["includeVersion"] != false {
        oauth.push(("oauth_version", "1.0".into()));
    }
    let mut params: Vec<_> = oauth
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    let form = if content_type(request) == "application/x-www-form-urlencoded" {
        body(request)?
    } else {
        &[]
    };
    for (name, value) in request
        .url()
        .query_pairs()
        .chain(form_urlencoded::parse(form))
    {
        if name.starts_with("oauth_") {
            return Err("Remove OAuth parameters from the URL and form before signing".into());
        }
        params.push((encode(&name), encode(&value)));
    }
    // RFC 5849 §3.4.1.3 sorts each encoded name and its encoded values, preserving duplicates.
    params.sort_unstable();
    let normalized = params
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let url = &request.url()[..Position::AfterPath];
    let base = format!(
        "{}&{}&{}",
        request.method(),
        encode(url),
        encode(&normalized)
    );
    let signature = if let Some(hash) = hash {
        let secret = required(auth, "consumerSecret")?;
        let signing_key = format!("{}&{}", encode(secret), encode(token_secret));
        mac(hash, &signing_key, &base)
    } else {
        STANDARD.encode(super::keys::rsa(
            required(auth, "secretKey")?,
            algorithm,
            base.as_bytes(),
        )?)
    };
    oauth.push(("oauth_signature", encode(&signature)));
    let realm = optional(auth, "realm");
    if !realm.is_empty() {
        oauth.push(("realm", encode(realm)));
    }
    let fields = oauth
        .into_iter()
        .map(|(k, v)| format!("{k}=\"{v}\""))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!("OAuth {fields}"))
}

pub(super) fn hawk(request: &Request, auth: &Value, ts: u64, nonce: &str) -> Result<String> {
    let id = required(auth, "id")?;
    let secret = required(auth, "secretKey")?;
    let ext = optional(auth, "ext");
    if [id, ext].iter().any(|v| {
        v.bytes()
            .any(|b| !(32..=126).contains(&b) || matches!(b, b'"' | b'\\'))
    }) {
        return Err("Invalid Hawk ID or extension".into());
    }
    let (alg, hash) = match optional(auth, "algorithm") {
        "" | "sha256" => (hmac::HMAC_SHA256, &digest::SHA256),
        "sha1" => (
            hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            &digest::SHA1_FOR_LEGACY_USE_ONLY,
        ),
        _ => return Err("Unsupported Hawk algorithm".into()),
    };
    let url = request.url();
    let resource = &url[Position::BeforePath..Position::AfterQuery];
    let host = url
        .host_str()
        .ok_or("Missing Hawk host")?
        .trim_matches(['[', ']']);
    let port = url.port_or_known_default().ok_or("Missing Hawk port")?;
    let mut payload = String::new();
    let mut header = format!("Hawk id=\"{id}\", ts=\"{ts}\", nonce=\"{nonce}\"");
    if request.body().is_some() && auth["includeHash"] != false {
        let mut ctx = digest::Context::new(hash);
        ctx.update(format!("hawk.1.payload\n{}\n", content_type(request)).as_bytes());
        ctx.update(body(request)?);
        ctx.update(b"\n");
        payload = STANDARD.encode(ctx.finish());
        header.push_str(&format!(", hash=\"{payload}\""));
    }
    if !ext.is_empty() {
        header.push_str(&format!(", ext=\"{ext}\""));
    }
    let input = format!(
        "hawk.1.header\n{ts}\n{nonce}\n{}\n{resource}\n{host}\n{port}\n{payload}\n{ext}\n",
        request.method()
    );
    Ok(format!("{header}, mac=\"{}\"", mac(alg, secret, &input)))
}

// Akamai EdgeGrid EG1-HMAC-SHA256. Header order is part of the signature.
// Only POST bodies are hashed, up to the API's configured byte limit.
pub(super) fn edgegrid(
    request: &Request,
    auth: &Value,
    timestamp: &str,
    nonce: &str,
) -> Result<String> {
    let client = required(auth, "clientToken")?;
    let token = required(auth, "token")?;
    let secret = required(auth, "clientSecret")?;
    if [client, token]
        .iter()
        .any(|v| v.bytes().any(|b| !b.is_ascii_graphic() || b == b';'))
    {
        return Err("Invalid EdgeGrid token".into());
    }
    let limit = match optional(auth, "maxBody").trim() {
        "" => 131_072,
        n => n
            .parse::<usize>()
            .map_err(|_| "Invalid EdgeGrid body limit")?,
    };
    let mut headers = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for name in optional(auth, "headersToSign")
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let name = reqwest::header::HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| "Invalid EdgeGrid header name")?;
        if headers.len() >= 128 {
            return Err("Too many EdgeGrid headers".into());
        }
        if !seen.insert(name.clone()) {
            return Err("Duplicate EdgeGrid header name".into());
        }
        let value = request
            .headers()
            .get(&name)
            .ok_or("Missing EdgeGrid header to sign")?
            .to_str()
            .map_err(|_| "Invalid EdgeGrid header value")?;
        let normalized = value.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        headers.push(format!("{name}:{normalized}"));
    }
    let content = if request.method() == reqwest::Method::POST {
        let bytes = body(request)?;
        &bytes[..limit.min(bytes.len())]
    } else {
        &[]
    };
    let hash = if content.is_empty() {
        String::new()
    } else {
        STANDARD.encode(digest::digest(&digest::SHA256, content))
    };
    let url = request.url();
    let host = &url[Position::BeforeHost..Position::AfterPort];
    let path = &url[Position::BeforePath..Position::AfterQuery];
    let unsigned = format!(
        "EG1-HMAC-SHA256 client_token={client};access_token={token};timestamp={timestamp};nonce={nonce};"
    );
    let canonical = format!(
        "{}\t{}\t{host}\t{path}\t{}\t{hash}\t{unsigned}",
        request.method(),
        url.scheme(),
        headers.join("\t")
    );
    let key = mac(hmac::HMAC_SHA256, secret, timestamp);
    let signature = mac(hmac::HMAC_SHA256, &key, &canonical);
    Ok(format!("{unsigned}signature={signature}"))
}
