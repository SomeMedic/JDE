//! The module never receives a Docker socket or a general process capability.
//! Serialize CLI work through the cancellable broker. The terminal has its own
//! invocation-local channel, so a build cannot strand an interactive session.
#![forbid(unsafe_code)]
use jde_module_sdk::{Context, Permission, Request, Value, json, serve, valid_id};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

fn template() -> String {
    let css = [
        include_str!("../../strata/ui/fonts.css"),
        include_str!("../../pioneer/ui/vendor/xterm.css"),
        include_str!("../ui/style.css"),
        include_str!("../ui/hero.css"),
        include_str!("../ui/resources.css"),
    ]
    .join("\n");
    let js = [
        include_str!("../../pioneer/ui/vendor/xterm.js"),
        include_str!("../ui/model.js"),
        include_str!("../ui/resources.js"),
        include_str!("../ui/terminal.js"),
        include_str!("../ui/links.js"),
        include_str!("../ui/app.js"),
    ]
    .join("\n;\n");
    include_str!("../ui/index.html")
        .replace("<!--STYLE-->", &css)
        .replace(
            "<!--SHUTTLE-->",
            include_str!("../../../port/preview/icons/pebble/buran.svg"),
        )
        .replace("<!--ICONS-->", include_str!("../../pioneer/ui/icons.svg"))
        .replace("<!--RESOURCES-->", include_str!("../ui/icons.svg"))
        .replace("<!--SCRIPT-->", &js)
}

fn preferences(v: &Value) -> Value {
    let engine = v["engine"]
        .as_str()
        .filter(|id| {
            matches!(
                *id,
                "jde-buran" | "colima" | "desktop-linux" | "orbstack" | "default"
            )
        })
        .unwrap_or("jde-buran");
    let number = |key: &str, min, max, fallback| {
        v[key]
            .as_u64()
            .filter(|n| (min..=max).contains(n))
            .unwrap_or(fallback)
    };
    json!({"engine":engine,"cpu":number("cpu",1,16,2),"memory":number("memory",1,64,2),
        "disk":number("disk",8,512,16),"refresh":number("refresh",3,60,5)})
}

fn respond(ctx: &mut Context<'_>, id: &str, result: Result<Value, String>) -> Result<(), String> {
    let message = match result {
        Ok(value) => json!({"kind":"response","id":id,"ok":true,"result":value}),
        Err(error) => json!({"kind":"response","id":id,"ok":false,"error":error}),
    };
    ctx.post_message(message)
}

struct Job {
    id: String,
    key: u64,
    poll: Instant,
}

fn run(ctx: &mut Context<'_>, ru: bool) -> Result<Value, String> {
    let events = ctx.open_view(template())?;
    let mut job: Option<Job> = None;
    while !ctx.cancelled() {
        if let Some(active) = job.as_mut()
            && Instant::now() >= active.poll
        {
            let result = ctx.job_poll(active.key)?;
            if result["state"] == "running" {
                active.poll = Instant::now() + Duration::from_millis(50);
            } else {
                let reply = match result["error"].as_str() {
                    Some(e) => Err(e.to_owned()),
                    None => Ok(result["result"].clone()),
                };
                respond(ctx, &active.id, reply)?;
                job = None;
            }
        }
        let timeout = job.as_ref().map_or(Duration::from_millis(250), |active| {
            active.poll.saturating_duration_since(Instant::now())
        });
        let mut input = match events.recv_timeout(timeout) {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match input["action"].as_str() {
            Some("ready") => {
                let prefs = preferences(&ctx.load("preferences")?);
                ctx.post_message(
                    json!({"kind":"state","locale":if ru {"ru"} else {"en"},"settings":prefs}),
                )?;
            }
            Some("cancel") => {
                if let Some(active) = job.as_ref()
                    && input["id"] == active.id
                {
                    ctx.job_cancel(active.key)?;
                }
            }
            Some("buran") => {
                let args = input["args"].take();
                let Some(id) = input["id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 96)
                else {
                    continue;
                };
                let op = input["operation"].as_str().unwrap_or_default();
                let result =
                    if !valid_id(op) || !args.is_object() || args.to_string().len() > 256 * 1024 {
                        Err("invalid_request".into())
                    } else if op == "preferences" {
                        let prefs = preferences(&args);
                        ctx.store("preferences", prefs.clone()).map(|()| prefs)
                    } else {
                        let request = Request::Containers {
                            operation: op.into(),
                            args,
                        };
                        if op.starts_with("shell_") {
                            ctx.call(request)
                        } else if job.is_some() {
                            Err("operation_in_progress".into())
                        } else {
                            match ctx.job_start(request) {
                                Ok(key) => {
                                    job = Some(Job {
                                        id: id.into(),
                                        key,
                                        poll: Instant::now() + Duration::from_millis(20),
                                    });
                                    continue;
                                }
                                Err(e) => Err(e),
                            }
                        }
                    };
                respond(ctx, id, result)?;
            }
            _ => {}
        }
    }
    Ok(Value::Null)
}

fn main() -> std::io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--licenses") => {
            print!("{}", include_str!("../THIRD-PARTY-NOTICES.txt"));
            return Ok(());
        }
        Some("--render") => {
            print!("{}", template());
            return Ok(());
        }
        _ => {}
    }
    serve(|ctx, task| {
        if task.command != "open" {
            return Err("unknown_command".into());
        }
        if !ctx.allows(Permission::Interactive) || !ctx.allows(Permission::Containers) {
            return Err("permission_denied".into());
        }
        run(ctx, task.is_russian())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_bundle_fits_the_host() {
        let html = template();
        assert!(html.len() < 800 * 1024, "{} bytes", html.len());
        assert!(html.contains("<!--CSP-->"));
        assert_eq!(html.matches("nonce=\"JDE_NONCE\"").count(), 1);
        assert_eq!(html.matches("</script>").count(), 1);
        assert!(html.contains("BuranResources") && html.contains("BuranTerminal"));
    }
    #[test]
    fn preferences_never_store_secrets_commands_or_mount_consent() {
        let prefs = preferences(
            &json!({"engine":"ssh://remote","cpu":18,"memory":4,"password":"secret","share":true,"op":"vm_start"}),
        );
        assert_eq!(
            prefs,
            json!({"engine":"jde-buran","cpu":2,"memory":4,"disk":16,"refresh":5})
        );
    }
}
