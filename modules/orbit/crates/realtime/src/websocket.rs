//! RFC 6455 upgrade and graphql-transport-ws. One GraphQL operation per tab.
use super::{MAX_PAYLOAD, Result, Session, TICK, binary_body, text, tls};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{
    Error, Message,
    client::IntoClientRequest,
    http::{HeaderMap, HeaderName, HeaderValue, Request},
    protocol::WebSocketConfig,
};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
};
use url::Url;

pub(super) type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub(super) async fn run(req: &Value, mut url: Url, session: &mut Session<'_>) -> Result<Value> {
    let opts = &req["options"];
    let protocol = text(req, "protocol")?;
    let graphql = protocol == "graphql-ws";
    let body = text(req, "body")?;
    let subscription = if graphql {
        graphql_payload(body, opts)?
    } else {
        Value::Null
    };
    let subprotocol = if graphql {
        "graphql-transport-ws"
    } else {
        text(opts, "subprotocol")?
    };
    let request = upgrade(req, &mut url, subprotocol)?;
    let (mut socket, headers) = connect(request, tls(opts)?).await.map_err(describe)?;
    if graphql {
        let params = object_or_empty(opts, "connectionParams")?;
        send(
            &mut socket,
            json!({"type":"connection_init", "payload":params}).to_string(),
        )
        .await?;
    }

    let mut ready = !graphql;
    let mut poll = tokio::time::interval(TICK);
    if ready {
        session.connected("WebSocket");
        if !body.is_empty() {
            send_body(&mut socket, req, opts).await?;
        }
    }
    loop {
        let frame = tokio::select! {
            _ = poll.tick(), if ready => {
                if let Ok(command) = session.input.try_recv() {
                    match text(&command, "action")? {
                        "finish" => break,
                        "send" if !graphql => {
                            send_body(&mut socket, &command, opts).await?;
                        }
                        _ => return Err("Unsupported command for this WebSocket session".into()),
                    }
                }
                continue;
            }
            next = socket.next() => next,
        };
        let frame = frame
            .ok_or("WebSocket closed unexpectedly")?
            .map_err(|_| "WebSocket read failed or frame exceeded 256 KiB")?;
        let data = match frame {
            Message::Close(frame) => {
                let _ = socket.flush().await;
                if let Some(frame) = frame {
                    let code = u16::from(frame.code);
                    if !matches!(code, 1000 | 1001) {
                        return Err(format!("WebSocket closed with code {code}"));
                    }
                }
                if !ready {
                    return Err("Connection closed before acknowledgement".into());
                }
                return Ok(session.reply(101, "Closed", headers));
            }
            Message::Ping(_) => {
                socket.flush().await.map_err(|_| "WebSocket pong failed")?;
                continue;
            }
            Message::Pong(_) | Message::Frame(_) => continue,
            Message::Binary(_) if graphql => {
                return Err("Expected a text protocol frame".into());
            }
            Message::Binary(data) => {
                if session.message(&data, true, json!({}))? {
                    break;
                }
                continue;
            }
            Message::Text(data) => data,
        };
        if graphql {
            let frame: Value =
                serde_json::from_str(&data).map_err(|_| "Invalid GraphQL WebSocket frame")?;
            match text(&frame, "type")? {
                "ping" => {
                    let mut pong = json!({"type":"pong"});
                    if !frame["payload"].is_null() {
                        pong["payload"] = frame["payload"].clone();
                    }
                    send(&mut socket, pong.to_string()).await?;
                }
                "pong" => {}
                "connection_ack" if !ready => {
                    send(
                        &mut socket,
                        json!({"type":"subscribe","id":"1","payload":subscription}).to_string(),
                    )
                    .await?;
                    ready = true;
                    session.connected("GraphQL");
                }
                "next" | "error" | "complete" if ready && frame["id"] == "1" => {
                    if frame["type"] == "complete" {
                        ready = false;
                        break;
                    }
                    let done = session.message(
                        frame["payload"].to_string().as_bytes(),
                        false,
                        json!({}),
                    )?;
                    if frame["type"] == "error" {
                        let _ = socket.close(None).await;
                        return Ok(session.reply(400, "GraphQL Error", headers));
                    }
                    if done {
                        break;
                    }
                }
                _ => return Err("Unexpected GraphQL WebSocket frame".into()),
            }
        } else if session.message(data.as_bytes(), false, json!({}))? {
            break;
        }
    }
    if graphql && ready {
        send(&mut socket, json!({"id":"1","type":"complete"}).to_string()).await?;
    }
    let _ = socket.close(None).await;
    Ok(session.reply(101, "Closed", headers))
}

