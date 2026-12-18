//! Server requests on the operation's SSE response. No roots, URL actions,
//! sampling or credentials. Answers never enter the event stream or history.
use super::{Receiver, Result, Value, json};
use std::sync::mpsc::TryRecvError;

pub(super) struct Peer<'a> {
    input: &'a Receiver<Value>,
    pub forms: bool,
    requests: usize,
    displayed: usize,
}

impl<'a> Peer<'a> {
    pub fn new(input: &'a Receiver<Value>) -> Self {
        Self {
            input,
            forms: false,
            requests: 0,
            displayed: 0,
        }
    }

    pub async fn answer(
        &mut self,
        message: &Value,
        origin: String,
        emit: &mut dyn FnMut(Value),
    ) -> Result<Value> {
        self.requests += 1;
        if self.requests > 64 {
            return Err("Too many MCP server requests".into());
        }
        let id = &message["id"];
        if !(id.is_i64() || id.is_u64() || id.as_str().is_some_and(|s| s.len() <= 256))
            || message.get("result").is_some()
            || message.get("error").is_some()
        {
            return Err("Malformed MCP server request".into());
        }
        let mut reply = json!({"jsonrpc":"2.0","id":id});
        match message["method"].as_str() {
            Some("ping") => reply["result"] = json!({}),
            Some("elicitation/create") if self.forms => {
                let params = &message["params"];
                reply["result"] = if self.displayed < 4 && displayable(params) {
                    self.displayed += 1;
                    self.prompt(params, origin, emit).await
                } else {
                    json!({"action":"decline"})
                };
            }
            _ => reply["error"] = json!({"code":-32601,"message":"Unsupported MCP client method"}),
        }
        Ok(reply)
    }

    // The outer request's deadline and cancellation cover the user's response.
    async fn prompt(&self, params: &Value, origin: String, emit: &mut dyn FnMut(Value)) -> Value {
        let schema = &params["requestedSchema"];
        emit(
            json!({"kind":"mcpElicit","origin":origin,"step":self.displayed,
            "message":params["message"],"schema":schema}),
        );
        loop {
            match self.input.try_recv() {
                Ok(event) if event["action"] == "send" && event["step"] == self.displayed => {
                    let content = &event["content"];
                    return match event["choice"].as_str() {
                        Some("accept") if valid_content(schema, content) => {
                            json!({"action":"accept","content":content})
                        }
                        Some("decline") => json!({"action":"decline"}),
                        _ => json!({"action":"cancel"}),
                    };
                }
                Ok(_) => continue,
                Err(TryRecvError::Disconnected) => return json!({"action":"cancel"}),
                Err(TryRecvError::Empty) => tokio::time::sleep(crate::POLL).await,
            }
        }
    }
}

fn displayable(params: &Value) -> bool {
    let schema = &params["requestedSchema"];
    if params.get("mode").is_some_and(|v| v != "form")
        || params.get("url").is_some()
        || !params["message"].is_string()
        || schema["type"] != "object"
        || params.to_string().len() > 32 * 1024
    {
        return false;
    }
    let Some(fields) = schema["properties"].as_object() else {
        return false;
    };
    let normalized: String = params
        .to_string()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if [
        "password",
        "passphrase",
        "secret",
        "apikey",
        "accesskey",
        "token",
        "credential",
        "privatekey",
        "creditcard",
        "otpcode",
        "парол",
        "ключдоступа",
        "токен",
        "секрет",
    ]
    .iter()
    .any(|word| normalized.contains(word))
    {
        return false;
    }
    fields.len() <= 32
        && fields.values().all(|prop| {
            matches!(
                prop["type"].as_str(),
                Some("number" | "integer" | "string" | "boolean")
            ) || prop["type"] == "array"
                && prop["items"]["type"] == "string"
                && prop["items"]["enum"].is_array()
        })
        && schema.get("required").is_none_or(|required| {
            required.as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|k| k.as_str().is_some_and(|name| fields.contains_key(name)))
            })
        })
}

fn valid_content(schema: &Value, content: &Value) -> bool {
    let Some(values) = content.as_object() else {
        return false;
    };
    content.to_string().len() <= 32 * 1024
        && schema["required"].as_array().is_none_or(|keys| {
            keys.iter()
                .all(|key| key.as_str().is_some_and(|s| values.contains_key(s)))
        })
        && values.iter().all(|(name, v)| {
            let rule = &schema["properties"][name];
            if rule["enum"].as_array().is_some_and(|set| !set.contains(v))
                || rule["oneOf"]
                    .as_array()
                    .is_some_and(|set| !set.iter().any(|choice| choice["const"] == *v))
            {
                return false;
            }
            match rule["type"].as_str() {
                Some("boolean") => v.is_boolean(),
                Some("array") => v.as_array().is_some_and(|items| {
                    rule["items"]["enum"].as_array().is_some_and(|choices| {
                        items
                            .iter()
                            .all(|item| item.is_string() && choices.contains(item))
                    }) && in_range(rule, items.len() as f64, "minItems", "maxItems")
                }),
                Some("string") => v.as_str().is_some_and(|s| {
                    in_range(rule, s.chars().count() as f64, "minLength", "maxLength")
                }),
                Some("number" | "integer") => v.as_f64().is_some_and(|n| {
                    (rule["type"] != "integer" || n.fract() == 0.)
                        && in_range(rule, n, "minimum", "maximum")
                }),
                _ => false,
            }
        })
}

fn in_range(rule: &Value, n: f64, min: &str, max: &str) -> bool {
    rule[min].as_f64().is_none_or(|x| n >= x) && rule[max].as_f64().is_none_or(|x| n <= x)
}
