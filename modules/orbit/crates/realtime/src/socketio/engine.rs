//! Engine.IO v4. One outstanding long poll may overlap one POST. A composer
//! tick must never cancel and recreate a GET while its response is in flight.
use crate::{MAX_FRAME, MAX_PAYLOAD, MAX_TOTAL, Result, text, tls, websocket};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::pin::Pin;
use std::time::Duration;
use tokio_tungstenite::tungstenite::{Error, Message};
use url::Url;

type Pending = Pin<Box<dyn Future<Output = Result<VecDeque<Message>>>>>;

struct Polling {
    client: Client,
    url: Url,
    packets: VecDeque<Message>,
    pending: Option<Pending>,
    max_payload: usize,
}

enum Transport {
    WebSocket(Box<websocket::Socket>),
    Polling(Box<Polling>),
}

pub(super) struct Engine {
    wire: Transport,
    read_bytes: usize,
}

impl Engine {
    pub fn name(&self) -> &'static str {
        match self.wire {
            Transport::WebSocket(_) => "websocket",
            Transport::Polling(_) => "polling",
        }
    }

    pub async fn open(req: &Value, mut url: Url) -> Result<(Self, Value)> {
        let options = &req["options"];
        let transport = text(options, "socketTransport")?;
        if !matches!(transport, "" | "auto" | "websocket" | "polling") {
            return Err("Expected auto, websocket or polling".into());
        }
        let scheme = match url.scheme() {
            "ws" | "http" => "http",
            "wss" | "https" => "https",
            _ => return Err("Expected a WebSocket or HTTP URL".into()),
        };
        if url.path() == "/" {
            url.set_path("/socket.io/");
        }
        if url
            .query_pairs()
            .any(|(key, _)| matches!(key.as_ref(), "transport" | "EIO" | "sid"))
        {
            return Err("Voyager manages the Engine.IO transport, EIO and sid parameters".into());
        }
        url.query_pairs_mut().append_pair("EIO", "4");
        let config = tls(options)?;
        if transport != "polling" {
            let mut ws = url.clone();
            ws.query_pairs_mut().append_pair("transport", "websocket");
            let request = websocket::upgrade(req, &mut ws, "")?;
            let connect = websocket::connect(request, config.clone());
            // Only retry the upgrade. Never replay a namespace login, an event,
            // a denied upgrade or a failed TLS negotiation through polling.
            let result = if transport == "websocket" {
                Some(connect.await)
            } else {
                let ms = req["timeoutMs"].as_u64().unwrap_or(30_000);
                tokio::time::timeout(Duration::from_millis((ms / 3).clamp(100, 3000)), connect)
                    .await
                    .ok()
            };
            match result {
                Some(Ok((socket, headers))) => {
                    let wire = Transport::WebSocket(Box::new(socket));
                    return Ok((
                        Self {
                            wire,
                            read_bytes: 0,
                        },
                        headers,
                    ));
                }
                Some(Err(Error::Http(response)))
                    if transport != "websocket"
                        && matches!(
                            response.status().as_u16(),
                            200 | 400 | 404 | 405 | 426 | 501 | 502
                        ) => {}
                Some(Err(error)) => return Err(websocket::describe(error)),
                None => {}
            }
        }
        url.set_scheme(scheme)
            .map_err(|_| "Invalid Socket.IO scheme")?;
        url.query_pairs_mut().append_pair("transport", "polling");
        let mut headers = websocket::custom_headers(req)?;
        headers.remove("content-type");
        let client = Client::builder()
            .use_preconfigured_tls((*config).clone())
            .default_headers(headers)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Cannot initialize Socket.IO polling")?;
        let wire = Transport::Polling(Box::new(Polling {
            client,
            url,
            packets: VecDeque::new(),
            pending: None,
            max_payload: MAX_FRAME,
        }));
        Ok((
            Self {
                wire,
                read_bytes: 0,
            },
            json!({}),
        ))
    }

    pub fn handshake(&mut self, data: &str) -> Result<Option<Duration>> {
        let open: Value = serde_json::from_str(data).map_err(|_| "Invalid Engine.IO handshake")?;
        let sid = text(&open, "sid")?;
        if sid.is_empty() || sid.len() > 1024 || sid.chars().any(char::is_control) {
            return Err("Invalid Engine.IO session ID".into());
        }
        if let Transport::Polling(poll) = &mut self.wire {
            poll.url.query_pairs_mut().append_pair("sid", sid);
            if let Some(size) = open["maxPayload"].as_u64() {
                poll.max_payload = size.min(MAX_FRAME as u64) as usize;
            }
        }
        // The server sets the heartbeat window. The enclosing request timeout
        // remains the upper bound, even if a peer advertises a very long ping.
        match (&open["pingInterval"], &open["pingTimeout"]) {
            (Value::Null, Value::Null) => Ok(None),
            (interval, timeout) => {
                let window = interval
                    .as_u64()
                    .zip(timeout.as_u64())
                    .and_then(|(i, t)| i.checked_add(t))
                    .filter(|n| *n > 0)
                    .ok_or("Invalid Engine.IO heartbeat")?;
                Ok(Some(Duration::from_millis(window.min(300_000))))
            }
        }
    }

    pub async fn next(&mut self) -> Result<Message> {
        loop {
            let message = match &mut self.wire {
                Transport::Polling(poll) => poll.next().await?,
                Transport::WebSocket(ws) => {
                    let message = ws
                        .next()
                        .await
                        .ok_or("Socket.IO disconnected")?
                        .map_err(|_| "Socket.IO WebSocket read failed")?;
                    match message {
                        Message::Ping(_) => {
                            ws.flush().await.map_err(|_| "WebSocket pong failed")?;
                            continue;
                        }
                        Message::Pong(_) | Message::Frame(_) => continue,
                        Message::Close(Some(ref frame))
                            if !matches!(u16::from(frame.code), 1000 | 1001) =>
                        {
                            return Err(format!(
                                "Socket.IO closed with code {}",
                                u16::from(frame.code)
                            ));
                        }
                        _ => message,
                    }
                }
            };
            self.read_bytes += message.len();
            if message.len() > MAX_PAYLOAD || self.read_bytes > MAX_TOTAL {
                return Err("Engine.IO stream exceeded the size limit".into());
            }
            return Ok(message);
        }
    }

    pub async fn send(&mut self, packet: String, binary: Option<Vec<u8>>) -> Result<()> {
        if packet.len() > MAX_PAYLOAD || packet.contains('\x1e') {
            return Err("Invalid or oversized Engine.IO packet".into());
        }
        match &mut self.wire {
            Transport::WebSocket(ws) => {
                ws.send(Message::text(packet))
                    .await
                    .map_err(|_| "Socket.IO send failed")?;
                if let Some(bytes) = binary {
                    ws.send(Message::binary(bytes))
                        .await
                        .map_err(|_| "Socket.IO binary send failed")?;
                }
                Ok(())
            }
            Transport::Polling(poll) => {
                let mut payload = packet;
                if let Some(bytes) = binary {
                    payload.push_str("\x1eb");
                    STANDARD.encode_string(bytes, &mut payload);
                }
                poll.post(payload).await
            }
        }
    }

    pub async fn close(&mut self, namespace: &str) {
        let disconnect = format!("41{namespace}");
        match &mut self.wire {
            Transport::WebSocket(ws) => {
                let _ = ws.send(Message::text(disconnect)).await;
                let _ = ws.as_mut().close(None).await;
            }
            Transport::Polling(poll) => {
                let _ = poll.post(format!("{disconnect}\x1e1")).await;
            }
        }
    }
}

