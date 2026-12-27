//! One negotiated MCP operation per run, over Streamable HTTP or the 2024
//! HTTP+SSE transport. No subprocess, sampling, roots or local tools.
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use reqwest::{Response, header};
use serde_json::{Value, json};

use crate::request::{Session, allowed};
use crate::stream::Reader;
use crate::{Result, complete, media_type, metadata, network_error, read_body};

mod peer;
use peer::Peer;

const SESSION: &str = "mcp-session-id";
const VERSION: &str = "mcp-protocol-version";
const CURRENT: &str = "2025-11-25";
const LEGACY: &str = "2024-11-05";

struct Connection<'a> {
    http: Session,
    peer: Peer<'a>,
    // Legacy servers send the responses on the initial GET. Preserve unread
    // events even when the endpoint and a response arrive in the same chunk.
    legacy: Option<(Response, Reader)>,
    start: Instant,
}

fn request(body: &str) -> Result<Value> {
    let mut rpc: Value = if body.trim().is_empty() {
        json!({"method":"tools/list"})
    } else {
        serde_json::from_str(body).map_err(|_| "Expected a JSON-RPC object")?
    };
    let method = rpc["method"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing MCP method")?;
    if method.len() > 256
        || method.chars().any(|c| c.is_control() || c.is_whitespace())
        || method.starts_with("notifications/")
        || rpc.get("jsonrpc").is_some_and(|v| v != "2.0")
        || rpc.as_object().is_none_or(|obj| {
            obj.keys()
                .any(|k| !matches!(k.as_str(), "jsonrpc" | "method" | "id" | "params"))
        })
    {
        return Err("Supply an MCP request method".into());
    }
    if rpc.get("params").is_some() && !rpc["params"].is_object() {
        return Err("MCP parameters must be an object".into());
    }
    if rpc.get("id").is_none() {
        rpc["id"] = json!(1);
    }
    if !rpc["id"].is_string() && !rpc["id"].is_i64() && !rpc["id"].is_u64() {
        return Err("Invalid MCP request ID".into());
    }
    rpc["jsonrpc"] = json!("2.0");
    Ok(rpc)
}

pub(super) async fn run(
    mut http: Session,
    body: &str,
    options: &Value,
    input: &Receiver<Value>,
    emit: &mut dyn FnMut(Value),
    start: Instant,
    deadline: Instant,
) -> Result<Value> {
    let operation = request(body)?;
    let transport = options["transport"].as_str().unwrap_or("auto");
    if !matches!(transport, "auto" | "sse" | "streamable" | "streamable-http") {
        return Err("Choose MCP Auto, Streamable HTTP or SSE".into());
    }
    http.headers.remove(SESSION);
    http.headers.remove(VERSION);
    http.headers.remove(header::CONTENT_TYPE);
    http.headers.remove(header::ACCEPT);
    let interactive = transport != "sse" && options["elicitation"] == true;
    let mut connection = Connection {
        http,
        peer: Peer::new(input),
        legacy: None,
        start,
    };
    let reply = exchange(&mut connection, operation, transport, interactive, emit).await;
    // DELETE is best effort. Keep enough of the request budget to return the
    // operation's result even when a server never acknowledges the close.
    if connection.http.headers.contains_key(SESSION) {
        let session = connection.http;
        let delete = session.client.delete(session.url).headers(session.headers);
        let remaining = deadline.saturating_duration_since(Instant::now());
        let cleanup = Duration::from_millis(300).min(remaining / 2);
        let _ = tokio::time::timeout(cleanup, delete.send()).await;
    }
    reply
}

async fn exchange(
    connection: &mut Connection<'_>,
    operation: Value,
    transport: &str,
    interactive: bool,
    emit: &mut dyn FnMut(Value),
) -> Result<Value> {
    let mut legacy = transport == "sse";
    if legacy {
        connection.open_sse().await?;
    }
    let init_only = operation["method"] == "initialize";
    let init_id = if init_only {
        operation["id"].clone()
    } else if operation["id"] == 0 {
        json!(1)
    } else {
        json!(0)
    };
    let mut init = json!({
        "jsonrpc":"2.0", "id":init_id, "method":"initialize",
        "params":{
            "protocolVersion":if legacy { LEGACY } else { CURRENT },
            "capabilities":if interactive { json!({"elicitation":{"form":{}}}) } else { json!({}) },
            "clientInfo":{"name":"JDE Voyager", "version":env!("CARGO_PKG_VERSION")}
        }
    });
    let mut handshake = connection.call(&init, emit).await?;
    // Backwards compatibility in MCP 2025-11-25 Transports. Never replay a
    // user operation, an authentication error, or a request that timed out.
    if transport == "auto" && matches!(handshake["status"].as_u64(), Some(400 | 404 | 405)) {
        if connection.open_sse().await.is_err() {
            return Ok(handshake);
        }
        legacy = true;
        init["params"]["protocolVersion"] = json!(LEGACY);
        init["params"]["capabilities"] = json!({});
        handshake = connection.call(&init, emit).await?;
    }
    if !successful(&handshake) {
        return Ok(handshake);
    }
    let message: Value = serde_json::from_str(handshake["body"].as_str().unwrap_or_default())
        .map_err(|_| "Malformed MCP initialization response")?;
    if message.get("error").is_some() {
        return Ok(handshake);
    }
    let version = match message["result"]["protocolVersion"].as_str() {
        Some(s @ (CURRENT | "2025-06-18" | "2025-03-26" | LEGACY)) => s,
        _ => return Err("Server selected an unsupported MCP protocol version".into()),
    };
    if !legacy {
        connection.http.headers.insert(
            VERSION,
            header::HeaderValue::from_str(version).map_err(|_| "Invalid MCP version")?,
        );
    }
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let notified = post(&connection.http, &ready).await?;
    if !notified.status().is_success() {
        return http_error(notified, connection.start).await;
    }
    read_body(notified).await?;
    emit(json!({"kind":"connected", "body":version}));
    connection.peer.forms = !legacy && interactive && matches!(version, CURRENT | "2025-06-18");
    let reply = if init_only {
        handshake
    } else {
        connection.call(&operation, emit).await?
    };
    Ok(reply)
}

fn successful(reply: &Value) -> bool {
    reply["status"]
        .as_u64()
        .is_some_and(|s| (200..300).contains(&s))
}

async fn http_error(response: Response, start: Instant) -> Result<Value> {
    let reply = metadata(&response, start)?;
    let body = read_body(response).await?;
    Ok(complete(
        reply,
        String::from_utf8_lossy(&body).into_owned(),
        body.len(),
        start,
    ))
}

async fn post(http: &Session, rpc: &Value) -> Result<Response> {
    http.client
        .post(http.url.clone())
        .headers(http.headers.clone())
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(rpc)
        .send()
        .await
        .map_err(network_error)
}

impl Connection<'_> {
    async fn open_sse(&mut self) -> Result<()> {
        let mut res = self
            .http
            .client
            .get(self.http.url.clone())
            .headers(self.http.headers.clone())
            .header(header::ACCEPT, "text/event-stream")
            .send()
            .await
            .map_err(network_error)?;
        if !res.status().is_success() || !media_type(&res).eq_ignore_ascii_case("text/event-stream")
        {
            return Err("Expected an MCP event stream".into());
        }
        let mut reader = Reader::new(false);
        let event = reader.next(&mut res).await?.ok_or("Missing MCP endpoint")?;
        if event.name != "endpoint" || event.data.trim().is_empty() || event.data.len() > 16 * 1024
        {
            return Err("Invalid MCP endpoint event".into());
        }
        let endpoint = res
            .url()
            .join(&event.data)
            .map_err(|_| "Invalid MCP endpoint")?;
        if !allowed(&endpoint) || endpoint.origin() != self.http.url.origin() {
            return Err("MCP endpoint changed origin".into());
        }
        self.http.url = endpoint;
        self.legacy = Some((res, reader));
        Ok(())
    }

    async fn call(&mut self, rpc: &Value, emit: &mut dyn FnMut(Value)) -> Result<Value> {
        let mut res = post(&self.http, rpc).await?;
        if !res.status().is_success() {
            return http_error(res, self.start).await;
        }
        let id = &rpc["id"];
        if let Some((stream, reader)) = &mut self.legacy {
            read_body(res).await?;
            let reply = metadata(stream, self.start)?;
            let text = sse_response(stream, reader, id, &self.http, &mut self.peer, emit).await?;
            return Ok(complete(reply, text, reader.bytes, self.start));
        }
        if rpc["method"] == "initialize"
            && let Some(token) = res.headers().get(SESSION)
        {
            if token.is_empty()
                || token.len() > 4096
                || !token.as_bytes().iter().all(u8::is_ascii_graphic)
            {
                return Err("Invalid MCP session identifier".into());
            }
            let mut session = token.clone();
            session.set_sensitive(true);
            self.http.headers.insert(SESSION, session);
        }
        let reply = metadata(&res, self.start)?;
        if media_type(&res).eq_ignore_ascii_case("text/event-stream") {
            let mut reader = Reader::new(false);
            let text =
                sse_response(&mut res, &mut reader, id, &self.http, &mut self.peer, emit).await?;
            return Ok(complete(reply, text, reader.bytes, self.start));
        }
        let text =
            String::from_utf8(read_body(res).await?).map_err(|_| "Invalid UTF-8 MCP message")?;
        if !matches_response(&parse(&text)?, id) {
            return Err("Mismatched MCP response ID".into());
        }
        let len = text.len();
        Ok(complete(reply, text, len, self.start))
    }
}

