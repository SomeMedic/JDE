//! Voyager runs for the lifetime of one signed editor tab. All network and database
//! libraries live in this executable, outside the editor process and Cargo workspace.
#![forbid(unsafe_code)]

mod session;
mod storage;

use jde_module_sdk::{Context, Permission, Request, Value, json, serve};
use session::Jobs;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

fn template() -> String {
    include_str!("../ui/index.html")
        .replace(
            "<!--STYLE-->",
            concat!("<style>", include_str!("../ui/style.css"), "</style>"),
        )
        .replace(
            "<!--SCRIPT-->",
            concat!(
                "<script nonce=\"JDE_NONCE\">",
                include_str!("../ui/app.js"),
                "</script>"
            ),
        )
}

fn notice(ctx: &mut Context<'_>, body: &str) -> Result<(), String> {
    ctx.post_message(json!({"kind":"notice","body":body}))
}

fn main() -> std::io::Result<()> {
    serve(|ctx, task| {
        if task.command != "open" || !ctx.allows(Permission::Outbound) {
            return Err("permission_denied".into());
        }
        let ru = task.is_russian();
        let input = ctx.open_view(template())?;
        let mut jobs = Jobs::new(ru);
        let mut ready = false;
        while !ctx.cancelled() {
            // No timer on idle editors. Only wake for active streams and requests.
            jobs.drain(ctx)?;
            let event = if jobs.is_empty() {
                match input.recv() {
                    Ok(ev) => ev,
                    Err(_) => break,
                }
            } else {
                match input.recv_timeout(Duration::from_millis(12)) {
                    Ok(ev) => ev,
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => continue,
                }
            };
            let action = event["action"].as_str().unwrap_or_default();
            if action == "ready" && !ready {
                let state = ctx.load("workspace")?;
                ctx.post_message(json!({"kind":"init","profile":task.args["profile"],"locale":task.locale,"state":state}))?;
                if let Ok(connections) = ctx.call(Request::ListConnections) {
                    ctx.post_message(json!({"kind":"connections","connections":connections}))?;
                }
                ready = true;
            } else if ready
                && action == "run"
                && event["request"]["protocol"] == "mcp"
                && event["request"]["options"]["transport"] == "stdio"
            {
                let start = Instant::now();
                let result = ctx.call(Request::McpStdio {
                    program: event["request"]["url"].as_str().unwrap_or_default().into(),
                    body: event["request"]["body"].as_str().unwrap_or_default().into(),
                });
                jobs.result(ctx, &event["id"], result, start.elapsed())?;
            } else if ready && action == "cookies" {
                ctx.post_message(orbit_http::manage_cookies(&event))?;
            } else if ready
                && action == "run"
                && matches!(
                    event["request"]["protocol"].as_str(),
                    Some("mock" | "webhook")
                )
                && !ctx.allows(Permission::LoopbackListener)
            {
                ctx.post_message(json!({"kind":"error","id":event["id"],"body":
                    if ru { "Нет разрешения на локальный сервер" } else { "Local listener permission required" }}))?;
            } else if ready && action == "parseYaml" {
                let id = &event["id"];
                let reply = match parse_spec(event["body"].as_str().unwrap_or_default()) {
                    Some(data) => json!({"kind":"yaml","id":id,"data":data}),
                    None => json!({"kind":"yaml","id":id,"error":if ru {
                        "Проверьте синтаксис и размер YAML (до 512 КиБ)."
                    } else { "Check the YAML syntax and size (up to 512 KiB)." }}),
                };
                ctx.post_message(reply)?;
            } else if ready && action == "persist" {
                let outcome = storage::workspace(event["state"].clone())
                    .and_then(|v| ctx.store("workspace", v));
                if outcome.is_err() {
                    notice(
                        ctx,
                        if ru {
                            "Не удалось сохранить коллекцию в этом профиле. Экспортируйте изменения."
                        } else {
                            "Could not save this profile. Export the collection to keep your changes."
                        },
                    )?;
                }
            } else if ready
                && action == "run"
                && event["request"]["connection"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            {
                let start = Instant::now();
                let result = saved_connection(ctx, &event["request"], ru);
                jobs.result(ctx, &event["id"], result, start.elapsed())?;
            } else if ready {
                jobs.handle(ctx, event)?;
            }
        }
        Ok(Value::Null)
    })
}

/// The broker binds the Keychain token to the exact HTTPS origin and never
/// returns it to this process. Do not silently downgrade an unsupported request.
fn saved_connection(ctx: &mut Context<'_>, req: &Value, ru: bool) -> Result<Value, String> {
    if req["protocol"] != "http"
        || req["options"]["followRedirects"] == true
        || [
            "proxyUrl",
            "proxyUsername",
            "proxyPassword",
            "clientCert",
            "clientKey",
            "caPem",
            "identityPem",
            "unixSocket",
        ]
        .iter()
        .any(|k| !req["options"][*k].is_null())
        || !matches!(
            req["options"]["bodyType"].as_str(),
            None | Some("raw" | "json" | "none" | "text")
        )
    {
        return Err(if ru {
            "Для связки ключей выберите HTTPS, текст или JSON и отключите переадресацию."
        } else {
            "Keychain requires HTTPS with raw text or JSON and redirects disabled."
        }
        .into());
    }
    let mut headers = req["headers"].as_object().cloned().unwrap_or_default();
    if req["options"]["bodyType"] == "json"
        && !headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("content-type"))
    {
        headers.insert("Content-Type".into(), json!("application/json"));
    }
    let mut result = ctx.call(Request::ConnectedHttp {
        url: req["url"].as_str().unwrap_or_default().into(),
        method: req["method"].as_str().unwrap_or("GET").into(),
        body: req["body"].as_str().unwrap_or_default().into(),
        headers: Value::Object(headers),
        connection: req["connection"].as_str().unwrap_or_default().into(),
    })?;
    result["bytes"] = json!(result["body"].as_str().map(str::len));
    Ok(result)
}

/// Parse one in-memory specification. Never read remote or filesystem references.
fn parse_spec(body: &str) -> Option<Value> {
    if body.len() > 512 * 1024 {
        return None;
    }
    let mut budget = serde_saphyr::Budget::default();
    budget.max_depth = 48;
    budget.max_documents = 1;
    budget.max_events = 90_000;
    budget.max_aliases = 128;
    budget.max_nodes = 48_000;
    budget.max_total_scalar_bytes = 768 * 1024;
    let options = serde_saphyr::options! {
        budget: Some(budget),
        reject_unsupported_tags: true,
    };
    let value: Value = serde_saphyr::from_str_with_options(body, options).ok()?;
    (value.is_object() && serde_json::to_vec(&value).ok()?.len() <= 800 * 1024).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yaml_spec_is_one_bounded_mapping() {
        let doc = parse_spec("openapi: 3.1.0\npaths:\n  /health:\n    get: {}\n").unwrap();
        assert_eq!(doc["paths"]["/health"]["get"], json!({}));
        for input in [
            "one: [",
            "---\na: 1\n---\nb: 2",
            "[]",
            "a: !include missing",
        ] {
            assert!(parse_spec(input).is_none());
        }
        assert!(parse_spec(&"a".repeat(513 * 1024)).is_none());
    }
}
