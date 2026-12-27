//! Interactive network sessions for the optional Voyager process. Each invocation
//! owns its reactor and retains only the last message for the response.
#![forbid(unsafe_code)]

mod kafka;
pub mod mock;
mod mqtt;
mod socketio;
mod webhook;
mod websocket;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
};
use std::time::{Duration, Instant};
use url::Url;

type Result<T> = std::result::Result<T, String>;
const MAX_PAYLOAD: usize = 256 * 1024;
const MAX_FRAME: usize = 448 * 1024;
const MAX_MESSAGES: u64 = 4096;
const MAX_TOTAL: usize = 16 * 1024 * 1024;
const TICK: Duration = Duration::from_millis(25);

/// Run on a Voyager worker thread. `timeoutMs` includes DNS, TLS and all reads.
/// `finish` closes a stream successfully, whereas cancellation aborts pending I/O.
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
    let raw = text(req, "url")?;
    if raw.len() > 16 * 1024 || raw.chars().any(char::is_control) {
        return Err("Invalid URL".into());
    }
    let url = Url::parse(raw).map_err(|_| "Invalid URL")?;
    if url.host().is_none()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || (url.port() == Some(0) && !matches!(req["protocol"].as_str(), Some("webhook" | "mock")))
    {
        return Err("Expected a server URL without credentials or fragment".into());
    }
    if text(req, "body")?.len() > MAX_PAYLOAD {
        return Err("Payload exceeds 256 KiB".into());
    }
    let options = &req["options"];
    if !(options.is_null() || options.is_object())
        || !(req["headers"].is_null() || req["headers"].is_object())
    {
        return Err("Expected options and headers objects".into());
    }
    // A collection can inherit HTTP authorization. Never turn its credentials
    // into Kafka record headers or silently ignore them on a broker connection.
    if matches!(text(req, "protocol")?, "mqtt" | "kafka")
        && req["headers"]
            .as_object()
            .is_some_and(|headers| !headers.is_empty())
    {
        return Err("MQTT and Kafka use broker credentials in options, not HTTP headers".into());
    }
    let timeout = number(req, "timeoutMs", 30_000, 300_000)?;
    if timeout == 0 {
        return Err("timeoutMs must be positive".into());
    }
    let mut session = Session {
        input,
        cancel,
        emit,
        start,
        limit: number(options, "maxMessages", 0, MAX_MESSAGES)?,
        count: 0,
        bytes: 0,
        last: json!({"body":""}),
    };

    let reactor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start network runtime")?;
    let result = reactor.block_on(async {
        let operation = async {
            match text(req, "protocol")? {
                "socketio" => socketio::run(req, url, &mut session).await,
                "ws" | "graphql-ws" => websocket::run(req, url, &mut session).await,
                "mock" => mock::serve(req,url,&mut session).await,
                "webhook" => webhook::run(req, url, &mut session).await,
                "mqtt" => mqtt::run(req, url, &mut session).await,
                "kafka" => kafka::run(req, url, &mut session).await,
                _ => Err("Unsupported realtime protocol".into()),
            }
        };
        tokio::select! {
            biased;
            _ = async { while !cancel.load(Ordering::Acquire) { tokio::time::sleep(TICK).await; } } => Err("Cancelled".into()),
            _ = tokio::time::sleep(Duration::from_millis(timeout)) => Err("Request timed out".into()),
            reply = operation => reply,
        }
    });
    // DNS may be in a blocking system call. Never wait for it on cancellation.
    reactor.shutdown_background();
    let mut response = result?;
    response["elapsedMs"] = json!(start.elapsed().as_millis());
    if serde_json::to_vec(&response)
        .map_err(|_| "Invalid response")?
        .len()
        > MAX_FRAME
    {
        return Err("Response exceeds the Voyager frame limit".into());
    }
    Ok(response)
}