pub(super) async fn connect(
    request: Request<()>,
    config_tls: std::sync::Arc<rustls::ClientConfig>,
) -> std::result::Result<(Socket, Value), Error> {
    let config = WebSocketConfig::default()
        .max_frame_size(Some(MAX_PAYLOAD))
        .max_message_size(Some(MAX_PAYLOAD))
        .write_buffer_size(16 * 1024)
        .max_write_buffer_size(MAX_PAYLOAD * 2);
    let (socket, response) = connect_async_tls_with_config(
        request,
        Some(config),
        true,
        Some(Connector::Rustls(config_tls)),
    )
    .await?;
    let mut headers = json!({});
    for (name, value) in response.headers() {
        if let Ok(value) = value.to_str() {
            headers[name.as_str()] = json!(value);
        }
    }
    Ok((socket, headers))
}

pub(super) fn describe(err: Error) -> String {
    match err {
        Error::Http(response) => format!("WebSocket upgrade refused ({})", response.status()),
        Error::Tls(_) => "WebSocket TLS negotiation failed".into(),
        Error::Io(error) => format!("WebSocket connection failed ({})", error.kind()),
        _ => "Invalid WebSocket handshake".into(),
    }
}

pub(super) fn upgrade(req: &Value, url: &mut Url, subprotocol: &str) -> Result<Request<()>> {
    let scheme = match url.scheme() {
        "ws" | "http" => "ws",
        "wss" | "https" => "wss",
        _ => return Err("Expected a ws:// or wss:// URL".into()),
    };
    url.set_scheme(scheme)
        .map_err(|_| "Invalid WebSocket scheme")?;
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| "Invalid WebSocket URL")?;
    let headers = request.headers_mut();
    headers.extend(custom_headers(req)?);
    if !subprotocol.is_empty() {
        headers.insert(
            "sec-websocket-protocol",
            HeaderValue::from_str(subprotocol).map_err(|_| "Invalid WebSocket subprotocol")?,
        );
    }
    Ok(request)
}

pub(super) fn custom_headers(req: &Value) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    if let Some(items) = req["headers"].as_object() {
        for (name, value) in items {
            let name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| "Invalid WebSocket header name")?;
            if name.as_str().starts_with("sec-websocket-")
                || matches!(
                    name.as_str(),
                    "host" | "connection" | "upgrade" | "content-length" | "transfer-encoding"
                )
            {
                return Err("Reserved WebSocket handshake header".into());
            }
            headers.insert(
                name,
                HeaderValue::from_str(value.as_str().ok_or("Header value must be text")?)
                    .map_err(|_| "Invalid WebSocket header value")?,
            );
        }
    }
    Ok(headers)
}

pub(super) fn object_or_empty(options: &Value, key: &str) -> Result<Value> {
    match &options[key] {
        Value::Null => Ok(json!({})),
        value @ Value::Object(_) => Ok(value.clone()),
        _ => Err(format!("{key} must be a JSON object")),
    }
}

fn graphql_payload(body: &str, opts: &Value) -> Result<Value> {
    if body.trim().is_empty() {
        return Err("A GraphQL subscription query is required".into());
    }
    let mut payload = if let Ok(payload) = serde_json::from_str::<Value>(body) {
        if !payload["query"]
            .as_str()
            .is_some_and(|query| !query.trim().is_empty())
        {
            return Err("GraphQL JSON requires a query string".into());
        }
        payload
    } else {
        json!({"query":body})
    };
    if !opts["variables"].is_null() {
        payload["variables"] = object_or_empty(opts, "variables")?;
    }
    let name = text(opts, "operationName")?;
    if !name.is_empty() {
        payload["operationName"] = json!(name);
    }
    Ok(payload)
}

async fn send_body(socket: &mut Socket, command: &Value, options: &Value) -> Result<()> {
    let body = text(command, "body")?;
    if body.len() > MAX_PAYLOAD {
        return Err("Payload exceeds 256 KiB".into());
    }
    let binary = command["binary"]
        .as_bool()
        .unwrap_or(options["binary"] == true);
    if binary {
        let payload = binary_body(body, true)?;
        socket
            .send(Message::binary(payload))
            .await
            .map_err(|_| "WebSocket binary send failed".into())
    } else {
        send(socket, body.to_owned()).await
    }
}

async fn send(socket: &mut Socket, text: String) -> Result<()> {
    if text.len() > MAX_PAYLOAD {
        return Err("Outbound WebSocket frame exceeds 256 KiB".into());
    }
    socket
        .send(Message::text(text))
        .await
        .map_err(|_| "WebSocket send failed".into())
}
