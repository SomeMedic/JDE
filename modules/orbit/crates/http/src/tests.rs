//! Loopback wire tests. No credentials, external service, or workspace files.
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, mpsc};
use std::thread;

#[path = "auth_tests.rs"]
mod auth_tests;
#[path = "mcp/wire.rs"]
mod mcp_wire;

fn server() -> (String, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/api", listener.local_addr().unwrap());
    (url, listener)
}

struct Request {
    line: String,
    headers: String,
    body: String,
}

fn request(stream: impl Read) -> Request {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut headers = String::new();
    reader.read_line(&mut line).unwrap();
    let mut length = 0;
    loop {
        let mut row = String::new();
        assert_ne!(reader.read_line(&mut row).unwrap(), 0);
        if row == "\r\n" {
            break;
        }
        let row = row.to_ascii_lowercase();
        if let Some(size) = row.strip_prefix("content-length: ") {
            length = size.trim().parse().unwrap();
        }
        headers.push_str(&row);
    }
    let mut data = vec![0; length];
    reader.read_exact(&mut data).unwrap();
    Request {
        line,
        headers,
        body: String::from_utf8(data).unwrap(),
    }
}

fn accept(listener: &TcpListener) -> (TcpStream, Request) {
    let (stream, _) = listener.accept().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let data = request(&stream);
    (stream, data)
}

fn respond(mut writer: impl Write, status: &str, headers: &str, body: &[u8]) {
    write!(
        writer,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    )
    .unwrap();
    writer.write_all(body).unwrap();
}

fn perform(req: &Value) -> Result<Value> {
    run(
        req,
        &AtomicBool::new(false),
        &mpsc::channel().1,
        &mut |_| {},
    )
}

fn exchange(
    mut req: Value,
    status: &'static str,
    headers: &'static str,
    body: &'static [u8],
) -> (Request, Value, Vec<Value>) {
    let (url, listener) = server();
    req["url"] = json!(format!("{url}?start=1"));
    let handle = thread::spawn(move || {
        let (stream, incoming) = accept(&listener);
        respond(stream, status, headers, body);
        incoming
    });
    let mut events = vec![];
    let result = run(
        &req,
        &AtomicBool::new(false),
        &mpsc::channel().1,
        &mut |event| events.push(event),
    )
    .unwrap();
    (handle.join().unwrap(), result, events)
}

#[test]
fn http_auth_query_cookies_http_status_and_binary() {
    let req = json!({"method":"PATCH","headers":{"X-Test":"Orbit"},"options":{"bodyType":"json","auth":{"type":"basic","username":"a","password":"b"}},"body":"{\"k\": 5}"});
    let (sent, res, _) = exchange(
        req,
        "422 Unprocessable Entity",
        "Set-Cookie: a=1; Path=/\r\nSet-Cookie: b=2\r\n",
        &[0xff, 0x00],
    );
    assert!(sent.line.starts_with("PATCH /api?start=1 HTTP/1.1"));
    assert!(sent.headers.contains("authorization: basic ytpi\r\n"));
    assert!(sent.headers.contains("x-test: orbit"));
    assert!(sent.headers.contains("content-type: application/json"));
    assert_eq!(sent.body, "{\"k\": 5}");
    assert_eq!(res["status"], 422);
    assert_eq!(res["cookies"], json!(["a=1; Path=/", "b=2"]));
    assert_eq!(res["encoding"], "base64");
    assert_eq!(res["body"], "/wA=");
    assert_eq!(res["bytes"], 2);
    assert!(res["timing"]["headersMs"].as_u64().unwrap() <= res["elapsedMs"].as_u64().unwrap());
}

