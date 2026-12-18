//! Accept only profile data. The view drops transient request state before posting.
//! Recheck sensitive names here so an older view cannot persist authentication data.
use serde_json::Value;

pub fn workspace(mut state: Value) -> Result<Value, String> {
    let obj = state.as_object_mut().ok_or("invalid_state")?;
    obj.retain(|key, _| {
        matches!(
            key.as_str(),
            "collections"
                | "globals"
                | "examples"
                | "environments"
                | "settings"
                | "history"
                | "environment"
                | "activeEnvironment"
                | "selectedEnvironment"
                | "version"
        )
    });
    scrub(&mut state);
    if serde_json::to_vec(&state)
        .map_err(|_| "invalid_state")?
        .len()
        > 480 * 1024
    {
        return Err("limit_exceeded".into());
    }
    Ok(state)
}

fn sensitive(key: &str) -> bool {
    let key = key.to_ascii_lowercase().replace(['-', '_', ' '], "");
    [
        "token",
        "password",
        "secret",
        "apikey",
        "authorization",
        "cookie",
        "identitypem",
        "clientkey",
        "privatekey",
        "filedata",
        "connectionparams",
        "oauthflow",
        "proxyurl",
        "proxyusername",
        "clientcert",
        "capem",
        "accesskey",
        "signauth",
        "mqttconnectproperties",
        "mqttproperties",
        "mqttwill",
        "scriptsenabled",
    ]
    .iter()
    .any(|s| key.contains(s))
}

fn scrub(v: &mut Value) {
    match v {
        Value::Array(values) => values.iter_mut().for_each(scrub),
        Value::Object(obj) => {
            if let Some(auth) = obj.get_mut("auth").and_then(Value::as_object_mut) {
                match auth.get("type").and_then(Value::as_str) {
                    Some("aws" | "edgegrid") => auth.retain(|name, _| name == "type"),
                    Some("jwt" | "oauth1" | "hawk" | "digest" | "key") => {
                        let api_key = auth["type"] == "key";
                        let jwt = auth["type"] == "jwt";
                        auth.retain(|name, value| match name.as_str() {
                            "type" => true,
                            "header" => api_key && value.is_string(),
                            "placement" => {
                                (api_key || jwt) && (value == "query" || value == "header")
                            }
                            "isBase64" => jwt && value.is_boolean(),
                            "algorithm" => matches!(
                                value.as_str().map(str::to_ascii_uppercase).as_deref(),
                                Some(
                                    "HS256"
                                        | "HS384"
                                        | "HS512"
                                        | "RS256"
                                        | "RS384"
                                        | "RS512"
                                        | "PS256"
                                        | "PS384"
                                        | "PS512"
                                        | "ES256"
                                        | "ES384"
                                        | "HMAC-SHA1"
                                        | "HMAC-SHA256"
                                        | "HMAC-SHA512"
                                        | "RSA-SHA256"
                                        | "RSA-SHA384"
                                        | "RSA-SHA512"
                                        | "SHA1"
                                        | "SHA256"
                                        | "MD5"
                                        | "SHA-256"
                                )
                            ),
                            _ => false,
                        });
                    }
                    _ => auth.retain(|key, _| {
                        matches!(
                            key.as_str(),
                            "type" | "connection" | "header" | "grant" | "clientAuth"
                        )
                    }),
                }
            }
            let protected = obj
                .get("key")
                .and_then(Value::as_str)
                .is_some_and(sensitive)
                || obj.get("type").is_some_and(|t| t == "secret");
            obj.retain(|k, v| {
                (k == "useCookies" && v.is_boolean())
                    || (!sensitive(k)
                        && !matches!(k.as_str(), "response" | "responses" | "rawResponse"))
            });
            for (key, value) in obj {
                if protected
                    && key == "value"
                    && !value
                        .as_str()
                        .is_some_and(|s| s.starts_with("{{") && s.ends_with("}}"))
                {
                    *value = Value::String(String::new());
                } else {
                    scrub(value)
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn signed_credentials_and_publish_metadata_are_session_local() {
        let state = workspace(json!({"collections":[{
            "auth":{"type":"jwt","payload":"hidden","jwtHeader":"hidden","algorithm":"HS256","placement":"query"},
            "folders":[{"auth":{"type":"oauth1","consumerKey":"hidden","tokenSecret":"hidden"}}],
            "requests":[{"auth":{"type":"hawk","ext":"hidden","id":"hidden","algorithm":"hidden"},
            "signAuth":{"payload":"hidden"},"options":{"mqttProperties":"hidden","mqttWill":"hidden","mqttConnectProperties":"hidden","mqttVersion":"5"}}]
        }]})).unwrap();
        let c = &state["collections"][0];
        assert_eq!(
            c["auth"],
            json!({"type":"jwt","algorithm":"HS256","placement":"query"})
        );
        assert_eq!(c["requests"][0]["options"], json!({"mqttVersion":"5"}));
        assert!(!state.to_string().contains("hidden"));
    }
    #[test]
    fn keeps_cookie_preference_without_persisting_cookie_values() {
        let state = workspace(json!({"globals":[{"key":"token","value":"hidden"}],
            "examples":[],"collections":[{"useCookies":false,"cookie":"hidden"},{"useCookies":"hidden"}]})).unwrap();
        assert_eq!(state["collections"][0]["useCookies"], false);
        assert_eq!(state["globals"][0]["value"], "");
        assert!(state["examples"].is_array());
        assert!(!state.to_string().contains("hidden"));
    }
    #[test]
    fn credentials_and_replies_never_become_profile_data() {
        let state=workspace(json!({"history":[{"response":"hidden","options":{"password":"hidden","identityPem":"hidden"}}],"environments":[{"variables":[{"key":"a","value":"hidden","type":"secret"}]}],"collections":[{"headers":[{"key":"X-Api-Key","value":"hidden"},{"key":"Authorization","value":"{{ref}}"}]}]})).unwrap();
        assert!(!state.to_string().contains("hidden"));
        assert!(state.to_string().contains("{{ref}}"));
        assert!(workspace(json!({"collections":["x".repeat(479*1024)]})).is_ok());
        assert!(workspace(json!({"collections":["x".repeat(480*1024)]})).is_err());
    }
}
