//! The UI channel stays responsive while the dedicated worker owns database state.
#![forbid(unsafe_code)]
mod storage;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use jde_module_sdk::{Context, Permission, Value, json, serve};
use jde_strata::session::Session;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, RecvTimeoutError, TryRecvError},
};
use std::time::Duration;

fn template() -> String {
    // Keep SVG documents isolated from the webview and from each other's gradient IDs.
    let mut logos = String::new();
    for (id, asset) in [
        (
            "postgres",
            include_bytes!("../assets/engines/postgres.svg").as_slice(),
        ),
        (
            "mysql",
            include_bytes!("../assets/engines/mysql.svg").as_slice(),
        ),
        (
            "mariadb",
            include_bytes!("../assets/engines/mariadb.svg").as_slice(),
        ),
        (
            "sqlite",
            include_bytes!("../assets/engines/sqlite.svg").as_slice(),
        ),
        (
            "sqlserver",
            include_bytes!("../assets/engines/sqlserver.svg").as_slice(),
        ),
        (
            "oracle",
            include_bytes!("../assets/engines/oracle.svg").as_slice(),
        ),
    ] {
        logos.push_str(&format!(
            r#"<img data-engine="{id}" alt="" src="data:image/svg+xml;base64,"#
        ));
        STANDARD.encode_string(asset, &mut logos);
        logos.push_str("\">");
    }
    include_str!("../ui/index.html")
        .replace("<!--ENGINES-->", &logos)
        .replace(
            "<!--LOGO-->",
            include_str!("../../../port/preview/icons/pebble/strata.svg"),
        )
        .replace(
            "<!--STYLE-->",
            &format!(
                "<style>{}\n{}</style>",
                include_str!("../ui/fonts.css"),
                include_str!("../ui/style.css")
            ),
        )
        .replace(
            "<!--MODEL-->",
            &format!(
                "<script nonce=\"JDE_NONCE\">{}</script>",
                include_str!("../ui/model.js")
            ),
        )
        .replace(
            "<!--SCRIPT-->",
            &format!(
                "<script nonce=\"JDE_NONCE\">{}</script>",
                include_str!("../ui/app.js")
            ),
        )
}

struct Work {
    id: String,
    operation: String,
    args: Value,
    cancel: Arc<AtomicBool>,
}
struct Completed {
    id: String,
    operation: String,
    result: Result<Value, String>,
    status: Value,
}

fn response(ctx: &mut Context<'_>, id: &str, result: Result<Value, String>) -> Result<(), String> {
    match result {
        Ok(result) => {
            ctx.post_message(json!({"kind":"response","id":id,"ok":true,"result":result}))
        }
        Err(error) => ctx.post_message(json!({"kind":"response","id":id,"ok":false,"error":error})),
    }
}

