//! Nexus ships separately. SDK calls stay on the main loop, network I/O on one worker.
#![forbid(unsafe_code)]
mod cache;
mod mongo;
mod session;
mod storage;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use jde_module_sdk::{Context, Permission, Value, json, serve};
use session::{Job, Session};
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::time::Duration;
use storage::{Config, Workspace};
use tokio::sync::oneshot;

fn template() -> String {
    let styles = [
        include_str!("../../strata/ui/fonts.css"),
        include_str!("../ui/style.css"),
        include_str!("../ui/documents.css"),
        include_str!("../ui/query.css"),
        include_str!("../ui/redis.css"),
    ]
    .join("\n");
    let scripts = [
        include_str!("../ui/parser.js"),
        include_str!("../ui/documents.js"),
        include_str!("../ui/query.js"),
        include_str!("../ui/redis.js"),
        include_str!("../ui/navigation.js"),
        include_str!("../ui/app.js"),
    ]
    .join("\n;\n");
    include_str!("../ui/index.html")
        .replace("<!--STYLE-->", &styles)
        .replace("<!--ICONS-->", include_str!("../ui/icons.svg"))
        .replace(
            "<!--FUSION-->",
            include_str!("../../../port/preview/brand/nexus/Fusion.svg"),
        )
        .replace(
            "<!--MONO-->",
            include_str!("../../../port/preview/brand/nexus/Fusion-mono.svg"),
        )
        .replace(
            "<!--MONGO-->",
            &STANDARD.encode(include_bytes!("../ui/mongodb.svg")),
        )
        .replace(
            "<!--REDIS-->",
            &STANDARD.encode(include_bytes!("../ui/redis.svg")),
        )
        .replace("<!--SCRIPT-->", &scripts)
}
fn response(ctx: &mut Context<'_>, id: &str, result: Result<Value, String>) -> Result<(), String> {
    let message = match result {
        Ok(result) => json!({"kind":"response","id":id,"ok":true,"result":result}),
        Err(e) => json!({"kind":"response","id":id,"ok":false,"error":e}),
    };
    ctx.post_message(message)
}
struct Pending {
    id: String,
    op: String,
    ordered: bool,
    stop: Option<oneshot::Sender<()>>,
}
fn envelope(input: &Value) -> Result<(&str, &str, Value), String> {
    let id = input["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 96)
        .ok_or("invalid_request")?;
    let op = input["operation"]
        .as_str()
        .filter(|s| {
            !s.is_empty() && s.len() <= 48 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
        .ok_or("invalid_request")?;
    // Neither the host JSON map nor the platform webview promises key order.
    // BSON equality, compound indexes and multi-field sorts depend on it.
    let args = if let Some(raw) = input["ordered"].as_str() {
        serde_json::from_str(raw).map_err(|_| "invalid_request")?
    } else {
        input.get("args").cloned().unwrap_or_else(|| json!({}))
    };
    if !args.is_object() || args.to_string().len() > 448 * 1024 {
        return Err("invalid_request".into());
    }
    Ok((id, op, args))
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
        let mut workspace = Workspace::load(ctx)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "worker_failed")?;
        let (send, mut work) = tokio::sync::mpsc::channel::<Job>(1);
        let (done, completed) = mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            runtime.block_on(async move {
                let mut session = Session::default();
                while let Some(job) = work.recv().await {
                    if done.send(session.run(job).await).is_err() {
                        break;
                    }
                }
            })
        });
        let mut pending: Option<Pending> = None;
        let result = (|| -> Result<(), String> {
            while !ctx.cancelled() {
                match completed.try_recv() {
                    Ok(result) => {
                        let p = pending.take().ok_or("worker_failed")?;
                        ctx.post_message(
                            json!({"kind":"progress","active":false,"operation":p.op}),
                        )?;
                        let result = result.map(|v| {
                            if p.ordered {
                                Value::String(v.to_string())
                            } else {
                                v
                            }
                        });
                        response(ctx, &p.id, result)?;
                    }
                    Err(TryRecvError::Disconnected) => return Err("worker_failed".into()),
                    Err(TryRecvError::Empty) => {}
                }
                let e = match events.recv_timeout(Duration::from_millis(if pending.is_some() {
                    12
                } else {
                    250
                })) {
                    Ok(e) => e,
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => continue,
                };
                match e["action"].as_str() {
                    Some("ready") => {
                        ctx.post_message(
                            json!({"kind":"state","locale":task.locale,"state":workspace}),
                        )?;
                        continue;
                    }
                    Some("persist") => {
                        if let Err(err) = workspace.persist(ctx, &e["state"]) {
                            ctx.post_message(json!({"kind":"error","error":err}))?
                        }
                        continue;
                    }
                    Some("nexus") => {}
                    _ => continue,
                }
                let (id, op, mut args) = match envelope(&e) {
                    Ok(v) => v,
                    Err(err) => {
                        ctx.post_message(json!({"kind":"error","error":err}))?;
                        continue;
                    }
                };
                if op == "cancel" {
                    let requested = pending
                        .as_mut()
                        .and_then(|p| p.stop.take())
                        .is_some_and(|s| s.send(()).is_ok());
                    response(ctx, id, Ok(json!({"requested":requested})))?;
                    continue;
                }
                if pending.is_some() {
                    response(ctx, id, Err("session_busy".into()))?;
                    continue;
                }
                if matches!(op, "save_connection" | "remove_connection") {
                    let changed = workspace.change(ctx, &args, op == "remove_connection");
                    response(ctx, id, changed)?;
                    continue;
                }
                let credentials = if matches!(op, "connect" | "test") {
                    let entry = match workspace.credentials(ctx, &args) {
                        Ok(v) => v,
                        Err(err) => {
                            response(ctx, id, Err(err))?;
                            continue;
                        }
                    };
                    args = Value::Null;
                    Some(entry)
                } else {
                    None
                };
                let (stopper, stop) = oneshot::channel();
                let request = Job {
                    operation: op.into(),
                    args,
                    credentials,
                    stop,
                };
                send.try_send(request).map_err(|_| "worker_failed")?;
                pending = Some(Pending {
                    ordered: e["ordered"].is_string(),
                    id: id.into(),
                    op: op.into(),
                    stop: Some(stopper),
                });
                ctx.post_message(json!({"kind":"progress","active":true,"operation":op}))?;
            }
            Ok(())
        })();
        drop(pending);
        drop(send);
        drop(completed);
        worker.join().map_err(|_| "worker_failed")?;
        result?;
        Ok(Value::Null)
    })
}
