//! Session-only request signing and OAuth grants for the Voyager editor.
//! OAuth authorization uses a URL the user opens independently.
#![forbid(unsafe_code)]

mod aws;
mod pkce;
mod signed;
#[cfg(test)]
mod tests;

pub use aws::sign_aws;
use reqwest::{Client, Url, redirect::Policy};
use serde::Deserialize;
use serde_json::{Value, json};
pub use signed::{answer_digest, prepare_signed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use url::{Host, form_urlencoded};

type Result<T> = std::result::Result<T, String>;

fn field<'a>(request: &'a Value, key: &str) -> Result<&'a str> {
    request[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 16_384 && !s.chars().any(char::is_control))
        .ok_or_else(|| format!("Missing or invalid OAuth field {key}"))
}

fn parse_url(input: &str) -> Result<Url> {
    let url = Url::parse(input).map_err(|_| "Invalid OAuth URL")?;
    if input.chars().any(char::is_whitespace)
        || input.contains('\\')
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("OAuth URLs cannot contain credentials, whitespace or fragments".into());
    }
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain("localhost")) => true,
        _ => false,
    };
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback) {
        return Err("OAuth requires HTTPS or a loopback HTTP address".into());
    }
    Ok(url)
}

fn endpoint(request: &Value, key: &str) -> Result<Url> {
    let url = parse_url(field(request, key)?)?;
    if url.query_pairs().any(|(key, _)| {
        matches!(
            &*key,
            "response_type"
                | "client_id"
                | "client_secret"
                | "state"
                | "code"
                | "redirect_uri"
                | "code_verifier"
                | "code_challenge"
                | "code_challenge_method"
                | "grant_type"
                | "scope"
                | "access_token"
                | "refresh_token"
                | "error"
        )
    }) {
        return Err("Remove OAuth parameters from the configured URL".into());
    }
    Ok(url)
}

/// Returns a local authorization URL or a minimal token result. No service
/// response, URL, credential or diagnostic from reqwest is forwarded on error.
pub fn run(request: &Value, cancel: &AtomicBool) -> Result<Value> {
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let grant = field(request, "grant")?;
    let client = field(request, "clientId")?;
    let token_url = endpoint(request, "tokenUrl")?;
    if grant == "authorize" {
        return pkce::begin(request, client, token_url);
    }
    let mut form = vec![("grant_type", grant.to_owned())];
    let auth = request["clientAuth"].as_str().unwrap_or("none");
    let basic = match auth {
        "basic" => {
            // RFC 6749 §2.3.1 applies form encoding to each component before Basic.
            let encode =
                |s: &str| form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
            Some((encode(client), encode(field(request, "clientSecret")?)))
        }
        "body" | "none" => {
            form.push(("client_id", client.to_owned()));
            if auth == "body" {
                form.push(("client_secret", field(request, "clientSecret")?.to_owned()));
            } else if grant == "client_credentials" {
                return Err("Client credentials require client authentication".into());
            }
            None
        }
        _ => return Err("Unknown OAuth client authentication method".into()),
    };
    match grant {
        "authorization_code" => {
            let (code, verifier, redirect) = pkce::consume(request, client, &token_url)?;
            form.extend([
                ("code", code),
                ("code_verifier", verifier),
                ("redirect_uri", redirect),
            ]);
        }
        "refresh_token" | "client_credentials" => {
            if grant == "refresh_token" {
                form.push(("refresh_token", field(request, "refreshToken")?.into()));
            }
            if let Some(scope) = request["scope"].as_str().filter(|s| !s.is_empty()) {
                form.push(("scope", scope.into()));
            }
        }
        _ => return Err("Unknown OAuth grant".into()),
    }
    let duration = Duration::from_millis(
        request["timeoutMs"]
            .as_u64()
            .unwrap_or(30_000)
            .clamp(1, 120_000),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start OAuth runtime")?;
    let result = runtime.block_on(async {
        let cancelled = async {
            while !cancel.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        };
        tokio::select! {
            biased;
            _ = cancelled => Err("Cancelled".into()),
            result = tokio::time::timeout(duration, exchange(token_url, form, basic)) =>
                result.map_err(|_| "OAuth request timed out")?,
        }
    });
    runtime.shutdown_background();
    result
}

async fn exchange(
    url: Url,
    form: Vec<(&str, String)>,
    basic: Option<(String, String)>,
) -> Result<Value> {
    let client = Client::builder()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .build()
        .map_err(|_| "Cannot initialize OAuth client")?;
    let mut req = client
        .post(url)
        .header("Accept", "application/json")
        .form(&form);
    if let Some((id, secret)) = basic {
        req = req.basic_auth(id, Some(secret));
    }
    let mut response = req
        .send()
        .await
        .map_err(|_| "OAuth request failed. Check the URL and TLS certificate")?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "OAuth endpoint returned HTTP {}",
            response.status().as_u16()
        ));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Cannot read OAuth token response")?
    {
        if chunk.len() > 64 * 1024 - body.len() {
            return Err("OAuth token response exceeds 64 KiB".into());
        }
        body.extend_from_slice(&chunk);
    }
    tokens(&body)
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    token_type: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    error: Option<String>,
}

fn tokens(body: &[u8]) -> Result<Value> {
    let response: TokenResponse =
        serde_json::from_slice(body).map_err(|_| "Invalid OAuth token response")?;
    let valid =
        |s: &str| !s.is_empty() && s.len() <= 16_384 && s.bytes().all(|b| b.is_ascii_graphic());
    if response.error.is_some()
        || !response.token_type.eq_ignore_ascii_case("bearer")
        || !valid(&response.access_token)
        || response.refresh_token.as_deref().is_some_and(|s| !valid(s))
    {
        return Err("Expected a valid OAuth bearer token".into());
    }
    let mut result = json!({"accessToken":response.access_token});
    if let Some(refresh) = response.refresh_token {
        result["refreshToken"] = json!(refresh);
    }
    if let Some(seconds) = response.expires_in {
        result["expiresIn"] = json!(seconds);
    }
    Ok(result)
}
