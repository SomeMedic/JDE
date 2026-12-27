//! Request construction. Payloads and credentials come only from the caller.
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Method, RequestBuilder, Url, multipart, redirect};
use serde_json::{Value, json};

use crate::{LIMIT, Result};

pub(super) struct Session {
    pub client: Client,
    pub url: Url,
    pub headers: HeaderMap,
}

pub(super) fn allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
}

fn redirects(url: &Url, follow: bool) -> redirect::Policy {
    if !follow {
        return redirect::Policy::none();
    }
    let origin = url.origin();
    redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 5
            || !allowed(attempt.url())
            || attempt.url().origin() != origin
        {
            attempt.stop()
        } else {
            attempt.follow()
        }
    })
}

fn transport(
    mut builder: reqwest::ClientBuilder,
    options: &Value,
    url: &Url,
    unix: bool,
) -> Result<reqwest::ClientBuilder> {
    let text = |key: &str| match &options[key] {
        Value::Null => Ok(""),
        Value::String(value) if value.len() <= LIMIT => Ok(value.as_str()),
        _ => Err("Invalid HTTP transport option"),
    };
    builder = match text("httpVersion")? {
        "" | "auto" => builder,
        "1.1" => builder.http1_only(),
        "2" => builder.http2_prior_knowledge(),
        _ => return Err("Use HTTP auto, 1.1 or 2".into()),
    };
    let proxy = text("proxyUrl")?;
    let username = text("proxyUsername")?;
    let password = text("proxyPassword")?;
    let combined = text("identityPem")?;
    let cert = text("clientCert")?;
    let key = text("clientKey")?;
    if proxy.is_empty() {
        if !username.is_empty() || !password.is_empty() {
            return Err("Proxy credentials require a proxy URL".into());
        }
    } else {
        if unix {
            return Err("Choose a proxy or a Unix socket".into());
        }
        let endpoint = Url::parse(proxy).map_err(|_| "Invalid proxy URL")?;
        if !allowed(&endpoint)
            || endpoint.path() != "/"
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || proxy.chars().any(char::is_control)
        {
            return Err("Use an HTTP(S) proxy origin without embedded credentials".into());
        }
        // reqwest shares TLS configuration between a secure proxy and the destination.
        if endpoint.scheme() == "https" && (!combined.is_empty() || !cert.is_empty()) {
            return Err("Cannot present a client identity through an HTTPS proxy".into());
        }
        let mut proxy = reqwest::Proxy::all(endpoint).map_err(|_| "Invalid proxy URL")?;
        if !username.is_empty() || !password.is_empty() {
            if username.is_empty() || username.contains(':') {
                return Err("Invalid proxy username".into());
            }
            proxy = proxy.basic_auth(username, password);
        }
        builder = builder.proxy(proxy);
    }
    let ca = text("caPem")?;
    if !ca.is_empty() {
        let roots = reqwest::Certificate::from_pem_bundle(ca.as_bytes())
            .map_err(|_| "Invalid CA certificate")?;
        if roots.is_empty() {
            return Err("Missing CA certificate".into());
        }
        for root in roots {
            builder = builder.add_root_certificate(root);
        }
    }
    let pair;
    let identity = if cert.is_empty() && key.is_empty() {
        combined
    } else {
        if !combined.is_empty() || cert.is_empty() || key.is_empty() {
            return Err("Provide a client certificate and its private key together".into());
        }
        pair = format!("{cert}\n{key}");
        &pair
    };
    if !identity.is_empty() {
        if url.scheme() != "https" {
            return Err("TLS client identities require HTTPS".into());
        }
        let identity = reqwest::Identity::from_pem(identity.as_bytes())
            .map_err(|_| "Invalid TLS client identity")?;
        builder = builder.identity(identity);
    }
    Ok(builder)
}

impl Session {
    pub fn new(req: &Value) -> Result<Self> {
        let options = &req["options"];
        let raw = req["url"].as_str().ok_or("Missing URL")?;
        if raw.len() > 16 * 1024 || raw.contains(['\n', '\r', '\0']) {
            return Err("Invalid or oversized URL".into());
        }
        let url = Url::parse(raw).map_err(|_| "Invalid HTTP URL")?;
        if !allowed(&url) {
            return Err("Use an HTTP(S) URL without embedded credentials".into());
        }
        let signed = !req["aws"].is_null() || !req["signAuth"].is_null();
        if signed
            && !matches!(
                req["protocol"].as_str(),
                Some("http" | "graphql" | "soap" | "sse")
            )
        {
            return Err("Request signing requires HTTP, GraphQL, SOAP or SSE".into());
        }
        if !req["aws"].is_null() && !req["signAuth"].is_null() {
            return Err("Select only one authentication type".into());
        }
        let mut builder = Client::builder()
            .no_proxy()
            .referer(false)
            .retry(reqwest::retry::never())
            .redirect(redirects(
                &url,
                !signed && options["followRedirects"] == true,
            ))
            .http2_max_header_list_size(64 * 1024);
        let unix = !options["unixSocket"].is_null() && options["unixSocket"] != "";
        if unix {
            #[cfg(unix)]
            {
                let path = options["unixSocket"]
                    .as_str()
                    .ok_or("Invalid Unix socket path")?;
                if !std::path::Path::new(path).is_absolute() || path.contains('\0') {
                    return Err("Use an absolute Unix socket path".into());
                }
                builder = builder.unix_socket(path.to_owned());
            }
            #[cfg(not(unix))]
            return Err("Unix sockets are unavailable on this platform".into());
        }
        if !options["useCookies"].is_null() && !options["useCookies"].is_boolean() {
            return Err("useCookies must be a boolean".into());
        }
        if !unix && !signed && options["useCookies"] != false {
            builder = builder.cookie_provider(crate::cookies::JAR.clone());
        }
        builder = transport(builder, options, &url, unix)?;
        Ok(Self {
            client: builder.build().map_err(|_| "Cannot initialize TLS")?,
            url,
            headers: headers(req)?,
        })
    }