fn envelope(event: &Value) -> Result<(String, String, Value), String> {
    let id = event["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .ok_or("invalid_request")?;
    let operation = event["operation"]
        .as_str()
        .filter(|s| {
            !s.is_empty() && s.len() <= 80 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
        .ok_or("invalid_request")?;
    let args = event.get("args").cloned().unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Err("invalid_request".into());
    }
    Ok((id.into(), operation.into(), args))
}

fn secret_key(id: &str) -> Result<String, String> {
    if id.len() > 64 || !jde_module_sdk::valid_id(id) {
        return Err("invalid_connection".into());
    }
    Ok(format!("connection.{id}"))
}

fn attach_secret(ctx: &mut Context<'_>, args: &mut Value) -> Result<(), String> {
    let config = &mut args["config"];
    if !needs_stored_secret(config) {
        return Ok(());
    }
    let id = config["id"].as_str().ok_or("invalid_connection")?;
    let saved = match ctx.secret_get(secret_key(id)?) {
        Ok(saved) => saved,
        Err(_) => {
            ctx.post_message(
                json!({"kind":"credential_warning","error":"stored_credentials_unavailable"}),
            )?;
            return Ok(());
        }
    };
    let Some(secret) = saved else {
        return Ok(());
    };
    let secret: Value = serde_json::from_str(&secret).map_err(|_| "invalid_credential")?;
    for (field, key) in [
        ("password", "password"),
        ("tlsPrivateKey", "privateKeyPem"),
        ("sshPassword", "password"),
        ("sshPrivateKey", "privateKey"),
    ] {
        let Some(value) = secret[field].as_str() else {
            continue;
        };
        let target = match field {
            "tlsPrivateKey" => &mut config["tls"][key],
            "sshPassword" | "sshPrivateKey" => {
                if !config["ssh"].is_object() {
                    continue;
                }
                &mut config["ssh"][key]
            }
            _ => &mut config[key],
        };
        if target.as_str().is_none_or(str::is_empty) {
            *target = json!(value);
        }
    }
    Ok(())
}

fn needs_stored_secret(config: &Value) -> bool {
    if config["engine"] == "sqlite" {
        return false;
    }
    let empty = |value: &Value| value.as_str().is_none_or(str::is_empty);
    empty(&config["password"])
        || (!empty(&config["tls"]["certificatePem"]) && empty(&config["tls"]["privateKeyPem"]))
        || (config["ssh"].is_object()
            && empty(&config["ssh"]["password"])
            && empty(&config["ssh"]["privateKey"]))
}

fn immediate(
    ctx: &mut Context<'_>,
    operation: &str,
    args: &Value,
    state: &mut Value,
) -> Option<Result<Value, String>> {
    Some(match operation {
        "save_connection" => {
            let mut next = state.clone();
            storage::save_connection(&mut next, &args["config"]).and_then(|saved| {
                ctx.store("workspace", next.clone())?;
                *state = next;
                Ok(json!({"connection":saved,"connections":state["connections"]}))
            })
        }
        "remove_connection" => {
            let id = args["id"].as_str().unwrap_or_default();
            let mut next = state.clone();
            if let Some(list) = next["connections"].as_array_mut() {
                list.retain(|v| v["id"] != id);
            }
            ctx.store("workspace", next.clone()).map(|()| {
                *state = next;
                json!({"connections":state["connections"]})
            })
        }
        "save_secret" => (|| {
            let id = args["id"].as_str().ok_or("invalid_connection")?;
            let key = secret_key(id)?;
            let mut secret = match ctx.secret_get(&key)? {
                Some(saved) => serde_json::from_str::<Value>(&saved)
                    .ok()
                    .filter(Value::is_object)
                    .ok_or("invalid_credential")?,
                None => json!({}),
            };
            for field in ["password", "tlsPrivateKey", "sshPassword", "sshPrivateKey"] {
                if let Some(value) = args["secret"][field].as_str() {
                    if value.len() > 16384 {
                        return Err("credential_limit_exceeded".into());
                    }
                    secret[field] = json!(value);
                }
            }
            ctx.secret_store(key, secret.to_string())?;
            Ok(json!({"saved":true}))
        })(),
        "get_secret" => (|| {
            let id = args["id"].as_str().ok_or("invalid_connection")?;
            Ok(json!({"saved":ctx.secret_get(secret_key(id)?)?.is_some()}))
        })(),
        "delete_secret" => (|| {
            let id = args["id"].as_str().ok_or("invalid_connection")?;
            ctx.secret_delete(secret_key(id)?)?;
            Ok(json!({"deleted":true}))
        })(),
        "read_file" => ctx
            .read_granted_file(args["key"].as_str().unwrap_or_default())
            .map(|text| json!({"text":text})),
        "file_grants" => ctx.file_grants(),
        "save_state" | "prepare_restart" => storage::workspace(args.get("state").unwrap_or(state))
            .and_then(|next| {
                ctx.store("workspace", next.clone())?;
                *state = next;
                Ok(json!({"ready":true}))
            }),
        _ => return None,
    })
}

fn main() -> std::io::Result<()> {
    if std::env::args().skip(1).eq(["--licenses"]) {
        print!("{}", include_str!("../THIRD-PARTY-NOTICES.txt"));
        return Ok(());
    }
    serve(|ctx, task| {
        if task.command != "open" {
            return Err("unknown_command".into());
        }
        if !ctx.allows(Permission::Interactive) || !ctx.allows(Permission::Outbound) {
            return Err("permission_denied".into());
        }
        let events = ctx.open_view(template())?;
        let mut state = storage::workspace(&ctx.load("workspace")?)?;
        let (send, work) = mpsc::sync_channel::<Work>(1);
        let (done, completed) = mpsc::sync_channel::<Completed>(1);
        let worker = std::thread::spawn(move || {
            let mut session = Session::new();
            while let Ok(request) = work.recv() {
                let result = session.handle(&request.operation, request.args, &request.cancel);
                let status = session.status();
                if done
                    .send(Completed {
                        id: request.id,
                        operation: request.operation,
                        result,
                        status,
                    })
                    .is_err()
                {
                    break;
                }
            }
            // Dedicated driver drop closes its connection and rolls back an unfinished transaction.
            drop(session);
        });
        let mut pending: Option<Arc<AtomicBool>> = None;
        let mut connected = false;
        let result = (|| -> Result<(), String> {
            loop {
                if ctx.cancelled() {
                    break;
                }
                match completed.try_recv() {
                    Ok(result) => {
                        pending = None;
                        connected = result.status["connected"] == true;
                        ctx.post_message(
                            json!({"kind":"progress","active":false,"operation":result.operation}),
                        )?;
                        ctx.post_message(json!({"kind":"session","status":result.status}))?;
                        response(ctx, &result.id, result.result)?;
                    }
                    Err(TryRecvError::Disconnected) => return Err("database_worker_failed".into()),
                    Err(TryRecvError::Empty) => {}
                }
                let event = match events.recv_timeout(if pending.is_some() {
                    Duration::from_millis(16)
                } else {
                    Duration::from_millis(250)
                }) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                match event["action"].as_str() {
                    Some("ready") => {
                        ctx.post_message(
                            json!({"kind":"state","locale":task.locale,"state":state}),
                        )?;
                        continue;
                    }
                    Some("persist") => {
                        match storage::workspace(&event["state"]) {
                            Ok(next) => {
                                ctx.store("workspace", next.clone())?;
                                state = next;
                            }
                            Err(error) => {
                                ctx.post_message(json!({"kind":"error","error":error}))?
                            }
                        }
                        continue;
                    }
                    Some("strata") => {}
                    _ => continue,
                }
                let (id, operation, mut args) = match envelope(&event) {
                    Ok(v) => v,
                    Err(error) => {
                        ctx.post_message(json!({"kind":"error","error":error}))?;
                        continue;
                    }
                };
                if operation == "cancel" {
                    if let Some(cancel) = &pending {
                        cancel.store(true, Ordering::Release);
                    }
                    response(ctx, &id, Ok(json!({"requested":pending.is_some()})))?;
                    continue;
                }
                if operation == "prepare_restart" && (pending.is_some() || connected) {
                    let error = if pending.is_some() {
                        "session_busy"
                    } else {
                        "disconnect_before_restart"
                    };
                    response(ctx, &id, Err(error.into()))?;
                    continue;
                }
                if let Some(result) = immediate(ctx, &operation, &args, &mut state) {
                    response(ctx, &id, result)?;
                    continue;
                }
                if pending.is_some() {
                    response(ctx, &id, Err("session_busy".into()))?;
                    continue;
                }
                if matches!(operation.as_str(), "connect" | "test_connection")
                    && ctx.allows(Permission::Secrets)
                    && let Err(error) = attach_secret(ctx, &mut args)
                {
                    response(ctx, &id, Err(error))?;
                    continue;
                }
                let cancel = Arc::new(AtomicBool::new(false));
                let job = Work {
                    id: id.clone(),
                    operation: operation.clone(),
                    args,
                    cancel: cancel.clone(),
                };
                send.try_send(job).map_err(|_| "session_busy")?;
                pending = Some(cancel);
                ctx.post_message(json!({"kind":"progress","active":true,"operation":operation}))?;
            }
            Ok(())
        })();
        if let Some(cancel) = pending {
            cancel.store(true, Ordering::Release);
        }
        drop(send);
        drop(completed);
        // Drivers have bounded timeouts. Closing the host invocation also kills a stuck module.
        let _ = worker.join();
        result?;
        Ok(Value::Null)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_unbounded_or_ambiguous_envelopes() {
        assert!(envelope(&json!({"id":"1","operation":"schema"})).is_ok());
        for input in [
            json!({"id":1,"operation":"query"}),
            json!({"id":"","operation":"query"}),
            json!({"id":"1","operation":"../run"}),
            json!({"id":"1","operation":"query","args":[]} ),
        ] {
            assert!(envelope(&input).is_err());
        }
    }
    #[test]
    fn secret_keys_cannot_escape_the_connection_namespace() {
        assert_eq!(secret_key("development").unwrap(), "connection.development");
        assert!(secret_key("../other").is_err());
        assert!(secret_key("").is_err());
    }
    #[test]
    fn local_and_complete_transient_credentials_do_not_depend_on_keychain() {
        assert!(!needs_stored_secret(&json!({"engine":"sqlite"})));
        assert!(!needs_stored_secret(
            &json!({"engine":"postgres","password":"transient"})
        ));
        assert!(needs_stored_secret(
            &json!({"engine":"postgres","password":""})
        ));
        assert!(needs_stored_secret(
            &json!({"engine":"postgres","password":"transient","ssh":{"password":"","privateKey":""}})
        ));
        assert!(!needs_stored_secret(
            &json!({"engine":"postgres","password":"transient","ssh":{"privateKey":"transient-key"}})
        ));
    }
}
