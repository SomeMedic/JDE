use super::*;

// A broken client may not send the next expected POST or DELETE. Keep that
// failure local to this test instead of leaving the fixture blocked on accept.
fn accept_mcp(listener: &TcpListener) -> (TcpStream, Request) {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    let stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(2))
            }
            Err(e) => panic!("missing MCP client message: {e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let req = request(&stream);
    (stream, req)
}

fn exchange(
    interactive: bool,
    calls: Vec<Value>,
    input: &Receiver<Value>,
    emit: &mut dyn FnMut(Value),
) -> Vec<Value> {
    let (url, listener) = server();
    let task = thread::spawn(move || {
        let (s, req) = accept_mcp(&listener);
        assert_rpc(&req, "initialize");
        let init: Value = serde_json::from_str(&req.body).unwrap();
        let capabilities = &init["params"]["capabilities"];
        assert_eq!(
            capabilities,
            &if interactive {
                json!({"elicitation":{"form":{}}})
            } else {
                json!({})
            }
        );
        respond(
            s,
            "200 OK",
            "Content-Type: application/json\r\nMcp-Session-Id: transient\r\n",
            INIT_RESULT.as_bytes(),
        );
        let (s, req) = accept_mcp(&listener);
        assert_rpc(&req, "notifications/initialized");
        respond(s, "202 Accepted", "", b"");
        let (mut stream, req) = accept_mcp(&listener);
        assert_rpc(&req, "tools/call");
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut answers = vec![];
        for call in calls {
            write!(stream, "data: {call}\n\n").unwrap();
            let (s, req) = accept_mcp(&listener);
            assert!(req.headers.contains("mcp-session-id: transient"));
            assert!(req.headers.contains("mcp-protocol-version: 2025-06-18"));
            let reply: Value = serde_json::from_str(&req.body).unwrap();
            assert_eq!(reply["jsonrpc"], "2.0");
            assert_eq!(reply["id"], call["id"]);
            answers.push(reply);
            respond(s, "202 Accepted", "", b"");
        }
        write!(stream, "data: {OP_RESULT}\n\n").unwrap();
        drop(stream);
        let (s, req) = accept_mcp(&listener);
        assert!(req.line.starts_with("DELETE "));
        respond(s, "204 No Content", "", b"");
        answers
    });
    let r = run(
        &json!({"url":url,"protocol":"mcp","options":{"elicitation":interactive},
        "body":r#"{"method":"tools/call","params":{"name":"demo"}}"#,"timeoutMs":3000}),
        &AtomicBool::new(false),
        input,
        emit,
    )
    .unwrap();
    assert_eq!(r["body"], OP_RESULT);
    task.join().unwrap()
}

fn prompt(id: usize) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"elicitation/create","params":{"message":"Pick a station",
        "requestedSchema":{"type":"object","properties":{"station":{"type":"integer","minimum":1}},
        "required":["station"]}}})
}

#[test]
fn mcp_nested_requests_answer_ping_and_only_explicit_forms() {
    let (tx, rx) = mpsc::channel();
    let calls = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"ping"}),
        prompt(2),
        prompt(3),
        prompt(4),
        json!({"jsonrpc":"2.0","id":"r","method":"roots/list"}),
    ];
    let mut displayed = 0;
    let replies = exchange(true, calls, &rx, &mut |event| {
        if event["kind"] == "mcpElicit" {
            displayed += 1;
            assert!(
                event["origin"]
                    .as_str()
                    .unwrap()
                    .starts_with("http://127.0.0.1:")
            );
            tx.send(json!({"action":"send","step":0,"choice":"accept","content":{"station":10}}))
                .unwrap();
            tx.send(json!({"action":"send","step":event["step"],"choice":if displayed==3 {"decline"} else {"accept"},
                "content":{"station":if displayed==1 {3} else {-2}}})).unwrap();
        }
    });
    assert_eq!(displayed, 3);
    assert_eq!(replies[0]["result"], json!({}));
    assert_eq!(
        replies[1]["result"],
        json!({"action":"accept","content":{"station":3}})
    );
    assert_eq!(replies[2]["result"], json!({"action":"cancel"}));
    assert_eq!(replies[3]["result"], json!({"action":"decline"}));
    assert_eq!(replies[4]["error"]["code"], -32601);
}

