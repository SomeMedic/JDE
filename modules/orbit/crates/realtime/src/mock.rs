//! Loopback-only static examples. No upstream forwarding, captured request
//! bodies, credentials, scripts or file access.
use super::{MAX_MESSAGES, MAX_PAYLOAD, Result, Session, number, text, webhook};
use futures_util::{StreamExt, stream::FuturesUnordered};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode, Uri,
    body::{Bytes, Incoming},
    header::{HOST, HeaderMap, HeaderName, HeaderValue, ORIGIN},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use std::{cell::Cell, convert::Infallible, net::Ipv4Addr, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};
use url::Url;

const IO_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_DELAY_MS: u64 = 30_000;

struct Example<'a> {
    name: &'a str,
    id: &'a str,
    match_body: Option<&'a str>,
    match_headers: HeaderMap,
    method: String,
    target: Uri,
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
    delay: u64,
}

fn response_headers(raw: &Value) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    if !raw.is_null() {
        let mut size = 0;
        for (key, value) in raw
            .as_object()
            .ok_or("Expected example headers as an object")?
        {
            let value = value.as_str().ok_or("Example headers must be strings")?;
            size += key.len() + value.len();
            if headers.len() >= 64 || size > 16 * 1024 {
                return Err("Too many or oversized example headers".into());
            }
            let key =
                HeaderName::from_bytes(key.as_bytes()).map_err(|_| "Invalid example header")?;
            if matches!(
                key.as_str(),
                "connection"
                    | "transfer-encoding"
                    | "content-length"
                    | "upgrade"
                    | "te"
                    | "trailer"
                    | "host"
                    | "proxy-authorization"
                    | "authorization"
                    | "cookie"
                    | "set-cookie"
                    | "x-api-key"
                    | "proxy-authenticate"
                    | "clear-site-data"
                    | "refresh"
                    | "alt-svc"
            ) || key.as_str().starts_with("access-control-")
            {
                return Err(
                    "Remove authentication, CORS and connection headers from the example".into(),
                );
            }
            let value = HeaderValue::from_str(value).map_err(|_| "Invalid example header value")?;
            if headers.insert(key, value).is_some() {
                return Err("Duplicate example header".into());
            }
        }
    }
    headers
        .entry("content-type")
        .or_insert(HeaderValue::from_static("text/plain; charset=utf-8"));
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    Ok(headers)
}

impl<'a> Example<'a> {
    fn parse(value: &'a Value, base: &str) -> Result<Self> {
        let name = text(value, "name")?;
        if name.trim().is_empty()
            || name.trim() != name
            || name.chars().count() > 128
            || name.chars().any(char::is_control)
        {
            return Err("Provide an example name up to 128 characters".into());
        }
        let method = text(value, "method")?.to_ascii_uppercase();
        if !matches!(
            method.as_str(),
            "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
        ) {
            return Err("Unsupported mock method".into());
        }
        let path = text(value, "path")?;
        if !path.starts_with('/')
            || path.starts_with("//")
            || path.len() > 4096
            || path.contains(['#', '\\'])
        {
            return Err("Expected an example path beginning with /".into());
        }
        let target = format!("{base}{path}")
            .parse::<Uri>()
            .map_err(|_| "Invalid example path")?;
        let status = number(value, "status", 200, 599)? as u16;
        let body = text(value, "body")?;
        if status < 200
            || (matches!(status, 204 | 205 | 304) && !body.is_empty())
            || body.len() > MAX_PAYLOAD
        {
            return Err("Invalid example status or body (maximum 256 KiB)".into());
        }
        let id = text(value, "id")?;
        if id.len() > 512 || id.chars().any(char::is_control) {
            return Err("Invalid response ID".into());
        }
        let match_body = value
            .get("matchBody")
            .map(|v| {
                v.as_str()
                    .filter(|s| s.len() <= MAX_PAYLOAD)
                    .ok_or("Expected a text request body of at most 256 KiB")
            })
            .transpose()?;
        let mut match_headers = HeaderMap::new();
        if let Some(raw) = value.get("matchHeaders") {
            let map = raw.as_object().ok_or("Invalid matching headers")?;
            if map.len() > 16 {
                return Err("Too many matching headers".into());
            }
            for (key, value) in map {
                let key = HeaderName::from_bytes(key.as_bytes())
                    .map_err(|_| "Invalid matching header")?;
                let value = value
                    .as_str()
                    .filter(|s| s.len() <= 1024)
                    .ok_or("Invalid matching header value")?;
                if key.as_str().starts_with("x-mock-")
                    || ["cookie", "token", "key", "auth", "secret", "password"]
                        .iter()
                        .any(|k| key.as_str().contains(k))
                    || match_headers
                        .insert(
                            key,
                            HeaderValue::from_str(value)
                                .map_err(|_| "Invalid matching header value")?,
                        )
                        .is_some()
                {
                    return Err("Remove duplicate, sensitive or control headers".into());
                }
            }
        }
        Ok(Self {
            name,
            id,
            match_body,
            match_headers,
            method,
            target,
            status: StatusCode::from_u16(status).map_err(|_| "Invalid example status")?,
            headers: response_headers(&value["headers"])?,
            body: Bytes::copy_from_slice(body.as_bytes()),
            delay: number(value, "delayMs", 0, MAX_DELAY_MS)?,
        })
    }
}

