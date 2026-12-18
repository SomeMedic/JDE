use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;

static RUN: AtomicBool = AtomicBool::new(false);

// Single-request loopback token server. No DNS or browser is involved.
fn server(status: &str, body: &str) -> (String, thread::JoinHandle<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/token", listener.local_addr().unwrap());
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let job = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
        }
        let length: usize = headers
            .to_ascii_lowercase()
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut data = vec![0; length];
        reader.read_exact(&mut data).unwrap();
        stream.write_all(response.as_bytes()).unwrap();
        (headers, String::from_utf8(data).unwrap())
    });
    (url, job)
}

fn pairs(encoded: &str) -> BTreeMap<String, String> {
    form_urlencoded::parse(encoded.as_bytes())
        .into_owned()
        .collect()
}

fn begin(token_url: &str) -> (Value, BTreeMap<String, String>) {
    let mut request = json!({
        "protocol":"oauth","grant":"authorize","authorizationUrl":"https://example.org/authorize?prompt=login",
        "clientId":"client+one","tokenUrl":token_url,"scope":"openid sample",
        "redirectUri":"http://127.0.0.1:9340/return?fixed=yes","clientAuth":"none"
    });
    let local = run(&request, &RUN).unwrap();
    assert_eq!(local.as_object().unwrap().len(), 2);
    let params = pairs(
        local["authorizationUrl"]
            .as_str()
            .unwrap()
            .split_once('?')
            .unwrap()
            .1,
    );
    request["grant"] = json!("authorization_code");
    request["flow"] = local["flow"].clone();
    request["redirectedUrl"] = json!(format!(
        "http://127.0.0.1:9340/return?fixed=yes&code=x%2By%3D&state={}",
        params["state"]
    ));
    (request, params)
}

#[test]
fn pkce_challenge_matches_rfc7636_and_flow_is_single_use() {
    assert_eq!(
        pkce::challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let (url, job) = server(
        "200 OK",
        r#"{"access_token":"sample","token_type":"Bearer","refresh_token":"next","expires_in":900,"id_token":"never-return-this"}"#,
    );
    let (req, params) = begin(&url);
    assert_eq!(params["state"].len(), 43);
    assert_eq!(params["response_type"], "code");
    assert_eq!(params["code_challenge_method"], "S256");
    assert_eq!(params["scope"], "openid sample");
    assert_eq!(params["prompt"], "login");
    assert!(!params.contains_key("code_verifier"));
    assert_eq!(
        run(&req, &RUN).unwrap(),
        json!({"accessToken":"sample","refreshToken":"next","expiresIn":900})
    );
    let (headers, form) = job.join().unwrap();
    assert!(headers.starts_with("POST /token HTTP/1.1"));
    assert!(headers.contains("application/x-www-form-urlencoded"));
    assert!(!headers.to_lowercase().contains("authorization:"));
    let fields = pairs(&form);
    assert_eq!(fields["code"], "x+y=");
    assert_eq!(fields["client_id"], "client+one");
    assert_eq!(fields["redirect_uri"], params["redirect_uri"]);
    assert_eq!(
        pkce::challenge(&fields["code_verifier"]),
        params["code_challenge"]
    );
    assert!(run(&req, &RUN).unwrap_err().contains("already used"));
}

#[test]
fn reject_tampering_before_request_and_never_report_callbacks() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let token_url = format!("http://{}/token", listener.local_addr().unwrap());
    for variant in 0..10 {
        let (mut req, params) = begin(&token_url);
        let url = req["redirectedUrl"].as_str().unwrap().to_owned();
        req["timeoutMs"] = json!(50);
        match variant {
            0 => req["clientId"] = json!("other"),
            1 => req["tokenUrl"] = json!(format!("{token_url}/other")),
            2 => req["redirectUri"] = json!("http://127.0.0.1:9340/other"),
            3 => req["redirectedUrl"] = json!(url.replace("9340", "9341")),
            4 => req["redirectedUrl"] = json!(url.replace("fixed=yes", "fixed=no")),
            5 => req["redirectedUrl"] = json!(url.replace(&params["state"], "invalid")),
            6 => req["redirectedUrl"] = json!(format!("{url}&state=other")),
            7 => req["redirectedUrl"] = json!(format!("{url}&code=other")),
            8 => req["redirectedUrl"] = json!(format!("{url}&error=denied")),
            _ => req["redirectedUrl"] = json!(url.replace("state=", "other=")),
        }
        let message = run(&req, &RUN).unwrap_err();
        assert!(!message.contains("x%2B") && !message.contains(&params["state"]));
    }
    assert!(matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
}

#[test]
fn confidential_client_basic_and_refresh_body_encode_each_field_once() {
    let reply = r#"{"access_token":"new","token_type":"bearer"}"#;
    let (url, job) = server("200 OK", reply);
    let mut req = json!({"grant":"client_credentials","clientId":"id:x","clientSecret":"a+b c","clientAuth":"basic","tokenUrl":url,"scope":"files read"});
    assert_eq!(run(&req, &RUN).unwrap(), json!({"accessToken":"new"}));
    let (headers, form) = job.join().unwrap();
    assert!(headers.contains(&format!("Basic {}", STANDARD.encode("id%3Ax:a%2Bb+c"))));
    assert_eq!(
        pairs(&form),
        pairs("grant_type=client_credentials&scope=files+read")
    );
    let (url, job) = server("200 OK", reply);
    req["grant"] = json!("refresh_token");
    req["refreshToken"] = json!("renew+me");
    req["clientAuth"] = json!("body");
    req["tokenUrl"] = json!(url);
    assert_eq!(run(&req, &RUN).unwrap(), json!({"accessToken":"new"}));
    let (headers, form) = job.join().unwrap();
    assert!(!headers.to_lowercase().contains("authorization:"));
    let fields = pairs(&form);
    assert_eq!(fields["client_secret"], "a+b c");
    assert_eq!(fields["refresh_token"], "renew+me");
    assert_eq!(fields["grant_type"], "refresh_token");
}

#[test]
fn deny_insecure_endpoints_redirects_invalid_tokens_and_cancelled_requests() {
    for url in [
        "http://example.org/token",
        "https://user:pw@example.org",
        "file:///tmp/token",
        "https://example.org/#token",
        "https://example.org/?state=forged",
    ] {
        assert!(endpoint(&json!({"url":url}), "url").is_err());
    }
    for body in [
        r#"{"access_token":"test","token_type":"mac"}"#,
        r#"{"access_token":"a\rb","token_type":"Bearer"}"#,
        r#"{"access_token":"a","access_token":"b","token_type":"Bearer"}"#,
        r#"{"access_token":"a","error":"bad","token_type":"Bearer"}"#,
        r#"{"error_description":"secret-reflection"}"#,
    ] {
        assert!(
            !tokens(body.as_bytes())
                .unwrap_err()
                .contains("secret-reflection")
        );
    }
    let (url, job) = server(
        "307 Temporary Redirect\r\nLocation: http://127.0.0.1:1/leak",
        "private",
    );
    let req = json!({"grant":"refresh_token","clientId":"client","tokenUrl":url,"refreshToken":"private"});
    assert_eq!(run(&req, &AtomicBool::new(true)).unwrap_err(), "Cancelled");
    assert_eq!(
        run(&req, &RUN).unwrap_err(),
        "OAuth endpoint returned HTTP 307"
    );
    job.join().unwrap();
}
