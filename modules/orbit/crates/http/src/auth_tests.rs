//! Signing must be applied on the wire and never forwarded to redirect destinations.
use super::*;

#[test]
fn digest_only_replays_once_and_preserves_body() {
    let (url, listener) = server();
    let server = thread::spawn(move || {
        let challenge = "WWW-Authenticate: Digest realm=\"test\", nonce=\"challenge\", algorithm=SHA-256, qop=\"auth-int\"\r\n";
        let (first, original) = accept(&listener);
        assert!(!original.headers.contains("authorization:"));
        respond(first, "401 Unauthorized", challenge, b"");
        let (second, signed) = accept(&listener);
        assert_eq!(original.line, signed.line);
        assert_eq!(signed.body, "hello");
        assert!(
            signed
                .headers
                .contains("authorization: digest username=\"test\"")
        );
        assert!(signed.headers.contains("qop=auth-int"));
        assert!(signed.headers.contains("uri=\"/api?x=5\""));
        assert!(!signed.headers.contains("sample-password"));
        respond(second, "401 Unauthorized", challenge, b"failed");
    });
    let result = perform(&json!({"protocol":"http","method":"POST","url":format!("{url}?x=5"),"body":"hello","timeoutMs":3000,
        "signAuth":{"type":"digest","username":"test","token":"sample-password"}})).unwrap();
    assert_eq!(result["status"], 401);
    assert_eq!(result["body"], "failed");
    server.join().unwrap();
}

#[test]
fn signed_requests_never_follow_redirects_or_return_credential_metadata() {
    for (auth, authorization) in [
        (
            json!({"type":"jwt","secretKey":"test-key","payload":"{}"}),
            "bearer ",
        ),
        (
            json!({"type":"oauth1","consumerKey":"demo","consumerSecret":"test-key"}),
            "oauth ",
        ),
        (
            json!({"type":"hawk","id":"demo","secretKey":"test-key"}),
            "hawk ",
        ),
        (
            json!({"type":"edgegrid","clientToken":"demo","token":"sample","clientSecret":"test-key"}),
            "eg1-hmac-sha256 ",
        ),
        (
            json!({"type":"key","header":"access","token":"test-key","placement":"query"}),
            "",
        ),
    ] {
        let req = json!({"protocol":"http","signAuth":auth,"options":{"followRedirects":true}});
        let (sent, res, _) = exchange(req, "302 Found", "Location: /new\r\n", b"");
        if authorization.is_empty() {
            assert!(sent.line.contains("/api?start=1&access=test-key"));
            assert!(!sent.headers.contains("authorization:"));
        } else {
            assert!(
                sent.headers
                    .contains(&format!("authorization: {authorization}"))
            );
            assert!(!sent.headers.contains("test-key"));
        }
        assert_eq!(res["status"], 302);
        assert!(!res.to_string().contains("test-key"));
    }
}

#[test]
fn signed_requests_reject_conflicts_before_network_access() {
    for mut req in [
        json!({"protocol":"http","headers":{"Authorization":"Bearer test"}}),
        json!({"protocol":"http","aws":{}}),
        json!({"protocol":"http","options":{"auth":{"type":"bearer","token":"example"}}}),
        json!({"protocol":"mcp"}),
    ] {
        req["url"] = json!("https://example.invalid/");
        req["signAuth"] = json!({"type":"jwt","secretKey":"test-key"});
        let error = perform(&req).unwrap_err();
        assert!(!error.contains("test-key"));
        assert!(!error.contains("connection failed"));
    }
}

#[test]
fn signing_uses_final_graphql_soap_and_event_stream_requests() {
    let (sent, _, _) = exchange(
        json!({"protocol":"graphql","method":"GET","body":"query { name }",
               "signAuth":{"type":"key","header":"access","token":"sample","placement":"query"}}),
        "200 OK",
        "",
        b"{}",
    );
    assert!(
        sent.line
            .contains("/api?start=1&query=query+%7B+name+%7D&access=sample")
    );
    let (sent, _, _) = exchange(
        json!({"protocol":"graphql","method":"POST","body":"query { name }",
               "aws":{"accessKey":"sample","secretKey":"example","region":"us-east-1","service":"appsync"}}),
        "200 OK",
        "",
        b"{}",
    );
    assert!(sent.headers.contains("authorization: aws4-hmac-sha256"));
    assert!(sent.headers.contains("/appsync/aws4_request"));
    assert_eq!(sent.body, r#"{"query":"query { name }"}"#);
    let (sent, _, _) = exchange(
        json!({"protocol":"soap","body":"<test/>","options":{"soapVersion":"1.2"},
               "signAuth":{"type":"hawk","id":"sample","secretKey":"example"}}),
        "200 OK",
        "",
        b"<test/>",
    );
    assert!(sent.headers.contains("content-type: application/soap+xml"));
    assert!(sent.headers.contains("authorization: hawk"));
    assert!(sent.headers.contains("hash=\""));
    assert_eq!(sent.body, "<test/>");
    let (sent, result, _) = exchange(
        json!({"protocol":"sse","signAuth":{"type":"jwt","secretKey":"sample"}}),
        "200 OK",
        "Content-Type: text/event-stream\r\n",
        b"data: hello\n\n",
    );
    assert!(sent.headers.contains("authorization: bearer "));
    assert!(sent.headers.contains("accept: text/event-stream"));
    assert_eq!(result["body"], "hello");
}
