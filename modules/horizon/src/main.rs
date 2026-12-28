//! Horizon persists a small, nonsecret browser library in the host's per-project
//! store. Only the signed offline control panel receives these messages. WebKit
//! owns page content, cookies, site permissions, downloads and network I/O.
#![forbid(unsafe_code)]
mod library;
mod servers;

use jde_module_sdk::{Context, Permission, Value, json, serve};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

fn template() -> String {
    let css = [
        include_str!("../../strata/ui/fonts.css"),
        include_str!("../ui/style.css"),
        include_str!("../ui/inspector.css"),
    ]
    .join("\n");
    let js = [
        include_str!("../ui/inspector.js"),
        include_str!("../ui/app.js"),
    ]
    .join("\n;\n");
    include_str!("../ui/index.html")
        .replace("/*CSS*/", &css)
        .replace(
            "<!--TRANSIT-->",
            include_str!("../../../port/preview/icons/pebble/horizon.svg"),
        )
        .replace("/*JS*/", &js)
}

struct Session {
    revision: u64,
    project: String,
    servers: Vec<Value>,
    value: Value,
}

impl Session {
    fn load(ctx: &mut Context<'_>) -> Result<Self, String> {
        let mut saved = ctx.workspace_load()?;
        let project = saved["name"].as_str().ok_or("invalid_data")?.to_owned();
        let revision = saved["revision"].as_u64().ok_or("invalid_data")?;
        let value = if revision == 0 && saved["value"].is_null() {
            library::initial()
        } else {
            library::checked(saved["value"].take())?
        };
        // A missing, unreadable or malformed manifest never blocks the browser.
        let servers = ctx
            .read("package.json")
            .map(|file| servers::suggestions(&file.text))
            .unwrap_or_default();
        Ok(Self {
            revision,
            project,
            servers,
            value,
        })
    }

    fn save(&mut self, ctx: &mut Context<'_>, mut input: Value) -> Result<(), String> {
        if input["revision"].as_u64() != Some(self.revision) {
            return Err("conflict".into());
        }
        let data = input
            .get_mut("args")
            .and_then(|args| args.get_mut("value"))
            .ok_or("invalid_request")?;
        let next = library::checked(data.take())?;
        // The broker commits under lock. A stale or failed save cannot advance
        // the running session or replace another window's accepted snapshot.
        self.revision = ctx.workspace_save(self.revision, library::snapshot(&next))?;
        self.value = next;
        Ok(())
    }

    fn state(&self, id: &str, locale: &str) -> Value {
        json!({"kind":"state", "id":id, "locale":locale, "revision":self.revision,
            "project":self.project, "servers":self.servers, "value":self.value})
    }
}

fn run(ctx: &mut Context<'_>, locale: &str) -> Result<Value, String> {
    let events = ctx.open_view(template())?;
    let mut session: Option<Session> = None;
    while !ctx.cancelled() {
        let input = match events.recv_timeout(Duration::from_millis(250)) {
            Ok(value) => value,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let id = input["id"].as_str().unwrap_or_default();
        if id.len() > 64 || id.chars().any(char::is_control) {
            continue;
        }
        let id = id.to_owned();
        let operation = match input["action"].as_str() {
            Some("ready") => "reload",
            Some("horizon") => input["operation"].as_str().unwrap_or_default(),
            _ => continue,
        };
        let result = match operation {
            "reload" => {
                session = None;
                Session::load(ctx).map(|loaded| session = Some(loaded))
            }
            "save" if !id.is_empty() => match &mut session {
                Some(current) => current.save(ctx, input),
                None => Err("conflict".into()),
            },
            _ => Err("invalid_request".into()),
        };
        match result {
            Ok(()) => {
                ctx.post_message(session.as_ref().ok_or("invalid_data")?.state(&id, locale))?
            }
            Err(error) => ctx.post_message(json!({
                "kind":"response","id":id,"locale":locale,"error":error
            }))?,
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
        if ![
            Permission::Interactive,
            Permission::ReadProject,
            Permission::Outbound,
        ]
        .into_iter()
        .all(|permission| ctx.allows(permission))
        {
            return Err("permission_denied".into());
        }
        run(ctx, if task.is_russian() { "ru" } else { "en" })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_shell_fits_signed_host_and_embeds_transit() {
        let page = template();
        assert!(page.len() < 800 * 1024, "{} bytes", page.len());
        assert_eq!(page.matches("<!--CSP-->").count(), 1);
        assert_eq!(page.matches("nonce=\"JDE_NONCE\"").count(), 1);
        assert_eq!(page.matches("</script>").count(), 1);
        assert!(page.contains("Horizon · Transit"));
        assert!(!page.contains("/*JS*/") && !page.contains("/*CSS*/"));
    }
}