#[test]
fn mcp_untrusted_requests_cannot_open_forms_or_urls() {
    let mut no_form = |event: Value| assert_eq!(event["kind"], "connected");
    let replies = exchange(false, vec![prompt(1)], &mpsc::channel().1, &mut no_form);
    assert_eq!(replies[0]["error"]["code"], -32601);
    let mut url = prompt(2);
    url["params"]["mode"] = json!("url");
    url["params"]["url"] = json!("https://example.test");
    let mut secret = prompt(3);
    secret["params"]["message"] = json!("Enter your API key");
    let replies = exchange(true, vec![url, secret], &mpsc::channel().1, &mut no_form);
    for reply in replies {
        assert_eq!(reply["result"], json!({"action":"decline"}));
    }
}

#[test]
fn mcp_auto_negotiates_legacy_only_before_the_operation() {
    let (url, listener) = server();
    let task = thread::spawn(move || {
        let (s, req) = accept_mcp(&listener);
        assert_rpc(&req, "initialize");
        respond(s, "405 Method Not Allowed", "", b"");
        let (mut stream, req) = accept_mcp(&listener);
        assert!(req.line.starts_with("GET /api "));
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: endpoint\ndata: /message\n\n").unwrap();
        for method in ["initialize", "notifications/initialized", "tools/call"] {
            let (s, req) = accept_mcp(&listener);
            assert!(req.line.starts_with("POST /message "));
            assert_rpc(&req, method);
            if method == "initialize" {
                assert!(req.body.contains("2024-11-05"));
                assert!(!req.body.contains("elicitation"));
            }
            if method == "tools/call" {
                respond(s, "404 Not Found", "", b"unknown");
                break;
            }
            respond(s, "202 Accepted", "", b"");
            if method == "initialize" {
                let hello = INIT_RESULT.replace("2025-06-18", "2024-11-05");
                write!(stream, "data: {hello}\n\n").unwrap();
            }
        }
    });
    let r = perform(
        &json!({"protocol":"mcp","url":url,"options":{"transport":"auto","elicitation":true},
        "body":r#"{"method":"tools/call"}"#,"timeoutMs":2500}),
    )
    .unwrap();
    assert_eq!(r["status"], 404);
    assert_eq!(r["body"], "unknown");
    task.join().unwrap();
}

#[test]
fn mcp_streamable_keeps_error_and_closes_a_failed_session() {
    let (url, listener) = server();
    let task = thread::spawn(move || {
        let (s, req) = accept_mcp(&listener);
        assert_rpc(&req, "initialize");
        respond(
            s,
            "200 OK",
            "Mcp-Session-Id: transient\r\n",
            INIT_RESULT.as_bytes(),
        );
        let (s, req) = accept_mcp(&listener);
        assert_rpc(&req, "notifications/initialized");
        respond(s, "202 Accepted", "", b"");
        let (s, req) = accept_mcp(&listener);
        assert_rpc(&req, "tools/call");
        respond(s, "200 OK", "", b"invalid");
        let (s, req) = accept_mcp(&listener);
        assert!(req.line.starts_with("DELETE "));
        assert!(req.headers.contains("mcp-session-id: transient"));
        respond(s, "204 No Content", "", b"");
    });
    let r = perform(
        &json!({"protocol":"mcp","url":url,"body":r#"{"method":"tools/call"}"#,"timeoutMs":2500}),
    );
    assert_eq!(r.unwrap_err(), "Malformed MCP JSON-RPC message");
    task.join().unwrap();
}