#[test]
fn empty_json_get_and_form_encoding() {
    let req = json!({"options":{"bodyType":"json"}});
    let (sent, _, _) = exchange(req, "200 OK", "", b"");
    assert!(sent.line.starts_with("GET "));
    assert!(!sent.headers.contains("content-type"));
    let req = json!({"method":"POST","options":{"bodyType":"form"},"body":r#"{"a":"b & c"}"#});
    let (sent, _, _) = exchange(req, "200 OK", "", b"");
    assert!(sent.headers.contains("application/x-www-form-urlencoded"));
    assert_eq!(sent.body, "a=b+%26+c");
}

#[test]
fn multipart_memory_attachments_have_generated_boundaries() {
    let req = json!({
        "method":"POST", "headers":{"content-type":"multipart/form-data"}, "options":{"bodyType":"multipart"},
        "body":json!({"message":"hello","note":{"filename":"x.txt","contentType":"text/plain","base64":"YWJj"}}).to_string()
    });
    let (sent, _, _) = exchange(req, "201 Created", "", b"ok");
    assert!(sent.headers.contains("multipart/form-data; boundary="));
    assert!(sent.body.contains("filename=\"x.txt\""));
    assert!(sent.body.contains("hello"));
    assert!(sent.body.contains("\r\nabc\r\n"));
}

#[test]
fn soap_versions_and_graphql_variables() {
    for version in ["1.1", "1.2"] {
        let req = json!({"protocol":"soap", "options":{"soapVersion":version,"soapAction":"hello"}, "body":"<Envelope/>"});
        let (sent, _, _) = exchange(req, "200 OK", "", b"ok");
        assert!(sent.line.starts_with("POST "));
        assert_eq!(sent.body, "<Envelope/>");
        if version == "1.1" {
            assert!(sent.headers.contains("soapaction: \"hello\""));
            assert!(sent.headers.contains("text/xml"));
        } else {
            assert!(
                sent.headers
                    .contains("application/soap+xml; charset=utf-8; action=\"hello\"")
            );
        }
    }
    let req = json!({"protocol":"graphql","body":"query Info { item { id } }","options":{"variables":r#"{"n":3}"#,"operationName":"Info"}});
    let (sent, _, _) = exchange(req.clone(), "200 OK", "", b"{}");
    let payload: Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(payload["operationName"], "Info");
    assert_eq!(payload["variables"]["n"], 3);
    let mut query = req;
    query["method"] = json!("GET");
    let (sent, _, _) = exchange(query, "200 OK", "", b"{}");
    assert!(sent.line.contains("/api?start=1&"));
    assert!(sent.line.contains("variables=%7B%22n%22%3A3%7D"));
    assert!(sent.body.is_empty());
}

#[test]
fn ai_chat_and_provider_streams() {
    let req = json!({"protocol":"ai","body":"Hello","options":{"provider":"anthropic","model":"test","stream":true}});
    let (sent, res, events) = exchange(
        req,
        "200 OK",
        "Content-Type: text/event-stream; charset=utf-8\r\n",
        b"event: content_block_delta\ndata: {\"delta\":1}\n\nevent: message_stop\ndata: {}\n\n",
    );
    let sent_body: Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(sent_body["messages"][0]["content"], "Hello");
    assert_eq!(sent_body["stream"], true);
    assert!(sent.headers.contains("anthropic-version: 2023-06-01"));
    assert_eq!(events[0]["kind"], "connected");
    assert_eq!(events[1]["event"], "content_block_delta");
    assert_eq!(events[2]["event"], "message_stop");
    assert_eq!(res["body"], "{\"delta\":1}\n{}");
    let req = json!({"protocol":"ai","body":"{}","options":{"provider":"ollama"}});
    let (_, _, events) = exchange(
        req,
        "200 OK",
        "Content-Type: application/x-ndjson\r\n",
        b"{\"a\":1}\n{\"a\":2}",
    );
    assert_eq!(events[2]["body"], "{\"a\":2}");
}

#[test]
fn follow_same_origin_only_even_with_custom_credentials() {
    let (url, listener) = server();
    let (other, blocked) = server();
    let handle = thread::spawn(move || {
        let (s, first) = accept(&listener);
        assert!(first.headers.contains("x-api-key: sample"));
        respond(s, "302 Found", "Location: /next\r\n", b"");
        let (s, second) = accept(&listener);
        assert!(second.line.contains(" /next "));
        assert!(second.headers.contains("x-api-key: sample"));
        respond(
            s,
            "307 Temporary Redirect",
            &format!("Location: {other}\r\n"),
            b"",
        );
    });
    let result = perform(&json!({"url":url,"headers":{"x-api-key":"sample"},"options":{"followRedirects":true},"timeoutMs":3000})).unwrap();
    assert_eq!(result["status"], 307);
    handle.join().unwrap();
    blocked.set_nonblocking(true).unwrap();
    assert_eq!(
        blocked.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let (_, reply, _) = exchange(json!({}), "302 Found", "Location: /elsewhere\r\n", b"");
    assert_eq!(reply["status"], 302);
}

#[test]
fn invalid_inputs_are_rejected_without_leaking_secrets() {
    let reqs = [
        json!({"url":"file:///tmp/no"}),
        json!({"url":"http://a:test-secret@localhost"}),
        json!({"url":"http://localhost","headers":{"X-A":"test-secret\r\nExploit: x"}}),
        json!({"url":"http://localhost","headers":{"Content-Length":"5"}}),
        json!({"url":"http://localhost","options":{"unixSocket":"relative"}}),
        json!({"url":"http://localhost","options":{"bodyType":"multipart"},"body":r#"{"x":{"path":"test-secret"}}"#}),
        json!({"url":"http://localhost","body":"a".repeat(LIMIT + 1)}),
        json!({"url":"http://localhost","protocol":"mcp","options":{"transport":"stdio"}}),
    ];
    for req in reqs {
        let error = perform(&req).unwrap_err();
        assert!(
            !error.contains("test-secret") && !error.contains("connection failed"),
            "{error}"
        );
    }
    let (url, listener) = server();
    drop(listener);
    let error = perform(&json!({"url":format!("{url}?token=test-secret")})).unwrap_err();
    assert!(!error.contains("test-secret"));
}

#[test]
fn bound_response_while_reading() {
    let (url, listener) = server();
    let handle = thread::spawn(move || {
        let (mut stream, _) = accept(&listener);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
            .unwrap();
        let _ = stream.write_all(&vec![0; LIMIT + 1]);
    });
    assert!(
        perform(&json!({"url":url}))
            .unwrap_err()
            .contains("exceeds 512 KiB")
    );
    handle.join().unwrap();
}

#[test]
fn abort_while_waiting_for_headers_and_timeout() {
    for cancel_request in [true, false] {
        let (url, listener) = server();
        let flag = Arc::new(AtomicBool::new(false));
        let cancel = flag.clone();
        let handle = thread::spawn(move || {
            let (mut stream, _) = accept(&listener);
            if cancel_request {
                cancel.store(true, Ordering::Release);
            }
            assert_eq!(stream.read(&mut [0u8]).unwrap(), 0);
        });
        let result = run(
            &json!({"url":url, "timeoutMs":if cancel_request {3000} else {200}}),
            &flag,
            &mpsc::channel().1,
            &mut |_| {},
        );
        let error = result.unwrap_err();
        assert_eq!(
            error,
            if cancel_request {
                "Cancelled"
            } else {
                "HTTP request timed out"
            }
        );
        handle.join().unwrap();
    }
}

#[test]
fn sse_finish_preserves_received_events_and_closes_socket() {
    let (url, listener) = server();
    let handle = thread::spawn(move || {
        let (mut stream, sent) = accept(&listener);
        assert!(sent.headers.contains("accept: text/event-stream"));
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nid: 5\ndata: one\ndata: two\n\n").unwrap();
        assert_eq!(stream.read(&mut [0u8]).unwrap(), 0);
    });
    let (tx, rx) = mpsc::channel();
    let reply = run(
        &json!({"protocol":"sse","url":url,"timeoutMs":3000}),
        &AtomicBool::new(false),
        &rx,
        &mut |event| {
            if event["kind"] == "message" {
                assert_eq!(event["eventId"], "5");
                tx.send(json!({"action":"finish"})).unwrap();
            }
        },
    )
    .unwrap();
    assert_eq!(reply["body"], "one\ntwo");
    handle.join().unwrap();
}

#[cfg(unix)]
#[test]
fn http_over_unix_socket() {
    use std::os::unix::net::UnixListener;
    let path = format!("/tmp/jde-orbit-test-{}.sock", std::process::id());
    let listener = UnixListener::bind(&path).unwrap();
    let handle = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let sent = request(&stream);
        assert!(sent.line.starts_with("GET /ping "));
        respond(stream, "200 OK", "", b"pong");
    });
    let result = perform(
        &json!({"url":"http://localhost/ping","options":{"unixSocket":path},"timeoutMs":2000}),
    );
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap()["body"], "pong");
    handle.join().unwrap();
}

const INIT_RESULT: &str = r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"demo","version":"1"}}}"#;
const OP_RESULT: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#;

fn assert_rpc(sent: &Request, method: &str) {
    let rpc: Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(rpc["jsonrpc"], "2.0");
    assert_eq!(rpc["method"], method);
    assert!(
        sent.headers
            .contains("accept: application/json, text/event-stream")
    );
    if method == "notifications/initialized" {
        assert!(rpc.get("id").is_none());
    }
}

#[test]
fn mcp_streamable_negotiates_session_collects_stream_and_closes() {
    let (url, listener) = server();
    let handle = thread::spawn(move || {
        let (s, sent) = accept(&listener);
        assert_rpc(&sent, "initialize");
        assert!(!sent.headers.contains("mcp-session-id"));
        respond(
            s,
            "200 OK",
            "Content-Type: application/json\r\nMcp-Session-Id: disposable\r\n",
            INIT_RESULT.as_bytes(),
        );
        let (s, sent) = accept(&listener);
        assert_rpc(&sent, "notifications/initialized");
        assert!(sent.headers.contains("mcp-session-id: disposable"));
        assert!(sent.headers.contains("mcp-protocol-version: 2025-06-18"));
        respond(s, "202 Accepted", "", b"");
        let (s, sent) = accept(&listener);
        assert_rpc(&sent, "tools/list");
        assert!(sent.headers.contains("mcp-session-id: disposable"));
        let data = format!(
            "id: 42\ndata:\n\ndata: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}\n\ndata: {OP_RESULT}\n\n"
        );
        respond(
            s,
            "200 OK",
            "Content-Type: text/event-stream\r\n",
            data.as_bytes(),
        );
        let (s, sent) = accept(&listener);
        assert!(sent.line.starts_with("DELETE /api "));
        assert!(sent.headers.contains("mcp-session-id: disposable"));
        respond(s, "204 No Content", "", b"");
    });
    let mut events = vec![];
    let result = run(&json!({"protocol":"mcp", "url":url, "timeoutMs":3000, "body":r#"{"method":"tools/list"}"#}),&AtomicBool::new(false),&mpsc::channel().1,&mut |event| events.push(event)).unwrap();
    assert_eq!(result["body"], OP_RESULT);
    assert_eq!(events[0]["body"], "2025-06-18");
    assert!(
        events[1]["body"]
            .as_str()
            .unwrap()
            .contains("notifications/progress")
    );
    assert!(!result.to_string().contains("disposable"));
    handle.join().unwrap();
}

#[test]
fn mcp_sse_uses_announced_endpoint_and_reads_responses_from_original_stream() {
    let (url, listener) = server();
    let handle = thread::spawn(move || {
        let (mut stream, get) = accept(&listener);
        assert!(get.line.starts_with("GET /api "));
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: endpoint\ndata: /message?session=abc\n\n").unwrap();
        for method in ["initialize", "notifications/initialized", "tools/list"] {
            let (s, sent) = accept(&listener);
            assert!(sent.line.starts_with("POST /message?session=abc "));
            assert_rpc(&sent, method);
            respond(s, "202 Accepted", "", b"");
            if method == "notifications/initialized" {
                continue;
            }
            let rpc = if method == "initialize" {
                INIT_RESULT.replace("2025-06-18", "2024-11-05")
            } else {
                OP_RESULT.into()
            };
            write!(stream, "event: message\ndata: {rpc}\n\n").unwrap();
        }
    });
    let result = perform(
        &json!({"url":url,"protocol":"mcp","options":{"transport":"sse"},"timeoutMs":3000}),
    )
    .unwrap();
    assert_eq!(result["body"], OP_RESULT);
    assert_eq!(result["status"], 200);
    handle.join().unwrap();
}

#[test]
fn mcp_sse_does_not_forward_auth_to_another_origin() {
    let (url, listener) = server();
    let (other, blocked) = server();
    let handle = thread::spawn(move || {
        let (s, sent) = accept(&listener);
        assert!(sent.headers.contains("authorization: bearer sample"));
        respond(
            s,
            "200 OK",
            "Content-Type: text/event-stream\r\n",
            format!("event: endpoint\ndata: {other}\n\n").as_bytes(),
        );
    });
    let err = perform(&json!({"url":url,"protocol":"mcp","options":{"transport":"sse","auth":{"type":"bearer","token":"sample"}},"timeoutMs":3000})).unwrap_err();
    assert_eq!(err, "MCP endpoint changed origin");
    handle.join().unwrap();
    blocked.set_nonblocking(true).unwrap();
    assert_eq!(
        blocked.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn mcp_does_not_run_on_mismatched_response() {
    let (url, listener) = server();
    let handle = thread::spawn(move || {
        let (s, _) = accept(&listener);
        respond(
            s,
            "200 OK",
            "Content-Type: application/json\r\n",
            OP_RESULT.as_bytes(),
        );
    });
    let error = perform(&json!({"url":url,"protocol":"mcp","body":r#"{"method":"tools/call"}"#}))
        .unwrap_err();
    assert_eq!(error, "Mismatched MCP response ID");
    handle.join().unwrap();
}

#[test]
fn slow_mcp_session_cleanup_cannot_hide_a_completed_operation() {
    let (url, listener) = server();
    let handle = thread::spawn(move || {
        let (s, _) = accept(&listener);
        respond(
            s,
            "200 OK",
            "Content-Type: application/json\r\nMcp-Session-Id: disposable\r\n",
            INIT_RESULT.as_bytes(),
        );
        let (s, _) = accept(&listener);
        respond(s, "202 Accepted", "", b"");
        let (s, _) = accept(&listener);
        respond(
            s,
            "200 OK",
            "Content-Type: application/json\r\n",
            OP_RESULT.as_bytes(),
        );
        let (mut s, sent) = accept(&listener);
        assert!(sent.line.starts_with("DELETE "));
        assert_eq!(s.read(&mut [0u8]).unwrap(), 0);
    });
    let reply = perform(&json!({"url":url,"protocol":"mcp","timeoutMs":250})).unwrap();
    assert_eq!(reply["body"], OP_RESULT);
    handle.join().unwrap();
}

#[test]
fn jar_follows_redirects_across_requests_and_respects_opt_out_and_explicit_cookie() {
    let (url, listener) = server();
    let worker = thread::spawn(move || {
        let (stream, _) = accept(&listener);
        respond(
            stream,
            "302 Found",
            "Location: /api/page\r\nSet-Cookie: id=abc; HttpOnly; Path=/api\r\n",
            b"",
        );
        let (stream, sent) = accept(&listener);
        assert!(sent.headers.contains("cookie: id=abc"));
        respond(stream, "200 OK", "", b"");
        let (stream, sent) = accept(&listener);
        assert!(!sent.headers.contains("cookie:"));
        respond(
            stream,
            "200 OK",
            "Set-Cookie: id=ignore; Path=/api\r\n",
            b"",
        );
        let (stream, sent) = accept(&listener);
        assert!(sent.headers.contains("cookie: manual=1"));
        assert!(!sent.headers.contains("id=abc"));
        respond(stream, "200 OK", "", b"");
        let (stream, sent) = accept(&listener);
        assert!(sent.headers.contains("cookie: id=abc"));
        respond(
            stream,
            "200 OK",
            "Set-Cookie: id=deleted; Max-Age=0; Path=/api\r\n",
            b"",
        );
        let (stream, sent) = accept(&listener);
        assert!(!sent.headers.contains("cookie:"));
        respond(stream, "200 OK", "", b"");
    });
    let res = perform(&json!({"url":url,"options":{"followRedirects":true}})).unwrap();
    assert_eq!(res["status"], 200);
    perform(&json!({"url":url,"options":{"useCookies":false}})).unwrap();
    perform(&json!({"url":url,"headers":{"Cookie":"manual=1"}})).unwrap();
    perform(&json!({"url":url})).unwrap();
    perform(&json!({"url":url})).unwrap();
    worker.join().unwrap();
}

#[test]
fn proxy_receives_absolute_target_and_separate_auth() {
    let (url, listener) = server();
    let worker = thread::spawn(move || {
        let (stream, sent) = accept(&listener);
        assert_eq!(sent.line, "GET http://example.test/data HTTP/1.1\r\n");
        assert!(sent.headers.contains("proxy-authorization: basic ytpi\r\n"));
        assert!(!sent.headers.contains("\r\nauthorization:"));
        respond(stream, "200 OK", "", b"ok");
    });
    let res = perform(&json!({"url":"http://example.test/data","options":{
        "proxyUrl":url.strip_suffix("/api").unwrap(),"proxyUsername":"a","proxyPassword":"b","httpVersion":"1.1"
    }})).unwrap();
    assert_eq!(res["httpVersion"], "HTTP/1.1");
    worker.join().unwrap();
}

#[test]
fn invalid_transport_is_rejected_without_credentials() {
    for options in [
        json!({"proxyUrl":"https://name:hidden@example.test"}),
        json!({"proxyUrl":"ftp://example.test"}),
        json!({"proxyUrl":"http://example.test/path"}),
        json!({"proxyPassword":"hidden"}),
        json!({"proxyUrl":"https://example.test","unixSocket":"/tmp/test"}),
        json!({"caPem":"hidden"}),
        json!({"clientCert":"hidden"}),
        json!({"clientKey":"hidden"}),
        json!({"identityPem":"hidden","proxyUrl":"https://example.test"}),
        json!({"httpVersion":"3"}),
        json!({"useCookies":"false"}),
    ] {
        let err = request::Session::new(&json!({"url":"https://example.test","options":options}))
            .err()
            .unwrap();
        assert!(!err.contains("hidden"));
    }
}

#[test]
fn signed_request_cannot_be_replayed_by_redirect() {
    let (sent, res, _) = exchange(
        json!({"protocol":"http","method":"POST","body":"example","options":{"followRedirects":true},
               "aws":{"accessKey":"sample","secretKey":"example","region":"us-east-1","service":"s3","sessionToken":"session"}}),
        "307 Temporary Redirect",
        "Location: /replay\r\n",
        b"",
    );
    assert_eq!(res["status"], 307);
    assert!(
        sent.headers
            .contains("authorization: aws4-hmac-sha256 credential=sample/")
    );
    assert!(sent.headers.contains("x-amz-security-token: session"));
    assert_eq!(sent.body, "example");
}

#[test]
fn force_http2_sends_h2c_preface_and_accepts_response() {
    let (url, listener) = server();
    let worker = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut preface = [0; 24];
        stream.read_exact(&mut preface).unwrap();
        assert_eq!(&preface, b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
        // Empty SETTINGS, then wait for the request HEADERS.
        stream.write_all(&[0, 0, 0, 4, 0, 0, 0, 0, 0]).unwrap();
        loop {
            let mut frame = [0; 9];
            stream.read_exact(&mut frame).unwrap();
            let size = u32::from_be_bytes([0, frame[0], frame[1], frame[2]]) as usize;
            assert!(size <= 16 * 1024);
            stream.read_exact(&mut vec![0; size]).unwrap();
            if frame[3] == 1 {
                break;
            }
        }
        // END_HEADERS | END_STREAM on stream one, HPACK static index 8 (:status 200).
        stream
            .write_all(&[0, 0, 1, 1, 5, 0, 0, 0, 1, 0x88])
            .unwrap();
        let _ = stream.read(&mut [0; 16]);
    });
    let res = perform(&json!({"url":url,"options":{"httpVersion":"2"}})).unwrap();
    assert_eq!(res["httpVersion"], "HTTP/2.0");
    assert_eq!(res["status"], 200);
    worker.join().unwrap();
}
