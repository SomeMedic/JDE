//! Postman v2.1 helpers. Validate before the run, expand only on the final wire request.
use super::{Result, Url, Value, json, request};
use std::collections::BTreeMap;
use std::net::IpAddr;

fn fields<'a>(helper: &'a Value, origin: &Url) -> Result<(&'a str, BTreeMap<&'a str, &'a str>)> {
    let kind = helper["type"].as_str().ok_or("Missing auth type")?;
    let required: &[&str] = match kind {
        "noauth" => return Ok((kind, BTreeMap::new())),
        "bearer" => &["token"],
        "basic" | "digest" => &["username", "password"],
        "apikey" => &["in", "key", "value"],
        _ => return Err("Unsupported authentication helper"),
    };
    let loopback = origin
        .host_str()
        .and_then(|h| h.trim_matches(['[', ']']).parse::<IpAddr>().ok())
        .is_some_and(|ip| ip.is_loopback());
    if !(origin.scheme() == "https" || origin.scheme() == "http" && loopback) {
        return Err("Auth requires HTTPS or numeric loopback HTTP");
    }
    let mut fields = BTreeMap::new();
    for row in request::rows(&helper[kind])?
        .iter()
        .filter(|v| request::enabled(v))
    {
        let key = row["key"].as_str().ok_or("Invalid auth key")?;
        let value = row["value"].as_str().ok_or("Expected auth text")?;
        if !required.contains(&key) || fields.insert(key, value).is_some() {
            return Err("Unsupported or duplicate auth field");
        }
        if value.is_empty() || value.len() > 16_384 || value.chars().any(char::is_control) {
            return Err("Missing or invalid auth field");
        }
    }
    if fields.len() != required.len() {
        return Err("Missing authentication fields");
    }
    if kind == "apikey" && !matches!(fields["in"], "header" | "query") {
        return Err("Specify header or query for API key placement");
    }
    Ok((kind, fields))
}

pub(super) fn validate(helper: &Value, origin: &Url) -> Result<()> {
    fields(helper, origin).map(|_| ())
}

pub(super) fn apply(helper: &Value, scopes: &Value, req: &mut Value) -> Result<()> {
    let url = super::parse_url(req["url"].as_str().ok_or("Missing URL")?)?;
    let (kind, fields) = fields(helper, &url)?;
    if kind == "noauth" {
        return Ok(());
    }
    let headers = req["headers"].as_object().ok_or("Invalid headers")?;
    if headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("authorization"))
        || !req["signAuth"].is_null()
        || !req["options"]["auth"].is_null()
        || !req["aws"].is_null()
    {
        return Err("Conflicting request credentials");
    }
    let resolve = |k: &str| {
        let value = request::expand(fields[k], scopes)?;
        if value.is_empty()
            || value.len() > 16_384
            || value.chars().any(char::is_control)
            || value.contains("{{")
        {
            return Err("Missing or invalid resolved auth field");
        }
        Ok(value)
    };
    match kind {
        "bearer" => req["options"]["auth"] = json!({"type":"bearer","token":resolve("token")?}),
        "basic" | "digest" => {
            let username = resolve("username")?;
            if username.contains(':') {
                return Err("Invalid username");
            }
            let password = resolve("password")?;
            if kind == "basic" {
                req["options"]["auth"] =
                    json!({"type":"basic","username":username,"password":password});
            } else {
                req["signAuth"] = json!({"type":"digest","username":username,"token":password});
            }
        }
        "apikey" => {
            let key = resolve("key")?;
            let value = resolve("value")?;
            if fields["in"] == "query" {
                if key.trim().is_empty()
                    || url
                        .query_pairs()
                        .any(|(name, _)| name.eq_ignore_ascii_case(&key))
                {
                    return Err("Missing or duplicate API key parameter");
                }
                req["signAuth"] =
                    json!({"type":"key","placement":"query","header":key,"token":value});
            } else {
                request::header(&key, &value, &mut req["headers"])?;
            }
        }
        _ => return Err("Unsupported authentication helper"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wire(helper: Value) -> Result<Value> {
        let mut req =
            json!({"url":"https://example.test/?q=1","headers":{"existing":"value"},"options":{}});
        apply(
            &helper,
            &json!({"environment":{"secret":"temporary"}}),
            &mut req,
        )?;
        Ok(req)
    }
    #[test]
    fn resolves_secrets_only_for_the_selected_helper() {
        let req =
            wire(json!({"type":"bearer","bearer":[{"key":"token","value":"{{secret}}"}]})).unwrap();
        assert_eq!(req["options"]["auth"]["token"], "temporary");
        for kind in ["basic", "digest"] {
            let req=wire(json!({"type":kind,(kind):[{"key":"username","value":"sample"},{"key":"password","value":"{{secret}}"}]})).unwrap();
            assert_eq!(
                if kind == "basic" {
                    &req["options"]["auth"]["password"]
                } else {
                    &req["signAuth"]["token"]
                },
                "temporary"
            );
        }
        for placement in ["query", "header"] {
            let req=wire(json!({"type":"apikey","apikey":[{"key":"in","value":placement},{"key":"key","value":"X-Test"},{"key":"value","value":"{{secret}}"}]})).unwrap();
            assert_eq!(
                if placement == "query" {
                    &req["signAuth"]["token"]
                } else {
                    &req["headers"]["x-test"]
                },
                "temporary"
            );
            assert!(!req["url"].as_str().unwrap().contains("temporary"));
        }
    }

    #[test]
    fn rejects_insecure_or_ambiguous_helpers() {
        let bearer = json!({"type":"bearer","bearer":[{"key":"token","value":"{{secret}}"}]});
        for (origin, ok) in [
            ("http://[::1]:8080", true),
            ("http://127.0.0.1", true),
            ("http://localhost", false),
            ("http://example.test", false),
        ] {
            assert_eq!(validate(&bearer, &Url::parse(origin).unwrap()).is_ok(), ok);
        }
        for helper in [
            json!({"type":"oauth2"}),
            json!({"type":"bearer","bearer":[{"key":"token","value":"a"},{"key":"token","value":"b"}]}),
            json!({"type":"bearer","bearer":[{"key":"token","value":"{{absent}}"}]}),
            json!({"type":"apikey","apikey":[{"key":"in","value":"query"},{"key":"key","value":"Q"},{"key":"value","value":"private"}]}),
            json!({"type":"apikey","apikey":[{"key":"in","value":"header"},{"key":"key","value":"Existing"},{"key":"value","value":"private"}]}),
        ] {
            assert!(!wire(helper).unwrap_err().contains("private"));
        }
    }
}
