use super::{Config, Result, Value, json, parse_url};
use reqwest::header::{HeaderName, HeaderValue};

pub(super) fn rows(v: &Value) -> Result<&[Value]> {
    match v {
        Value::Null => Ok(&[]),
        Value::Array(a) => Ok(a),
        _ => Err("Expected an array"),
    }
}
pub(super) fn enabled(row: &Value) -> bool {
    row["disabled"] != true && row["enabled"] != false
}
pub(super) fn string(v: &Value) -> Result<String> {
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Null => Ok(String::new()),
        Value::Bool(_) | Value::Number(_) => Ok(v.to_string()),
        _ => Err("Expected a scalar value"),
    }
}
pub(crate) fn variables(v: &Value) -> Result<Value> {
    let mut out = json!({});
    for row in rows(v)?.iter().filter(|r| enabled(r)) {
        let key = row["key"]
            .as_str()
            .or(row["id"].as_str())
            .ok_or("Missing variable name")?;
        out[key] = row["value"].clone();
    }
    Ok(out)
}

pub(super) fn expand(raw: &str, scopes: &Value) -> Result<String> {
    let mut rest = raw;
    let mut result = String::new();
    while let Some((before, tail)) = rest.split_once("{{") {
        result.push_str(before);
        let (name, after) = tail.split_once("}}").ok_or("Unclosed variable")?;
        let v = [
            "variables",
            "iterationData",
            "environment",
            "collectionVariables",
            "globals",
        ]
        .iter()
        .find_map(|k| scopes[*k].get(name.trim()))
        .ok_or("Unresolved variable")?;
        result.push_str(&string(v)?);
        if result.len() > 524288 {
            return Err("Expanded value exceeds 512 KiB");
        }
        rest = after;
    }
    result.push_str(rest);
    if result.len() > 524288 {
        return Err("Expanded value exceeds 512 KiB");
    }
    Ok(result)
}
fn method(s: &str) -> Result<String> {
    let m = s.to_ascii_uppercase();
    match m.as_str() {
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" => Ok(m),
        _ => Err("Unsupported HTTP method"),
    }
}
pub(super) fn header(name: &str, value: &str, headers: &mut Value) -> Result<()> {
    let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| "Invalid header name")?;
    let key = name.as_str();
    if matches!(
        key,
        "host"
            | "proxy-authorization"
            | "proxy-connection"
            | "connection"
            | "transfer-encoding"
            | "content-length"
            | "upgrade"
            | "te"
            | "trailer"
    ) {
        return Err("Reserved routing or framing header");
    }
    HeaderValue::from_str(value).map_err(|_| "Invalid header value")?;
    if headers.get(key).is_some() {
        return Err("Duplicate headers are unsupported");
    }
    headers[key] = value.into();
    Ok(())
}

pub(super) fn template(item: &Value) -> Result<Value> {
    let req = &item["request"];
    if req.get("method").is_some_and(|m| !m.is_string()) {
        return Err("Invalid HTTP method");
    }
    let url = if req.is_string() { req } else { &req["url"] };
    let raw = url
        .as_str()
        .or(url["raw"].as_str())
        .ok_or("Expected an HTTP URL string or url.raw")?;
    let mut headers = json!({});
    for row in rows(&req["header"])?.iter().filter(|r| enabled(r)) {
        header(
            row["key"].as_str().ok_or("Missing header name")?,
            &string(&row["value"])?,
            &mut headers,
        )?;
    }
    let body = &req["body"];
    let text = if body.is_null() || !enabled(body) {
        ""
    } else {
        if body["mode"] != "raw" {
            return Err("Only raw request bodies are supported");
        }
        if body["options"]["raw"]["language"] == "json" && headers.get("content-type").is_none() {
            headers["content-type"] = "application/json".into();
        }
        body["raw"].as_str().ok_or("Expected a raw text body")?
    };
    Ok(
        json!({"name":item["name"],"id":item["id"],"method":method(req["method"].as_str().unwrap_or("GET"))?,
        "protocol":"http","url":raw,"headers":headers,"body":text}),
    )
}

pub(super) fn compile(req: &Value, item: &Value, cfg: &Config) -> Result<Value> {
    let scopes = &cfg.scopes;
    let source = &item["request"]["url"];
    let raw = req["url"].as_str().ok_or("Missing request URL")?;
    let structured = source["raw"].as_str() == Some(raw) && source["query"].is_array();
    let raw = if structured {
        raw.split('?').next().unwrap_or(raw)
    } else {
        raw
    };
    let mut url = parse_url(&expand(raw, scopes)?)?;
    if url.origin() != cfg.origin.origin() {
        return Err("Request outside allowed origin");
    }
    let path_vars = variables(&source["variable"])?;
    if url.path().contains("/:") {
        let mut path = String::new();
        for segment in url.path().split('/').skip(1) {
            path.push('/');
            if let Some(k) = segment.strip_prefix(':') {
                let v = path_vars.get(k).ok_or("Missing URL path variable")?;
                let resolved = expand(&string(v)?, scopes)?;
                if matches!(resolved.as_str(), "" | ".." | ".") {
                    return Err("Invalid URL path variable");
                }
                let mut encoded = cfg.origin.clone();
                encoded
                    .path_segments_mut()
                    .map_err(|_| "Invalid URL path")?
                    .clear()
                    .push(&resolved);
                path.push_str(&encoded.path()[1..]);
            } else {
                path.push_str(segment);
            }
            if path.len() > 16384 {
                return Err("URL exceeds 16 KiB");
            }
        }
        url.set_path(&path);
    }
    if structured {
        for row in rows(&source["query"])?.iter().filter(|r| enabled(r)) {
            let key = expand(row["key"].as_str().ok_or("Missing query key")?, scopes)?;
            let value = expand(&string(&row["value"])?, scopes)?;
            url.query_pairs_mut().append_pair(&key, &value);
            if url.as_str().len() > 16384 {
                return Err("URL exceeds 16 KiB");
            }
        }
    }
    let mut headers = json!({});
    let mut total = 0;
    for (k, v) in req["headers"].as_object().ok_or("Invalid headers")? {
        let value = expand(&string(v)?, scopes)?;
        total += k.len() + value.len();
        if total > 65536 {
            return Err("Headers exceed 64 KiB");
        }
        header(k, &value, &mut headers)?;
    }
    Ok(
        json!({"protocol":"http","url":url.as_str(),"headers":headers,
        "method":method(req["method"].as_str().ok_or("Missing HTTP method")?)?,
        "body":expand(req["body"].as_str().ok_or("Invalid body")?,scopes)?,
        "options":{"bodyType":"raw","useCookies":false,"followRedirects":false},"timeoutMs":cfg.timeout}),
    )
}
