//! HTTP/1 delivery inbox. No DNS, forwarding, shared port, or persistent daemon.
//! Each connection gets one request and a bounded time to finish.
use super::{MAX_MESSAGES, MAX_PAYLOAD, Result, Session, TICK, number, text};
use hmac::{Hmac, Mac};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header::{HOST, HeaderMap, HeaderName, ORIGIN},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sha2::Sha256;
use std::{
    cell::{Cell, RefCell},
    convert::Infallible,
    net::Ipv4Addr,
    sync::mpsc::Receiver,
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::Url;

type Signature = Hmac<Sha256>;
type Reply = Response<Full<Bytes>>;

struct Inbox<'a> {
    path: &'a str,
    method: String,
    hosts: [String; 2],
    signature_header: HeaderName,
    mac: Option<Signature>,
    status: StatusCode,
    body: Bytes,
}

pub(super) fn listener_port(req: &Value, url: &Url) -> Result<u16> {
    let port = url
        .port()
        .ok_or("Listener URL needs port 0 or a port from 1024 to 65535")?;
    let raw = text(req, "url")?;
    let authority = raw
        .split_once("://")
        .map(|(_, rest)| rest.split('/').next().unwrap_or_default())
        .unwrap_or_default();
    if url.scheme() != "http"
        || url.query().is_some()
        || (port != 0 && port < 1024)
        || !hosts(port)
            .iter()
            .any(|name| authority.eq_ignore_ascii_case(name))
    {
        return Err(
            "Expected http://127.0.0.1:0/path or http://localhost:port/path (port 0 or 1024–65535)"
                .into(),
        );
    }
    Ok(port)
}