impl Polling {
    async fn next(&mut self) -> Result<Message> {
        if self.packets.is_empty() {
            let pending = self
                .pending
                .get_or_insert_with(|| Box::pin(receive(self.client.get(self.url.clone()))));
            self.packets = pending.await?;
            self.pending = None;
        }
        self.packets
            .pop_front()
            .ok_or_else(|| "Empty Engine.IO response".into())
    }

    async fn post(&self, body: String) -> Result<()> {
        if body.len() > self.max_payload {
            return Err("Engine.IO payload exceeds the polling limit".into());
        }
        let request = self
            .client
            .post(self.url.clone())
            .header("content-type", "text/plain;charset=UTF-8")
            .body(body);
        if response(request).await? != "ok" {
            return Err("Engine.IO POST was not acknowledged".into());
        }
        Ok(())
    }
}

async fn response(request: RequestBuilder) -> Result<String> {
    let mut response = request
        .send()
        .await
        .map_err(|_| "Socket.IO polling failed")?;
    if response.status() != 200 {
        return Err(format!("Socket.IO polling refused ({})", response.status()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Cannot read Engine.IO response")?
    {
        if chunk.len() > MAX_FRAME - body.len() {
            return Err("Oversized Engine.IO polling response".into());
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| "Invalid Engine.IO response".into())
}

async fn receive(request: RequestBuilder) -> Result<VecDeque<Message>> {
    let mut packets = VecDeque::new();
    for frame in response(request).await?.split('\x1e') {
        if frame.is_empty() || packets.len() >= 1024 {
            return Err("Invalid Engine.IO packet batch".into());
        }
        let message = if let Some(encoded) = frame.strip_prefix('b') {
            Message::binary(
                STANDARD
                    .decode(encoded)
                    .map_err(|_| "Invalid Engine.IO binary packet")?,
            )
        } else {
            Message::text(frame.to_owned())
        };
        packets.push_back(message);
    }
    Ok(packets)
}