struct Server<'a> {
    hosts: [String; 2],
    examples: Vec<Example<'a>>,
}

// Match whole segments only. A literal route always wins over a parameter.
fn parameters(pattern: &str, path: &str) -> Option<usize> {
    let mut parts = path.split('/');
    let mut count = 0;
    for token in pattern.split('/') {
        let actual = parts.next()?;
        if token.starts_with(':') && token.len() > 1 && !actual.is_empty() {
            count += 1;
        } else if token != actual {
            return None;
        }
    }
    parts.next().is_none().then_some(count)
}

fn query_pairs(query: &str) -> Vec<(std::borrow::Cow<'_, str>, std::borrow::Cow<'_, str>)> {
    let mut pairs = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
    pairs.sort_unstable();
    pairs
}

impl Server<'_> {
    async fn lookup(
        &self,
        req: Request<Incoming>,
    ) -> std::result::Result<&Example<'_>, StatusCode> {
        let (head, stream) = req.into_parts();
        let host = head
            .headers
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if head.uri.authority().is_some()
            || head.headers.get_all(HOST).iter().count() != 1
            || !self.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
            || head
                .headers
                .get_all(ORIGIN)
                .iter()
                .any(|v| v != format!("http://{host}").as_str())
        {
            return Err(StatusCode::FORBIDDEN);
        }
        let selector = |key| {
            let mut values = head.headers.get_all(key).iter();
            let value = values.next().map(|v| v.as_bytes());
            if values.next().is_some() || value == Some(&[][..]) {
                Err(StatusCode::BAD_REQUEST)
            } else {
                Ok(value)
            }
        };
        let selected = selector("x-mock-response-name")?;
        let id = selector("x-mock-response-id")?;
        let code = selector("x-mock-response-code")?
            .map(|v| StatusCode::from_bytes(v).map_err(|_| StatusCode::BAD_REQUEST))
            .transpose()?;
        if head
            .headers
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .is_some_and(|len| len > MAX_PAYLOAD as u64)
        {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let body = timeout(IO_TIMEOUT, Limited::new(stream, MAX_PAYLOAD).collect())
            .await
            .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
            .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?
            .to_bytes();
        let query = head.uri.query().map(query_pairs);
        let json = std::cell::OnceCell::new();
        self.examples
            .iter()
            .filter(|e| {
                e.method == head.method.as_str()
                    && code.is_none_or(|status| status == e.status)
                    && id.is_none_or(|key| key == e.id.as_bytes())
                    && selected.is_none_or(|name| e.name.as_bytes() == name)
                    && e.target
                        .query()
                        .is_none_or(|q| Some(query_pairs(q)) == query)
                    && e.match_headers.iter().all(|(k, v)| {
                        head.headers.get(k) == Some(v)
                            && head.headers.get_all(k).iter().count() == 1
                    })
                    && e.match_body.is_none_or(|expected| {
                        expected.as_bytes() == body.as_ref()
                            || json
                                .get_or_init(|| serde_json::from_slice::<Value>(&body).ok())
                                .as_ref()
                                .is_some_and(|v| {
                                    serde_json::from_str::<Value>(expected).as_ref().ok() == Some(v)
                                })
                    })
            })
            .filter_map(|e| Some((parameters(e.target.path(), head.uri.path())?, e)))
            .min_by_key(|(count, e)| {
                (
                    *count,
                    e.target.query().is_none(),
                    e.match_body.is_none(),
                    std::cmp::Reverse(e.match_headers.len()),
                )
            })
            .map(|(_, e)| e)
            .ok_or(StatusCode::NOT_FOUND)
    }

    async fn handle(&self, stream: TcpStream) -> Option<Value> {
        let event = Cell::new(None);
        let service = service_fn(|request: Request<Incoming>| async {
            let method = request.method().clone();
            let matched = self.lookup(request).await;
            let (mut response, name, path, delay) = match matched {
                Ok(example) => {
                    if example.delay > 0 {
                        sleep(Duration::from_millis(example.delay)).await;
                    }
                    let mut reply = Response::new(Full::new(example.body.clone()));
                    *reply.status_mut() = example.status;
                    *reply.headers_mut() = example.headers.clone();
                    (
                        reply,
                        Some(example.name),
                        Some(example.target.path()),
                        example.delay,
                    )
                }
                Err(status) => {
                    let mut reply = Response::new(Full::new(Bytes::new()));
                    *reply.status_mut() = status;
                    (reply, None, None, 0)
                }
            };
            // Events contain only configured routes, never incoming query strings or credentials.
            if method == hyper::Method::HEAD {
                *response.body_mut() = Full::new(Bytes::new());
            }
            event.set(Some(
                json!({"method":method.as_str(), "path":path, "status":response.status().as_u16(),
                "name":name, "delayMs":delay}),
            ));
            Ok::<_, Infallible>(response)
        });
        let connection = http1::Builder::new()
            .keep_alive(false)
            .max_headers(64)
            .max_buf_size(32 * 1024)
            .timer(TokioTimer::new())
            .header_read_timeout(IO_TIMEOUT)
            .serve_connection(TokioIo::new(stream), service);
        let _ = timeout(
            Duration::from_millis(MAX_DELAY_MS) + IO_TIMEOUT * 3,
            connection,
        )
        .await;
        event.take()
    }
}

