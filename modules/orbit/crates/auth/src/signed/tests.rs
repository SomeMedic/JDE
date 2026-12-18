use super::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use reqwest::{
    Method,
    header::{CONTENT_TYPE, WWW_AUTHENTICATE},
};
use ring::{
    rand,
    signature::{self, KeyPair},
};
use serde_json::json;

fn get(url: &str) -> Request {
    Request::new(Method::GET, url.parse().unwrap())
}

#[test]
fn digest_rfc_2617_and_strongest_supported_challenge() {
    let request = get("https://example.org/dir/index.html");
    let auth = json!({"username":"Mufasa","token":"Circle Of Life"});
    let mut headers = HeaderMap::new();
    headers.append(WWW_AUTHENTICATE,HeaderValue::from_static(
        r#"Basic realm="example", digest realm="testrealm@host.com", qop="auth,auth-int", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="a,\"b""#));
    let answer = |headers: &HeaderMap| {
        digest::answer(&request, &auth, headers, "0a4f113b")
            .unwrap()
            .unwrap()
    };
    let result = answer(&headers);
    assert!(result.contains(r#"response="6629fae49393a05397450978507c4ef1""#));
    assert!(result.contains(r#"opaque="a,\"b""#));
    headers.append(WWW_AUTHENTICATE,HeaderValue::from_static(
        r#"Digest realm="example", algorithm="SHA-256-sess", qop="auth-int", nonce="y", userhash=true"#));
    let result = answer(&headers);
    assert!(result.contains("algorithm=SHA-256-sess"));
    assert!(result.contains("qop=auth-int"));
    assert!(result.contains("userhash=true"));
    assert!(!result.contains("Mufasa"));
    assert!(!result.contains("Circle Of Life"));
}

#[test]
fn digest_rejects_malformed_challenges_and_never_uses_basic() {
    let mut request = get("https://example.org/");
    let auth = json!({"type":"digest","username":"u","token":"p"});
    for field in [
        r#"Digest realm="x", nonce="a", nonce="b""#,
        r#"Digest realm="x", nonce="a", algorithm=other"#,
        r#"Digest realm="x", nonce="a", qop="other""#,
        r#"Digest realm="x", nonce="abc"#,
        r#"Basic realm="x""#,
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(WWW_AUTHENTICATE, HeaderValue::from_str(field).unwrap());
        assert!(!answer_digest(&mut request, &auth, &headers).unwrap());
        assert!(!request.headers().contains_key(AUTHORIZATION));
    }
}

#[test]
fn oauth1_rfc_5849_form_duplicate_query_parameters_and_plus_signs() {
    let mut request = Request::new(
        Method::POST,
        "http://example.com/request?b5=%3D%253D&a3=a&c%40=&a2=r%20b"
            .parse()
            .unwrap(),
    );
    request.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/x-www-form-urlencoded"),
    );
    *request.body_mut() = Some("c2&a3=2+q".into());
    let auth = json!({"consumerKey":"9djdj82h48djs9d2","consumerSecret":"j49sk3j29djd",
        "token":"kkk9d7dh3k39sjv7","tokenSecret":"dh893hdasih9","includeVersion":false});
    let result = mac::oauth1(&request, &auth, 137131201, "7d8f3e4a").unwrap();
    // RFC 5849 erratum 2550 corrects the example MAC.
    assert!(result.contains(r#"oauth_signature="r6%2FTJjbCOr97%2F%2BUU0NsvSne7s5g%3D""#));
    assert!(!result.contains("j49sk3j29djd"));
    assert!(!result.contains("dh893hdasih9"));
}

#[test]
fn hawk_mac_covers_payload_resource_and_port() {
    let mut request = Request::new(
        Method::POST,
        "https://example.org:8443/api?x=5".parse().unwrap(),
    );
    request.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    *request.body_mut() = Some(r#"{"x":5}"#.into());
    let auth = json!({"id":"example","secretKey":"test-shared-key","ext":"trace"});
    let result = mac::hawk(&request, &auth, 123456, "abc").unwrap();
    assert!(result.contains(r#"hash="/LRAKL6jqqT+uAuXU8fbGH41uzxSfweiXtPy+JgOEIo=""#));
    assert!(result.contains(r#"mac="uAnfyko42XqoPa7yT5wGFjwtVRRoqkNToO1gKGq1FOs=""#));
}

#[test]
fn jwt_hs256_base64_header_and_conflicting_alg() {
    let mut auth = json!({"type":"jwt","payload":r#"{"name":"Orbit","sub":"7"}"#,"secretKey":"test-shared-key"});
    let expected = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJuYW1lIjoiT3JiaXQiLCJzdWIiOiI3In0.TAvKT1V7g4s7rd1EfuY__Ae2XPl2ZfiPQIZmKEzdOQA";
    assert_eq!(jwt::token(&auth).unwrap(), expected);
    auth["isBase64"] = json!(true);
    auth["secretKey"] = json!(STANDARD.encode("test-shared-key"));
    assert_eq!(jwt::token(&auth).unwrap(), expected);
    auth["jwtHeader"] = json!(r#"{"alg":"none"}"#);
    assert!(jwt::token(&auth).is_err());
    auth["jwtHeader"] = json!(r#"{"b64":false}"#);
    assert!(jwt::token(&auth).is_err());
    auth["jwtHeader"] = json!("{}");
    auth["algorithm"] = json!("none");
    assert!(jwt::token(&auth).is_err());
}

#[test]
fn jwt_generated_ec_private_key_round_trips() {
    let alg = &signature::ECDSA_P256_SHA256_FIXED_SIGNING;
    let rng = rand::SystemRandom::new();
    let doc = signature::EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
    let key = signature::EcdsaKeyPair::from_pkcs8(alg, doc.as_ref(), &rng).unwrap();
    let auth = json!({"algorithm":"ES256","jwtHeader":r#"{"kid":"test"}"#,
        "secretKey":format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----",STANDARD.encode(doc.as_ref()))});
    let token = jwt::token(&auth).unwrap();
    let (data, signature) = token.rsplit_once('.').unwrap();
    let public = signature::UnparsedPublicKey::new(
        &signature::ECDSA_P256_SHA256_FIXED,
        key.public_key().as_ref(),
    );
    public
        .verify(data.as_bytes(), &URL_SAFE_NO_PAD.decode(signature).unwrap())
        .unwrap();
}

#[test]
fn signing_guards_transport_and_credentials() {
    let auth = json!({"type":"jwt","secretKey":"secret"});
    let mut request = get("https://example.org/");
    prepare_signed(&mut request, &auth).unwrap();
    assert!(request.headers()[AUTHORIZATION].is_sensitive());
    assert!(prepare_signed(&mut request, &auth).is_err());
    for url in [
        "http://example.org/",
        "https://u@example.org/",
        "https://example.org/#f",
    ] {
        assert!(prepare_signed(&mut get(url), &auth).is_err());
    }
    let mut request = get("http://[::1]:8000/?x=y");
    let auth = json!({"type":"key","placement":"query","header":"key","token":"a b&+"});
    prepare_signed(&mut request, &auth).unwrap();
    assert_eq!(request.url().query(), Some("x=y&key=a+b%26%2B"));
    assert!(prepare_signed(&mut request, &auth).is_err());
}

#[test]
fn edgegrid_orders_and_normalizes_headers_and_limits_post_hash() {
    let mut request = Request::new(
        Method::POST,
        "https://example.org:8443/a?b=1".parse().unwrap(),
    );
    request
        .headers_mut()
        .insert("Foo", HeaderValue::from_static("  a\t   b  "));
    request
        .headers_mut()
        .insert("Bar", HeaderValue::from_static("2"));
    *request.body_mut() = Some("hello world".into());
    let mut auth = json!({"clientToken":"client-example","clientSecret":"shared-example","token":"access-example","headersToSign":"Foo, BAR","maxBody":"5"});
    let answer = |auth: &Value| mac::edgegrid(&request, auth, "20140321T19:34:21+0000", "sample");
    let header = answer(&auth).unwrap();
    assert!(header.ends_with(";signature=2SMWf329SoEhW3yEnl9g/h5xRxgrPBkEFsD4Xxg5S98="));
    assert!(!header.contains("shared-example"));
    auth["headersToSign"] = json!("Bar,Foo");
    assert_ne!(header, answer(&auth).unwrap());
    auth["headersToSign"] = json!("Missing");
    assert!(answer(&auth).is_err());
    auth["clientToken"] = json!("example;nonce=bad");
    assert!(answer(&auth).is_err());
}

#[test]
#[cfg(target_os = "macos")]
fn ephemeral_rsa_key_verifies_oauth1_and_jwt_signatures() {
    // Use macOS's system OpenSSL only in this test, so no PEM fixtures are checked in.
    let generated = std::process::Command::new("/usr/bin/openssl")
        .args([
            "genpkey",
            "-algorithm",
            "RSA",
            "-pkeyopt",
            "rsa_keygen_bits:2048",
        ])
        .output()
        .unwrap();
    assert!(generated.status.success());
    let pem = String::from_utf8(generated.stdout).unwrap();
    let key = signature::RsaKeyPair::from_pkcs8(&keys::private_key(&pem).unwrap()).unwrap();
    let verify = |alg: &'static signature::RsaParameters, message: &[u8], signature: &[u8]| {
        let public = signature::UnparsedPublicKey::new(alg, key.public().as_ref());
        public.verify(message, signature).unwrap();
    };
    let request = get("https://example.org/");
    let auth = json!({"consumerKey":"demo","algorithm":"RSA-SHA256","secretKey":pem});
    let result = mac::oauth1(&request, &auth, 123, "test").unwrap();
    let encoded = result
        .split("oauth_signature=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let decoded = url::form_urlencoded::parse(format!("x={encoded}").as_bytes())
        .next()
        .unwrap()
        .1
        .into_owned();
    let base = b"GET&https%3A%2F%2Fexample.org%2F&oauth_consumer_key%3Ddemo%26oauth_nonce%3Dtest%26oauth_signature_method%3DRSA-SHA256%26oauth_timestamp%3D123%26oauth_version%3D1.0";
    verify(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        base,
        &STANDARD.decode(decoded).unwrap(),
    );
    for (alg, verification) in [
        ("RS256", &signature::RSA_PKCS1_2048_8192_SHA256),
        ("PS512", &signature::RSA_PSS_2048_8192_SHA512),
    ] {
        let token = jwt::token(&json!({"algorithm":alg,"secretKey":pem})).unwrap();
        let (data, sig) = token.rsplit_once('.').unwrap();
        verify(
            verification,
            data.as_bytes(),
            &URL_SAFE_NO_PAD.decode(sig).unwrap(),
        );
    }
}