struct Session<'a> {
    input: &'a Receiver<Value>,
    cancel: &'a AtomicBool,
    emit: &'a mut dyn FnMut(Value),
    start: Instant,
    limit: u64,
    count: u64,
    bytes: usize,
    last: Value,
}

impl Session<'_> {
    fn connected(&mut self, label: &str) {
        (self.emit)(
            json!({"kind":"connected", "body":label, "elapsedMs": self.start.elapsed().as_millis()}),
        );
    }

    /// Events include protocol metadata. The final response includes the same
    /// metadata, so checks on the response can inspect a topic, key or event.
    fn message(&mut self, bytes: &[u8], binary: bool, mut event: Value) -> Result<bool> {
        if self.cancel.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        if bytes.len() > MAX_PAYLOAD {
            return Err("Incoming message exceeds 256 KiB".into());
        }
        if !binary && let Ok(text) = std::str::from_utf8(bytes) {
            event["body"] = json!(text);
        } else {
            event["body"] = json!(STANDARD.encode(bytes));
            event["encoding"] = json!("base64");
        }
        event["kind"] = json!("message");
        event["elapsedMs"] = json!(self.start.elapsed().as_millis());
        event["bytes"] = json!(bytes.len());
        let size = serde_json::to_vec(&event)
            .map_err(|_| "Invalid event")?
            .len();
        self.bytes += size;
        if size > MAX_FRAME || self.bytes > MAX_TOTAL || self.count >= MAX_MESSAGES {
            return Err("Stream exceeded its size or message limit".into());
        }
        self.count += 1;
        (self.emit)(event.clone());
        self.last = event;
        Ok(self.count == self.limit)
    }

    fn reply(&mut self, status: u16, label: &str, headers: Value) -> Value {
        let mut reply = self.last.take();
        if let Some(fields) = reply.as_object_mut() {
            fields.remove("kind");
        }
        reply["status"] = json!(status);
        reply["statusText"] = json!(label);
        reply["headers"] = headers;
        reply["messages"] = json!(self.count);
        if reply["bytes"].is_null() {
            reply["bytes"] = json!(0);
        }
        reply
    }
}

fn text<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    match &obj[key] {
        Value::String(value) => Ok(value),
        Value::Null => Ok(""),
        _ => Err(format!("{key} must be a string")),
    }
}

fn number(obj: &Value, key: &str, default: u64, max: u64) -> Result<u64> {
    if obj[key].is_null() {
        return Ok(default);
    }
    obj[key]
        .as_u64()
        .filter(|n| *n <= max)
        .ok_or_else(|| format!("{key} must be an integer from 0 to {max}"))
}

fn binary_body(body: &str, binary: bool) -> Result<Vec<u8>> {
    if body.len() > MAX_PAYLOAD {
        return Err("Payload exceeds 256 KiB".into());
    }
    if binary {
        STANDARD
            .decode(body)
            .map_err(|_| "Invalid base64 payload".into())
    } else {
        Ok(body.as_bytes().to_vec())
    }
}

fn topic(options: &Value) -> Result<&str> {
    let topic = text(options, "topic")?;
    if topic.is_empty() || topic.len() > 4096 || topic.chars().any(char::is_control) {
        return Err("Expected a non-empty topic up to 4096 bytes".into());
    }
    Ok(topic)
}

fn tls(options: &Value) -> Result<Arc<rustls::ClientConfig>> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let mut roots =
        rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let pem = text(options, "caCert")?;
    if !pem.is_empty() {
        let mut count = 0;
        for cert in CertificateDer::pem_slice_iter(pem.as_bytes()) {
            roots
                .add(cert.map_err(|_| "Invalid CA certificate")?)
                .map_err(|_| "Invalid CA certificate")?;
            count += 1;
        }
        if count == 0 {
            return Err("Missing PEM certificate".into());
        }
    }
    // Voyager already ships ring for HTTPS, SQL and gRPC. Its TLS 1.2/1.3
    // provider does not include post-quantum suites.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| "TLS configuration failed")?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests;