pub(super) async fn serve(req: &Value, url: Url, session: &mut Session<'_>) -> Result<Value> {
    let port = webhook::listener_port(req, &url)?;
    if req["headers"].as_object().is_some_and(|h| !h.is_empty())
        || !req["aws"].is_null()
        || !text(req, "connection")?.is_empty()
    {
        return Err("Mock listeners cannot use outgoing headers or credentials".into());
    }
    let base = url.path().trim_end_matches('/');
    let examples = req["options"]["examples"]
        .as_array()
        .filter(|v| (1..=64).contains(&v.len()))
        .ok_or("Provide 1 to 64 response examples")?
        .iter()
        .map(|e| Example::parse(e, base))
        .collect::<Result<Vec<_>>>()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|e| format!("Cannot open the local mock port ({})", e.kind()))?;
    let port = listener
        .local_addr()
        .map_err(|_| "Missing local address")?
        .port();
    let server = Server {
        hosts: webhook::hosts(port),
        examples,
    };
    let address = format!("http://{}{base}", server.hosts[0]);
    (session.emit)(json!({"kind":"connected", "body":address, "url":address,
        "elapsedMs":session.start.elapsed().as_millis()}));

    // Delay on one response must not block other examples or stopping the server.
    let mut pending = FuturesUnordered::new();
    let finish = webhook::finish(session.input);
    tokio::pin!(finish);
    let limit = if session.limit == 0 {
        MAX_MESSAGES
    } else {
        session.limit
    };
    let mut accepts = 0;
    while session.count < limit && accepts < MAX_MESSAGES * 2 {
        tokio::select! {
            biased;
            result = &mut finish => { result?; break; }
            message = pending.next(), if !pending.is_empty() => {
                if let Some(Some(event)) = message {
                    let body = serde_json::to_vec::<Value>(&event).map_err(|_| "Invalid mock event")?;
                    session.message(&body, false, json!({"responseStatus":event["status"],"name":event["name"]}))?;
                }
            }
            result = listener.accept(), if pending.len() < 8 && session.count + (pending.len() as u64) < limit => {
                accepts += 1;
                let (stream, peer) = result.map_err(|_| "Mock accept failed")?;
                if peer.ip() == Ipv4Addr::LOCALHOST { pending.push(server.handle(stream)); }
            }
        }
    }
    let mut reply = session.reply(200, "Stopped", json!({}));
    reply["url"] = json!(address);
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpStream,
        sync::{atomic::AtomicBool, mpsc},
        thread,
        time::Instant,
    };

    fn request(examples: Value, count: usize) -> Value {
        json!({"protocol":"mock","url":"http://localhost:0/v1","timeoutMs":4000,
            "options":{"maxMessages":count,"examples":examples}})
    }

    fn with_server(
        request: Value,
        check: impl FnOnce(&str, mpsc::Sender<Value>),
    ) -> (Value, Vec<Value>) {
        let (connected, address) = mpsc::channel();
        let (commands, input) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut messages = vec![];
            let result = crate::run(&request, &AtomicBool::new(false), &input, &mut |event| {
                if event["kind"] == "connected" {
                    let url = Url::parse(event["url"].as_str().unwrap()).unwrap();
                    assert_eq!(url.path(), "/v1");
                    assert_eq!(url.host_str(), Some("127.0.0.1"));
                    connected
                        .send(format!("127.0.0.1:{}", url.port().unwrap()))
                        .unwrap();
                } else {
                    messages.push(event);
                }
            });
            (result.unwrap(), messages)
        });
        let addr = address.recv_timeout(IO_TIMEOUT).unwrap();
        check(&addr, commands);
        let result = worker.join().unwrap();
        assert!(TcpStream::connect(&addr).is_err());
        result
    }

    fn connect(addr: &str, target: &str, headers: &str) -> TcpStream {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        write!(stream, "{target} HTTP/1.1\r\nHost: {addr}\r\n{headers}\r\n").unwrap();
        stream
    }

    fn read(mut socket: TcpStream) -> String {
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        response
    }

    #[test]
    fn response_selection_handles_parameters_ids_codes_headers_and_json() {
        let req = request(
            json!([
                {"id":"a","name":"fallback","method":"POST","path":"/items/:id","body":"any"},
                {"name":"one","method":"POST","path":"/items/1","body":"exact"},
                {"id":"b","name":"body","method":"POST","path":"/items/:id?a=1&b=2","status":201,
                 "matchBody":"{\"a\":2,\"b\":3}","matchHeaders":{"X-Mode":"fast"},"body":"created"}
            ]),
            5,
        );
        let (_, events) = with_server(req, |addr, _| {
            assert!(read(connect(addr, "POST /v1/items/1", "")).ends_with("exact"));
            assert!(
                read(connect(
                    addr,
                    "POST /v1/items/2",
                    "X-Mock-Response-Id: a\r\n"
                ))
                .ends_with("any")
            );
            assert!(
                read(connect(
                    addr,
                    "POST /v1/items/2",
                    "X-Mock-Response-Code: 404\r\n"
                ))
                .starts_with("HTTP/1.1 404")
            );
            for (mode, answer) in [("fast", "created"), ("slow", "any")] {
                let mut post = connect(
                    addr,
                    "POST /v1/items/2?b=2&a=1",
                    &format!("X-Mode: {mode}\r\nContent-Length: 13\r\n"),
                );
                post.write_all(br#"{"b":3,"a":2}"#).unwrap();
                assert!(read(post).ends_with(answer));
            }
        });
        assert!(!json!(events).to_string().contains("fast"));
    }

    #[test]
    fn loopback_routes_named_examples_delays_and_status_without_capturing_inputs() {
        let req = request(
            json!([
                {"name":"standard","method":"GET","path":"/items","status":200,
                    "headers":{"Content-Type":"application/json","X-Mock-ID":"route1"},"body":"[1,2]"},
                {"name":"empty","method":"GET","path":"/items","status":204},
                {"name":"error","method":"GET","path":"/items?test=1","status":503,"body":"later","delayMs":80},
                {"name":"created","method":"POST","path":"/items","status":201,"body":"added"}
            ]),
            6,
        );
        let (reply, messages) = with_server(req, |addr, _| {
            let start = Instant::now();
            let slow = connect(addr, "GET /v1/items?test=1", "");
            let normal = read(connect(
                addr,
                "GET /v1/items?key=private",
                "Authorization: Bearer private\r\n",
            ));
            assert!(normal.starts_with("HTTP/1.1 200"));
            assert!(normal.contains("x-mock-id: route1"));
            assert!(normal.contains("content-type: application/json"));
            assert!(normal.ends_with("[1,2]"));
            let delayed = read(slow);
            assert!(delayed.starts_with("HTTP/1.1 503"));
            assert!(delayed.ends_with("later"));
            assert!(start.elapsed() >= Duration::from_millis(80));
            assert!(
                read(connect(
                    addr,
                    "GET /v1/items",
                    "X-Mock-Response-Name: empty\r\n"
                ))
                .starts_with("HTTP/1.1 204")
            );
            assert!(
                read(connect(
                    addr,
                    "GET /v1/items",
                    "X-Mock-Response-Name: private\r\n"
                ))
                .starts_with("HTTP/1.1 404")
            );
            assert!(read(connect(addr, "GET /items", "")).starts_with("HTTP/1.1 404"));
            let mut post = connect(addr, "POST /v1/items", "Content-Length: 7\r\n");
            post.write_all(b"private").unwrap();
            assert!(read(post).ends_with("added"));
        });
        assert_eq!(reply["messages"], 6);
        assert_eq!(messages.len(), 6);
        assert!(messages.iter().any(|e| e["name"] == "standard"));
        assert!(messages.iter().any(|e| e["responseStatus"] == 503));
        assert_eq!(messages[5]["name"], "created");
        assert!(!json!(messages).to_string().contains("private"));
    }

    #[test]
    fn loopback_rejects_foreign_hosts_origins_and_oversize_uploads() {
        let req = request(json!([{"name":"ok","method":"GET","path":"/"}]), 4);
        with_server(req, |addr, _| {
            let mut foreign = TcpStream::connect(addr).unwrap();
            foreign.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
            write!(foreign, "GET /v1/ HTTP/1.1\r\nHost: foreign.test\r\n\r\n").unwrap();
            assert!(read(foreign).starts_with("HTTP/1.1 403"));
            assert!(
                read(connect(addr, "GET /v1/", "Origin: http://foreign.test\r\n"))
                    .starts_with("HTTP/1.1 403")
            );
            assert!(
                read(connect(addr, "GET http://foreign.test/v1/", "")).starts_with("HTTP/1.1 403")
            );
            assert!(
                read(connect(addr, "POST /v1/", "Content-Length: 9000000\r\n"))
                    .starts_with("HTTP/1.1 413")
            );
        });
    }

    #[test]
    fn finish_interrupts_delays_and_slow_clients() {
        let req = request(
            json!([{"name":"slow","method":"GET","path":"/","delayMs":30000},
                   {"name":"fast","method":"GET","path":"/now","body":"ready"}]),
            0,
        );
        let (reply, _) = with_server(req, |addr, commands| {
            let _slow = connect(addr, "GET /v1/", "");
            let _idle = TcpStream::connect(addr).unwrap();
            assert!(read(connect(addr, "GET /v1/now", "")).ends_with("ready"));
            commands.send(json!({"action":"finish"})).unwrap();
        });
        assert_eq!(reply["messages"], 1);
        assert_eq!(reply["status"], 200);
    }

    #[test]
    fn bad_listener_or_response_fails_before_binding() {
        let valid = json!({"name":"example","method":"GET","path":"/"});
        let rejected = |req: Value| {
            let (_, input) = mpsc::channel();
            assert!(
                crate::run(&req, &AtomicBool::new(false), &input, &mut |_| panic!(
                    "unexpected listener"
                ))
                .is_err()
            );
        };
        for url in [
            "http://0.0.0.0:0",
            "http://[::]:0",
            "http://127.1:0",
            "http://127.0.0.1:80",
            "http://user@localhost:0",
            "https://localhost:1234",
        ] {
            let mut req = request(json!([valid]), 1);
            req["url"] = json!(url);
            rejected(req);
        }
        for patch in [
            json!({"path":"http://foreign.test/"}),
            json!({"method":"CONNECT"}),
            json!({"delayMs":30001}),
            json!({"status":101}),
            json!({"status":204,"body":"forbidden"}),
            json!({"headers":{"Set-Cookie":"id=1"}}),
            json!({"headers":{"X-A":"a\r\nX-B: b"}}),
            json!({"headers":{"Content-Length":"1"}}),
        ] {
            let mut example = valid.clone();
            example
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            rejected(request(json!([example]), 1));
        }
    }
}