pub(super) async fn run(req: &Value, url: Url, session: &mut Session<'_>) -> Result<Value> {
    let port = listener_port(req, &url)?;
    if req["headers"]
        .as_object()
        .is_some_and(|headers| !headers.is_empty())
    {
        return Err(
            "Configure webhook signatures in options and leave outgoing headers empty".into(),
        );
    }
    let opts = &req["options"];
    let method = match text(req, "method")?.to_ascii_uppercase().as_str() {
        "" => "POST".into(),
        name @ ("GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "ANY") => name.to_owned(),
        _ => return Err("Unsupported webhook method".into()),
    };
    let code = number(opts, "responseStatus", 200, 599)? as u16;
    let body = text(req, "body")?;
    if code < 200 || (matches!(code, 204 | 205 | 304) && !body.is_empty()) {
        return Err("Invalid webhook response status or body".into());
    }
    let secret = text(opts, "hmacSecret")?;
    if !opts["requireSignature"].is_null() && !opts["requireSignature"].is_boolean() {
        return Err("requireSignature must be a boolean".into());
    }
    let mac = if secret.is_empty() {
        if opts["requireSignature"] == true {
            return Err("Enter the HMAC secret to verify webhook signatures".into());
        }
        None
    } else {
        Some(Signature::new_from_slice(secret.as_bytes()).map_err(|_| "Invalid HMAC secret")?)
    };
    let signature_header = match text(opts, "signatureHeader")? {
        "" => HeaderName::from_static("x-hub-signature-256"),
        name => {
            HeaderName::from_bytes(name.as_bytes()).map_err(|_| "Invalid signature header name")?
        }
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|e| format!("Cannot open the local webhook port ({})", e.kind()))?;
    let port = listener
        .local_addr()
        .map_err(|_| "Missing local address")?
        .port();
    let inbox = Inbox {
        path: url.path(),
        method,
        hosts: hosts(port),
        signature_header,
        mac,
        status: StatusCode::from_u16(code).map_err(|_| "Invalid webhook response status")?,
        body: Bytes::copy_from_slice(body.as_bytes()),
    };
    let address = format!("http://{}{}", inbox.hosts[0], inbox.path);
    (session.emit)(json!({"kind":"connected", "body":address, "url":address,
        "elapsedMs":session.start.elapsed().as_millis()}));
    let input = session.input;
    for _ in 0..MAX_MESSAGES * 2 {
        let (socket, peer) = tokio::select! {
            result = finish(input) => {
                result?;
                break;
            }
            accepted = listener.accept() => accepted.map_err(|_| "Webhook accept failed")?,
        };
        if peer.ip() == Ipv4Addr::LOCALHOST && inbox.serve(socket, session).await? {
            break;
        }
    }
    let headers = session.last["headers"].take();
    let mut reply = session.reply(
        200,
        "Stopped",
        if headers.is_null() {
            json!({})
        } else {
            headers
        },
    );
    reply["url"] = json!(address);
    Ok(reply)
}

pub(super) fn hosts(port: u16) -> [String; 2] {
    [format!("127.0.0.1:{port}"), format!("localhost:{port}")]
}

pub(super) async fn finish(input: &Receiver<Value>) -> Result<()> {
    loop {
        if let Ok(command) = input.try_recv() {
            return if command["action"] == "finish" {
                Ok(())
            } else {
                Err("Unsupported listener command".into())
            };
        }
        tokio::time::sleep(TICK).await;
    }
}

impl Inbox<'_> {
    async fn serve(&self, stream: TcpStream, session: &mut Session<'_>) -> Result<bool> {
        let input = session.input;
        // Hyper's service takes &self. This session is single-threaded and
        // keep-alive is off, so only one synchronous event can be emitted.
        let session = RefCell::new(session);
        let outcome = Cell::new(Ok(false));
        let service = service_fn(|request| async {
            let response = match self.receive(request).await {
                Err(status) => reply(status, Bytes::new()),
                Ok((body, metadata)) => {
                    let result = session.borrow_mut().message(&body, false, metadata);
                    let ok = result.is_ok();
                    outcome.set(result);
                    if ok {
                        reply(self.status, self.body.clone())
                    } else {
                        reply(StatusCode::PAYLOAD_TOO_LARGE, Bytes::new())
                    }
                }
            };
            Ok::<_, Infallible>(response)
        });
        let connection = http1::Builder::new()
            .keep_alive(false)
            .max_headers(64)
            .max_buf_size(32 * 1024)
            .serve_connection(TokioIo::new(stream), service);
        tokio::pin!(connection);
        tokio::select! {
            // Invalid HTTP and stalled peers affect only their own socket.
            _ = timeout(Duration::from_secs(3), &mut connection) => {}
            result = finish(input) => {
                result?;
                connection.as_mut().graceful_shutdown();
                let _ = timeout(Duration::from_millis(250), &mut connection).await;
                return outcome.replace(Ok(false)).map(|_| true);
            }
        }
        outcome.replace(Ok(false))
    }

    async fn receive(
        &self,
        request: Request<Incoming>,
    ) -> std::result::Result<(Bytes, Value), StatusCode> {
        let (head, stream) = request.into_parts();
        let host = head
            .headers
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if head.uri.authority().is_some()
            || head.headers.get_all(HOST).iter().count() != 1
            || !self
                .hosts
                .iter()
                .any(|name| host.eq_ignore_ascii_case(name))
            || head
                .headers
                .get_all(ORIGIN)
                .iter()
                .any(|origin| origin != format!("http://{host}").as_str())
        {
            return Err(StatusCode::FORBIDDEN);
        }
        if head.uri.path() != self.path {
            return Err(StatusCode::NOT_FOUND);
        }
        if !(self.method == "ANY" || head.method.as_str() == self.method)
            || !matches!(
                head.method.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE"
            )
        {
            return Err(StatusCode::METHOD_NOT_ALLOWED);
        }
        if head
            .headers
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .is_some_and(|length| length > MAX_PAYLOAD as u64)
        {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let body = Limited::new(stream, MAX_PAYLOAD)
            .collect()
            .await
            .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?
            .to_bytes();
        if let Some(mac) = &self.mac
            && !self.valid_signature(mac.clone(), &head.headers, &body)
        {
            return Err(StatusCode::UNAUTHORIZED);
        }
        // Display header names for debugging. Keep only a small set of values
        // because custom authentication headers can have arbitrary names.
        let mut headers = json!({});
        for (key, value) in &head.headers {
            let name = key.as_str();
            headers[name] = if *key != self.signature_header
                && matches!(
                    name,
                    "host"
                        | "content-type"
                        | "content-length"
                        | "content-encoding"
                        | "accept"
                        | "user-agent"
                        | "x-github-event"
                        | "x-github-delivery"
                        | "x-request-id"
                ) {
                json!(value.to_str().unwrap_or("[binary]"))
            } else {
                json!("[redacted]")
            };
        }
        Ok((
            body,
            json!({"method":head.method.as_str(),"path":self.path,"headers":headers,
            "signatureVerified":self.mac.is_some(),"responseStatus":self.status.as_u16()}),
        ))
    }

    fn valid_signature(&self, mut mac: Signature, headers: &HeaderMap, body: &[u8]) -> bool {
        let mut values = headers.get_all(&self.signature_header).iter();
        let Some(value) = values.next().and_then(|v| v.to_str().ok()) else {
            return false;
        };
        let tag = value.strip_prefix("sha256=").unwrap_or(value);
        let mut digest = [0; 32];
        if values.next().is_some() || hex::decode_to_slice(tag, &mut digest).is_err() {
            return false;
        }
        mac.update(body);
        mac.verify_slice(&digest).is_ok()
    }
}

fn reply(status: StatusCode, bytes: Bytes) -> Reply {
    let mut response = Response::new(Full::new(bytes));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        hyper::header::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(
        "cache-control",
        hyper::header::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        "x-content-type-options",
        hyper::header::HeaderValue::from_static("nosniff"),
    );
    response
}
