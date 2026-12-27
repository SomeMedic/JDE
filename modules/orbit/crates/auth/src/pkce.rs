//! RFC 7636 S256. Only the URL and an opaque handle leave this process.
use super::{Result, Url, endpoint, field, parse_url};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Pending {
    created: Instant,
    handle: String,
    state: String,
    verifier: String,
    client: String,
    token_url: Url,
    redirect: String,
}

// One process per Voyager tab. Expired flows are pruned on access without a timer.
static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());
const TTL: Duration = Duration::from_secs(600);

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot create OAuth challenge")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(super) fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

pub(super) fn begin(request: &Value, client: &str, token_url: Url) -> Result<Value> {
    let mut url = endpoint(request, "authorizationUrl")?;
    let redirect = field(request, "redirectUri")?;
    endpoint(request, "redirectUri")?;
    let pending = Pending {
        created: Instant::now(),
        handle: random()?,
        state: random()?,
        verifier: random()?,
        client: client.to_owned(),
        token_url,
        redirect: redirect.to_owned(),
    };
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client)
        .append_pair("redirect_uri", redirect)
        .append_pair("state", &pending.state)
        .append_pair("code_challenge", &challenge(&pending.verifier))
        .append_pair("code_challenge_method", "S256");
    if let Some(scope) = request["scope"].as_str().filter(|s| !s.is_empty()) {
        url.query_pairs_mut().append_pair("scope", scope);
    }
    let result = json!({"authorizationUrl":url.as_str(), "flow":pending.handle});
    let mut flows = PENDING.lock().map_err(|_| "OAuth session unavailable")?;
    flows.retain(|p| p.created.elapsed() < TTL);
    if flows.len() >= 32 {
        flows.remove(0);
    }
    flows.push(pending);
    Ok(result)
}

pub(super) fn consume(
    request: &Value,
    client: &str,
    token_url: &Url,
) -> Result<(String, String, String)> {
    let handle = field(request, "flow")?;
    let pending = {
        let mut flows = PENDING.lock().map_err(|_| "OAuth session unavailable")?;
        let index = flows
            .iter()
            .position(|p| p.handle == handle)
            .ok_or("Authorization expired or already used. Generate a new URL")?;
        flows.remove(index)
    };
    if pending.created.elapsed() >= TTL
        || pending.client != client
        || pending.token_url != *token_url
        || pending.redirect != field(request, "redirectUri")?
    {
        return Err("OAuth settings changed or expired. Generate a new URL".into());
    }
    let redirected = field(request, "redirectedUrl")?;
    let callback = parse_url(redirected)?;
    let expected = parse_url(&pending.redirect)?;
    // Compare the entire registered URI, including the original static query.
    let mut origin = callback.clone();
    origin.set_query(expected.query());
    let mut params = callback.query_pairs();
    if origin != expected
        || !expected
            .query_pairs()
            .all(|pair| params.next() == Some(pair))
    {
        return Err("Redirect URL does not match the registered URI".into());
    }
    let mut state = None;
    let mut code = None;
    let mut denied = false;
    for (key, value) in params {
        match &*key {
            "code" if code.is_none() => code = Some(value),
            "state" if state.is_none() => state = Some(value),
            "code" | "state" => return Err("Duplicate OAuth response parameter".into()),
            "error" => denied = true,
            _ => {}
        }
    }
    if state.as_deref() != Some(&pending.state) {
        return Err("OAuth state mismatch".into());
    }
    let code = code
        .filter(|s| !denied && !s.is_empty() && !s.chars().any(char::is_control))
        .ok_or("Authorization failed or no code was returned")?;
    Ok((code.into_owned(), pending.verifier, pending.redirect))
}
