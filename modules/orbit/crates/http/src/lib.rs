//! HTTP transports for the optional Voyager module. No dependency on JDE or a window.
#![forbid(unsafe_code)]

mod cookies;
mod mcp;
mod performance;
mod request;
mod stream;

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Response, header};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

pub use cookies::manage_cookies;

const LIMIT: usize = 512 * 1024;
const POLL: Duration = Duration::from_millis(25);
type Result<T> = std::result::Result<T, String>;

/// Runs on Voyager's request thread. The same deadline covers DNS, TLS, redirects,
/// MCP handshakes and response streaming. Closing the future closes the connection.
pub fn run(
    req: &Value,
    cancel: &AtomicBool,
    input: &Receiver<Value>,
    emit: &mut dyn FnMut(Value),
) -> Result<Value> {
    let start = Instant::now();
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let duration = Duration::from_millis(
        req["timeoutMs"]
            .as_u64()
            .unwrap_or(30_000)
            .clamp(1, 300_000),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start HTTP runtime")?;
    let result = runtime.block_on(async {
        let cancelled = async {
            while !cancel.load(Ordering::Acquire) {
                sleep(POLL).await;
            }
        };
        tokio::select! {
            biased;
            _ = cancelled => Err("Cancelled".into()),
            result = timeout(duration, execute(req, input, emit, start, start + duration)) => {
                result.map_err(|_| "HTTP request timed out")?
            }
        }
    });
    // DNS may be in a system resolver call on a blocking thread.
    runtime.shutdown_background();
    result
}

async fn execute(
    req: &Value,
    input: &Receiver<Value>,
    emit: &mut dyn FnMut(Value),
    start: Instant,
    deadline: Instant,
) -> Result<Value> {
    if req["protocol"] == "performance" {
        return performance::run(req, emit, start).await;
    }
    let body = match req.get("body") {
        None | Some(Value::Null) => "",
        Some(v) => v.as_str().ok_or("Expected a text body")?,
    };
    if body.len() > LIMIT {
        return Err("Request body exceeds 512 KiB".into());
    }
    let client = request::Session::new(req)?;
    if req["protocol"] == "mcp" {
        return mcp::run(client, body, &req["options"], input, emit, start, deadline).await;
    }
    let (client, request) = client.build(req, body)?.build_split();
    let mut request = request.map_err(network_error)?;
    if !req["aws"].is_null() {
        orbit_auth::sign_aws(&mut request, &req["aws"])?;
    }
    let auth = &req["signAuth"];
    let digest = if auth.is_null() {
        None
    } else {
        orbit_auth::prepare_signed(&mut request, auth)?
    };
    let mut res = client.execute(request).await.map_err(network_error)?;
    // Exactly one Digest replay under the same deadline. A second 401 is a normal response.
    if let Some(mut replay) = digest
        && res.status() == reqwest::StatusCode::UNAUTHORIZED
        && orbit_auth::answer_digest(&mut replay, auth, res.headers())?
    {
        drop(res);
        res = client.execute(replay).await.map_err(network_error)?;
    }
    let mut reply = metadata(&res, start)?;
    let mime = media_type(&res);
    let sse = mime.eq_ignore_ascii_case("text/event-stream");
    let ndjson = req["protocol"] == "ai"
        && (mime.eq_ignore_ascii_case("application/x-ndjson")
            || mime.eq_ignore_ascii_case("application/ndjson"));
    if res.status().is_success() && (sse || ndjson) {
        emit(json!({"kind":"connected", "body":"", "status":res.status().as_u16()}));
        let mut reader = stream::Reader::new(ndjson);
        let mut text = String::new();
        let finished = async {
            loop {
                if let Ok(msg) = input.try_recv()
                    && msg["action"] == "finish"
                {
                    return;
                }
                sleep(POLL).await;
            }
        };
        tokio::pin!(finished);
        loop {
            let event = tokio::select! {
                biased;
                _ = &mut finished => break,
                event = reader.next(&mut res) => event?,
            };
            let Some(event) = event else { break };
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&event.data);
            event.emit(emit);
            if req["protocol"] == "ai" && (event.data == "[DONE]" || event.name == "message_stop") {
                break;
            }
        }
        Ok(complete(reply, text, reader.bytes, start))
    } else {
        let bytes = read_body(res).await?;
        let size = bytes.len();
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => {
                reply["encoding"] = json!("base64");
                STANDARD.encode(error.as_bytes())
            }
        };
        Ok(complete(reply, text, size, start))
    }
}

// reqwest errors may contain the URL with a secret query string.
fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "HTTP request timed out"
    } else if error.is_connect() {
        "HTTP connection failed. Check the address and TLS certificate"
    } else if error.is_redirect() {
        "HTTP redirect blocked"
    } else if error.is_decode() || error.is_body() {
        "Failed to read the HTTP response"
    } else {
        "HTTP request failed"
    }
    .into()
}

fn media_type(res: &Response) -> &str {
    res.headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or_default()
        .trim()
}

async fn read_body(mut res: Response) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(network_error)? {
        if chunk.len() > LIMIT - bytes.len() {
            return Err("Response exceeds 512 KiB".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn metadata(res: &Response, start: Instant) -> Result<Value> {
    let headers_ms = start.elapsed().as_millis();
    let mut headers = serde_json::Map::new();
    let mut cookies = vec![];
    let mut len = 0;
    for name in res.headers().keys() {
        if name == "mcp-session-id" {
            continue;
        }
        let mut values = Vec::new();
        for value in res.headers().get_all(name) {
            len += name.as_str().len() + value.len();
            if len > 64 * 1024 {
                return Err("Response headers exceed 64 KiB".into());
            }
            let content = String::from_utf8_lossy(value.as_bytes());
            if *name == header::SET_COOKIE {
                cookies.push(json!(content));
            }
            values.push(content);
        }
        headers.insert(
            name.to_string(),
            Value::String(values.join(if *name == header::SET_COOKIE {
                "\n"
            } else {
                ", "
            })),
        );
    }
    Ok(json!({
        "status":res.status().as_u16(),
        "statusText":res.status().canonical_reason().unwrap_or_default(),
        "headers":headers, "cookies":cookies, "httpVersion": format!("{:?}",res.version()),
        "timing":{"headersMs":headers_ms}
    }))
}

fn complete(mut reply: Value, body: String, bytes: usize, start: Instant) -> Value {
    let elapsed = start.elapsed().as_millis() as u64;
    let headers = reply["timing"]["headersMs"].as_u64().unwrap_or_default();
    reply["timing"]["downloadMs"] = json!(elapsed.saturating_sub(headers));
    reply["elapsedMs"] = json!(elapsed);
    reply["body"] = Value::String(body);
    reply["bytes"] = json!(bytes);
    reply
}
