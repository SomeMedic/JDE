//! AWS Signature Version 4 header authentication for buffered HTTP bodies.
//! Sign the transport's final bytes, never the editable source or a multipart stream.
use super::{Result, parse_url};
use hmac::{Hmac, Mac};
use reqwest::{
    Request, Url,
    header::{AUTHORIZATION, HOST, HeaderValue},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write;
use time::{OffsetDateTime, macros::format_description};
use url::Position;

fn hash(bytes: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn hmac(key: &[u8], data: &str) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data.as_bytes());
    mac.finalize().into_bytes().into()
}

fn encode(value: &str) -> String {
    let mut output = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            output.push(b as char);
        } else {
            write!(output, "%{b:02X}").expect("writing to a String");
        }
    }
    output
}

fn query(url: &Url) -> String {
    let mut values: Vec<_> = url
        .query_pairs()
        .map(|(k, v)| (encode(&k), encode(&v)))
        .collect();
    values.sort_unstable();
    values
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn path(url: &Url, service: &str) -> String {
    // S3 treats repeated slashes as part of the key and uses single encoding.
    if service == "s3" {
        return url.path().to_owned();
    }
    let mut path = String::new();
    for segment in url.path().split('/').filter(|s| !s.is_empty()) {
        path.push('/');
        path.push_str(&encode(segment));
    }
    if url.path().ends_with('/') {
        path.push('/');
    }
    path
}

fn header(value: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(value).map_err(|_| "Invalid AWS header".into())
}

pub fn sign_aws(request: &mut Request, credentials: &Value) -> Result<()> {
    let now = OffsetDateTime::now_utc()
        .format(format_description!(
            "[year][month][day]T[hour][minute][second]Z"
        ))
        .map_err(|_| "Invalid system clock")?;
    sign(request, credentials, &now)
}

fn sign(request: &mut Request, credentials: &Value, now: &str) -> Result<()> {
    let required = |key| {
        credentials[key]
            .as_str()
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or("Invalid or missing AWS credentials")
    };
    let access = required("accessKey")?;
    let secret = required("secretKey")?;
    let region = required("region")?;
    let service = required("service")?;
    if [access, region, service]
        .iter()
        .any(|s| !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err("Invalid AWS key ID, region or service".into());
    }
    let url = parse_url(request.url().as_str()).map_err(
        |_| "AWS signing requires HTTPS or loopback HTTP without URL credentials or fragments",
    )?;
    if request.headers().contains_key(AUTHORIZATION)
        || request.headers().contains_key(HOST)
        || url
            .query_pairs()
            .any(|(name, _)| name.eq_ignore_ascii_case("x-amz-signature"))
    {
        return Err("Remove manual credentials, signature and Host before AWS signing".into());
    }
    let payload = match request.body() {
        None => hash([]),
        Some(body) => hash(
            body.as_bytes()
                .ok_or("AWS signing requires a buffered body")?,
        ),
    };
    let headers = request.headers_mut();
    headers.insert(
        HOST,
        header(&url[Position::BeforeHost..Position::AfterPort])?,
    );
    headers.insert("x-amz-date", header(now)?);
    headers.insert("x-amz-content-sha256", header(&payload)?);
    headers.remove("x-amz-security-token");
    if let Some(token) = credentials["sessionToken"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        let mut value = header(token)?;
        value.set_sensitive(true);
        headers.insert("x-amz-security-token", value);
    }
    // Sign stable fields, including every x-amz-* and application-specific
    // header. Exclude hop-by-hop fields and those the transport can rewrite.
    let mut keys: Vec<_> = headers
        .keys()
        .map(|h| h.as_str())
        .filter(|h| {
            !matches!(
                *h,
                "accept-encoding"
                    | "connection"
                    | "content-length"
                    | "expect"
                    | "keep-alive"
                    | "proxy-authorization"
                    | "te"
                    | "trailer"
                    | "transfer-encoding"
                    | "upgrade"
                    | "user-agent"
                    | "x-amzn-trace-id"
            )
        })
        .collect();
    keys.sort_unstable();
    let signed = keys.join(";");
    let mut canonical = String::new();
    for key in keys {
        canonical.push_str(key);
        canonical.push(':');
        for (i, value) in headers.get_all(key).iter().enumerate() {
            if i > 0 {
                canonical.push(',');
            }
            let value = value
                .to_str()
                .map_err(|_| "AWS signing requires ASCII headers")?;
            canonical.push_str(&value.split_ascii_whitespace().collect::<Vec<_>>().join(" "));
        }
        canonical.push('\n');
    }
    let canonical = format!(
        "{}\n{}\n{}\n{canonical}\n{signed}\n{payload}",
        request.method(),
        path(&url, service),
        query(&url)
    );
    let date = &now[..8];
    let scope = format!("{date}/{region}/{service}/aws4_request");
    let message = format!("AWS4-HMAC-SHA256\n{now}\n{scope}\n{}", hash(canonical));
    let date_key = hmac(format!("AWS4{secret}").as_bytes(), date);
    let region_key = hmac(&date_key, region);
    let service_key = hmac(&region_key, service);
    let key = hmac(&service_key, "aws4_request");
    let signature = hex::encode(hmac(&key, &message));
    let mut auth = header(&format!(
        "AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={signed}, Signature={signature}"
    ))?;
    auth.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, auth);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::Method;
    use serde_json::json;

    #[test]
    fn aws_published_s3_get_object_vector() {
        // Amazon S3, Signature Calculations for the Authorization Header, GET Object.
        let mut request = Request::new(
            Method::GET,
            "https://examplebucket.s3.amazonaws.com/test.txt"
                .parse()
                .unwrap(),
        );
        request
            .headers_mut()
            .insert("range", header("bytes=0-9").unwrap());
        let keys = json!({"accessKey":"sample","secretKey":"wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY","service":"s3","region":"us-east-1"});
        sign(&mut request, &keys, "20130524T000000Z").unwrap();
        let signature = request.headers()[AUTHORIZATION].to_str().unwrap();
        assert!(
            signature.ends_with("f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41")
        );
        assert!(request.headers()[AUTHORIZATION].is_sensitive());
    }

    #[test]
    fn query_body_session_token_and_scope_are_bound_to_sigv4() {
        let url: Url = "https://example.org:8443/a//b%20c/?z&a=a%2Bb&a=a+b"
            .parse()
            .unwrap();
        assert_eq!(query(&url), "a=a%20b&a=a%2Bb&z=");
        assert_eq!(path(&url, "s3"), "/a//b%20c/");
        assert_eq!(path(&url, "execute-api"), "/a/b%2520c/");
        let mut request = Request::new(Method::POST, url);
        *request.body_mut() = Some("payload".into());
        let keys = json!({"accessKey":"sample","secretKey":"unused","service":"execute-api","region":"us-west-2","sessionToken":"temporary"});
        sign_aws(&mut request, &keys).unwrap();
        assert_eq!(request.headers()[HOST], "example.org:8443");
        assert_eq!(request.headers()["x-amz-content-sha256"], hash("payload"));
        assert!(request.headers()["x-amz-security-token"].is_sensitive());
        let signature = request.headers()[AUTHORIZATION].to_str().unwrap();
        assert!(signature.contains("x-amz-security-token"));
        assert!(!signature.contains("temporary") && !signature.contains("unused"));
        assert!(sign_aws(&mut request, &keys).is_err());
        let mut plain = Request::new(Method::GET, "http://example.org/".parse().unwrap());
        assert!(sign_aws(&mut plain, &keys).is_err());
    }
}
