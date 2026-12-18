//! Companion for check.py only. Do not include this executable in the sample package.
#![forbid(unsafe_code)]

use jde_module_sdk::{Value, json, serve};
use std::{fs, io::ErrorKind};

fn main() -> std::io::Result<()> {
    serve(|ctx, task| match task.command.as_str() {
        "direct" => {
            let path = task.args["file"].as_str().ok_or("missing_path")?;
            let denied = fs::read(path).is_err_and(|e| e.kind() == ErrorKind::PermissionDenied);
            let isolated = std::env::var_os("JDE_PROBE_SENTINEL").is_none();
            let write_denied = fs::write(format!("{path}.probe"), "unexpected").is_err();
            let spawn_denied = std::process::Command::new("/usr/bin/true")
                .status()
                .is_err();
            let bind_denied = std::net::TcpListener::bind("127.0.0.1:0").is_err();
            Ok(
                json!({ "denied": denied, "isolated": isolated, "write": write_denied, "fork": spawn_denied, "bind": bind_denied }),
            )
        }
        "cycle" => ctx.invoke("sample.probe", "ping", Value::Null),
        "tool" => {
            let result = ctx.run("echo", vec!["hello".into()])?;
            Ok(json!(result.stdout))
        }
        "https" => Ok(json!(
            ctx.http("https://example.com/", "GET", "", None)?.status
        )),
        "ask" => {
            let Some(name) = ctx.prompt("Your name")? else {
                return Ok(json!("dismissed"));
            };
            let Some(color) = ctx.choose("Color", vec!["Blue".into(), "Green".into()])? else {
                return Ok(json!("dismissed"));
            };
            Ok(json!(format!("{name} · {color}")))
        }
        "wait" => {
            ctx.progress(1, "Ready")?;
            loop {
                if task.args["cooperative"] == true {
                    ctx.check_cancelled()?;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        "peer" => {
            if ctx.available("sample.readme", "summary")? {
                ctx.invoke("sample.readme", "summary", Value::Null)
            } else {
                Ok(json!("unavailable"))
            }
        }
        "write" => {
            let digest = task.args["expected"].as_str().map(str::to_owned);
            let hash = ctx.write("note.txt", "Updated", digest)?;
            Ok(json!(hash))
        }
        // A simulated crash must never reach the SDK's normal completion path.
        "crash" => std::process::exit(42),
        "ping" => Ok(json!("pong")),
        _ => Err("unknown_command".into()),
    })
}