fn parse(text: &str) -> Result<Value> {
    let message: Value =
        serde_json::from_str(text).map_err(|_| "Malformed MCP JSON-RPC message")?;
    if message["jsonrpc"] != "2.0" {
        return Err("Expected MCP JSON-RPC 2.0".into());
    }
    if let Some(method) = message.get("method") {
        if !method.is_string()
            || message.get("result").is_some()
            || message.get("error").is_some()
            || message.get("params").is_some_and(|p| !p.is_object())
        {
            return Err("Malformed MCP request or notification".into());
        }
    } else {
        match (message.get("result"), message.get("error")) {
            (Some(result), None) if result.is_object() => {}
            (None, Some(error)) if error["code"].is_i64() && error["message"].is_string() => {}
            _ => return Err("Malformed MCP JSON-RPC response".into()),
        }
    }
    Ok(message)
}

fn matches_response(message: &Value, id: &Value) -> bool {
    message["id"] == *id && message.get("method").is_none()
}

async fn sse_response(
    response: &mut Response,
    reader: &mut Reader,
    id: &Value,
    http: &Session,
    peer: &mut Peer<'_>,
    emit: &mut dyn FnMut(Value),
) -> Result<String> {
    while let Some(event) = reader.next(response).await? {
        if event.data.is_empty() {
            continue;
        }
        let message = parse(&event.data)?;
        if matches_response(&message, id) {
            return Ok(event.data);
        }
        if message.get("id").is_some() && message.get("method").is_some() {
            let reply = peer
                .answer(&message, http.url.origin().ascii_serialization(), emit)
                .await?;
            let accepted = post(http, &reply).await?;
            if !accepted.status().is_success() {
                return Err("Server rejected MCP client response".into());
            }
            read_body(accepted).await?;
        } else {
            event.emit(emit);
        }
    }
    Err("MCP stream closed before the matching response".into())
}