    pub fn build(self, req: &Value, body: &str) -> Result<RequestBuilder> {
        let Self {
            client,
            mut url,
            mut headers,
        } = self;
        let options = &req["options"];
        let protocol = req["protocol"].as_str().unwrap_or("http");
        let default = if matches!(protocol, "http" | "sse") {
            "GET"
        } else {
            "POST"
        };
        let method = req["method"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(default);
        let method = Method::from_bytes(method.to_ascii_uppercase().as_bytes())
            .map_err(|_| "Invalid HTTP method")?;
        if method == Method::CONNECT {
            return Err("HTTP CONNECT is unavailable".into());
        }
        match protocol {
            "http" | "sse" => {
                if protocol == "sse" {
                    headers.insert(
                        header::ACCEPT,
                        HeaderValue::from_static("text/event-stream"),
                    );
                }
                let mode = options["bodyType"].as_str().unwrap_or("raw");
                if mode == "multipart" {
                    headers.remove(header::CONTENT_TYPE);
                } else if mode == "json" && !body.is_empty() {
                    parse_json(body)?;
                    headers
                        .entry(header::CONTENT_TYPE)
                        .or_insert(HeaderValue::from_static("application/json"));
                }
                let request = client.request(method, url).headers(headers);
                match mode {
                    "raw" | "text" | "" | "json" => Ok(if body.is_empty() {
                        request
                    } else {
                        request.body(body.to_owned())
                    }),
                    "base64" => Ok(request.body(decode(body)?)),
                    "form" => {
                        let data = parse_json(body)?;
                        let fields = data
                            .as_object()
                            .ok_or("Expected a JSON object of form fields")?;
                        Ok(request.form(fields))
                    }
                    "multipart" => Ok(request.multipart(multipart_form(body)?)),
                    _ => Err("Invalid HTTP body type".into()),
                }
            }
            "soap" => {
                let soap12 = options["soapVersion"] == "1.2";
                let action = options["soapAction"].as_str().filter(|s| !s.is_empty());
                let mut mime = if soap12 {
                    "application/soap+xml"
                } else {
                    "text/xml"
                }
                .to_owned();
                mime.push_str("; charset=utf-8");
                if let Some(action) = action {
                    if action.contains(['"', '\\']) {
                        return Err("Invalid SOAP action".into());
                    }
                    if soap12 {
                        mime.push_str(&format!("; action=\"{action}\""));
                    } else {
                        headers.insert("soapaction", value(&format!("\"{action}\""))?);
                    }
                }
                headers.entry(header::CONTENT_TYPE).or_insert(value(&mime)?);
                Ok(client
                    .request(method, url)
                    .headers(headers)
                    .body(body.to_owned()))
            }
            "graphql" => {
                let data = graphql(body, options)?;
                headers
                    .entry(header::ACCEPT)
                    .or_insert(HeaderValue::from_static(
                        "application/graphql-response+json, application/json",
                    ));
                if method == Method::GET {
                    for (key, value) in data.as_object().ok_or("Invalid GraphQL request")? {
                        let string;
                        let content = match value.as_str() {
                            Some(s) => s,
                            None => {
                                string = value.to_string();
                                &string
                            }
                        };
                        url.query_pairs_mut().append_pair(key, content);
                    }
                    if url.as_str().len() > 16 * 1024 {
                        return Err("GraphQL URL exceeds 16 KiB. Use POST".into());
                    }
                    Ok(client.get(url).headers(headers))
                } else if method == Method::POST {
                    Ok(client.post(url).headers(headers).json(&data))
                } else {
                    Err("Use GET or POST for GraphQL".into())
                }
            }
            "ai" => {
                let data = ai(body, options, &mut headers)?;
                Ok(client.post(url).headers(headers).json(&data))
            }
            _ => Err("Unknown HTTP protocol".into()),
        }
    }
}

fn value(s: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(s).map_err(|_| "Invalid HTTP header value".into())
}

fn headers(req: &Value) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    if !req["headers"].is_null() {
        let mut len = 0;
        for (key, raw) in req["headers"]
            .as_object()
            .ok_or("Headers must be a JSON object")?
        {
            let text = raw.as_str().ok_or("Headers must contain text")?;
            len += key.len() + text.len();
            if len > 64 * 1024 || headers.len() >= 128 {
                return Err("Too many or oversized HTTP headers".into());
            }
            let name = HeaderName::from_bytes(key.as_bytes()).map_err(|_| "Invalid header name")?;
            if matches!(
                name.as_str(),
                "host"
                    | "content-length"
                    | "transfer-encoding"
                    | "proxy-authorization"
                    | "connection"
                    | "upgrade"
                    | "te"
                    | "trailer"
            ) {
                return Err("Remove connection and framing headers managed by Voyager".into());
            }
            let mut field = value(text)?;
            field.set_sensitive(true);
            if headers.insert(name, field).is_some() {
                return Err("Duplicate HTTP header name".into());
            }
        }
    }
    let auth = &req["options"]["auth"];
    if auth.is_null() || auth["type"] == "none" {
        return Ok(headers);
    }
    let mut field = match auth["type"].as_str() {
        Some("basic") => {
            let user = auth["username"].as_str().ok_or("Missing Basic username")?;
            if user.contains(':') {
                return Err("Invalid Basic username".into());
            }
            let password = auth["password"].as_str().unwrap_or_default();
            value(&format!(
                "Basic {}",
                STANDARD.encode(format!("{user}:{password}"))
            ))?
        }
        Some("bearer") => {
            let token = auth["token"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing bearer token")?;
            value(&format!("Bearer {token}"))?
        }
        _ => return Err("Unknown HTTP authentication type".into()),
    };
    field.set_sensitive(true);
    if headers.insert(header::AUTHORIZATION, field).is_some() {
        return Err("Provide only one Authorization header".into());
    }
    Ok(headers)
}

fn parse_json(body: &str) -> Result<Value> {
    serde_json::from_str(body).map_err(|_| "Invalid JSON payload".into())
}

fn decode(data: &str) -> Result<Vec<u8>> {
    STANDARD
        .decode(data)
        .map_err(|_| "Invalid base64 payload".into())
}

fn multipart_form(body: &str) -> Result<multipart::Form> {
    let Value::Object(fields) = parse_json(body)? else {
        return Err("Expected a JSON object of multipart fields".into());
    };
    if fields.len() > 128 {
        return Err("Too many multipart fields".into());
    }
    let mut form = multipart::Form::new();
    for (name, field) in fields {
        if name.contains(['\r', '\n', '\0']) {
            return Err("Invalid multipart field name".into());
        }
        if let Value::String(text) = field {
            form = form.text(name, text);
        } else {
            let data = field["base64"]
                .as_str()
                .ok_or("Multipart file requires inline base64")?;
            let file = field["filename"]
                .as_str()
                .ok_or("Missing multipart filename")?;
            if file.contains(['\n', '\r', '\0', '/', '\\']) {
                return Err("Provide a filename without a path".into());
            }
            let mime = field["contentType"]
                .as_str()
                .unwrap_or("application/octet-stream");
            let part = multipart::Part::bytes(decode(data)?)
                .file_name(file.to_owned())
                .mime_str(mime)
                .map_err(|_| "Invalid multipart content type")?;
            form = form.part(name, part);
        }
    }
    Ok(form)
}

fn graphql(body: &str, options: &Value) -> Result<Value> {
    let mut data = match serde_json::from_str::<Value>(body) {
        Ok(value) if value["query"].is_string() => value,
        _ if !body.trim().is_empty() => json!({"query":body}),
        _ => return Err("Missing GraphQL query".into()),
    };
    if let Some(variables) = options.get("variables").filter(|v| !v.is_null()) {
        data["variables"] = match variables {
            Value::String(text) => parse_json(text)?,
            other => other.clone(),
        };
    }
    if !data["variables"].is_null() && !data["variables"].is_object() {
        return Err("GraphQL variables must be a JSON object".into());
    }
    if let Some(name) = options["operationName"].as_str().filter(|s| !s.is_empty()) {
        data["operationName"] = json!(name);
    }
    Ok(data)
}

fn ai(body: &str, options: &Value, headers: &mut HeaderMap) -> Result<Value> {
    let provider = options["provider"].as_str().unwrap_or("openai");
    if provider == "anthropic" {
        headers
            .entry("anthropic-version")
            .or_insert(HeaderValue::from_static("2023-06-01"));
    }
    let mut data = if body.trim_start().starts_with('{') {
        parse_json(body)?
    } else {
        let model = options["model"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Choose a model or provide a JSON body")?;
        let mut request =
            json!({"model":model, "messages":[{"role":"user", "content":body}], "stream":false});
        match provider {
            "anthropic" => {
                request["max_tokens"] = json!(options["maxTokens"].as_u64().unwrap_or(1024))
            }
            "openai" | "ollama" => {}
            _ => return Err("Use a JSON body for this AI provider".into()),
        }
        request
    };
    if let Some(stream) = options["stream"].as_bool() {
        data["stream"] = json!(stream);
    }
    if data.to_string().len() > LIMIT {
        return Err("AI request exceeds 512 KiB".into());
    }
    Ok(data)
}
