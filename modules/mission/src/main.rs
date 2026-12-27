//! One trusted JDE project per session. The webview sends commands, never a
//! filesystem root or a Git executable. Publish a change only after its CAS.
#![forbid(unsafe_code)]
mod model;

use jde_module_sdk::{Context, MAX_WORKSPACE_STATE, Permission, Value, json, serve};
use std::collections::VecDeque;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

fn template() -> String {
    let css = [
        include_str!("../../strata/ui/fonts.css"),
        include_str!("../ui/style.css"),
        include_str!("../ui/hero.css"),
        include_str!("../ui/detail.css"),
    ]
    .join("\n");
    let js = [
        include_str!("../ui/model.js"),
        include_str!("../ui/icons.js"),
        include_str!("../ui/detail.js"),
        include_str!("../ui/views.js"),
        include_str!("../ui/dialogs.js"),
        include_str!("../ui/linear.js"),
        include_str!("../ui/app.js"),
    ]
    .join("\n;\n");
    include_str!("../ui/index.html")
        .replace("<!--STYLE-->", &css)
        .replace("<!--ICONS-->", include_str!("../../pioneer/ui/icons.svg"))
        .replace(
            "<!--ORBIT-->",
            include_str!("../../../port/preview/icons/pebble/mission.svg"),
        )
        .replace("<!--SCRIPT-->", &js)
}

// Bounded by bytes as well as command count. Snapshots never leave this process.
#[derive(Default)]
struct History(VecDeque<String>);

impl History {
    fn push(&mut self, state: &Value) {
        self.0.push_back(state.to_string());
        while self.0.len() > 30
            || self.0.iter().map(String::len).sum::<usize>() > 2 * MAX_WORKSPACE_STATE
        {
            self.0.pop_front();
        }
    }
    fn last(&self) -> Result<Value, String> {
        self.0
            .back()
            .ok_or("not_found")?
            .parse()
            .map_err(|_| "invalid_state".into())
    }
}

#[derive(Default)]
struct Session {
    state: Value,
    revision: u64,
    undo: History,
    redo: History,
    upload: String,
}

impl Session {
    fn load(&mut self, ctx: &mut Context<'_>) -> Result<(), String> {
        let mut saved = ctx.workspace_load()?;
        let revision = saved["revision"].as_u64().ok_or("invalid_data")?;
        let state = if revision == 0 && saved["value"].is_null() {
            model::initial(saved["name"].as_str().unwrap_or("Mission"))
        } else {
            saved["value"].take()
        };
        model::validate(&state)?;
        *self = Self {
            state,
            revision,
            ..Default::default()
        };
        Ok(())
    }

    fn command(&mut self, ctx: &mut Context<'_>, input: &Value) -> Result<Option<Value>, String> {
        let op = input["operation"].as_str().ok_or("invalid_request")?;
        let args = &input["args"];
        if op == "reload" {
            self.load(ctx)?;
            return Ok(None);
        }
        if self.state.is_null() || input["revision"] != self.revision {
            return Err("conflict".into());
        }
        let next = match op {
            "gitInfo" => {
                let status = git(ctx, "status", json!({"limit":1}))?;
                let history = git(ctx, "history", json!({"limit":32}))?;
                let commits: Vec<_> = history["commits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| json!({"hash":c["oid"],"subject":c["summary"]}))
                    .collect();
                return Ok(Some(
                    json!({"branch":status["repository"]["branch"],"commits":commits}),
                ));
            }
            "read" => {
                let path = args["path"].as_str().ok_or("invalid_path")?;
                let linked = self.state["tasks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|task| {
                        task["files"]
                            .as_array()
                            .is_some_and(|files| files.iter().any(|f| f == path))
                    });
                if !linked {
                    return Err("invalid_path".into());
                }
                let text = ctx.read(path)?.text;
                if text.len() > 256 * 1024 {
                    return Err("limit_exceeded".into());
                }
                return Ok(Some(Value::String(text)));
            }
            "branch" => {
                let patch = json!({"id":args["id"],"branch":args["branch"]});
                let proposal = model::apply(&self.state, "update", &patch)?;
                if args["branch"].as_str().is_none_or(str::is_empty) {
                    return Err("invalid_branch".into());
                }
                // Never repeat a Git side effect on a CAS retry.
                if ctx.workspace_load()?["revision"] != self.revision {
                    return Err("conflict".into());
                }
                git(ctx, "create_branch", json!({"branch":args["branch"]}))?;
                proposal
            }
            "undo" => self.undo.last()?,
            "redo" => self.redo.last()?,
            "importPart" | "import" => {
                let part = args["part"].as_str().ok_or("invalid_request")?;
                if args["first"] == true {
                    self.upload.clear();
                }
                if self.upload.len() + part.len() > MAX_WORKSPACE_STATE {
                    self.upload.clear();
                    return Err("limit_exceeded".into());
                }
                self.upload.push_str(part);
                if op == "importPart" {
                    return Ok(Some(Value::Null));
                }
                let state = std::mem::take(&mut self.upload)
                    .parse::<Value>()
                    .map_err(|_| "invalid_data")?;
                model::validate(&state)?;
                state
            }
            _ => model::apply(&self.state, op, args)?,
        };
        let revision = ctx
            .workspace_save(self.revision, next.clone())
            .map_err(|err| {
                if op == "branch" {
                    "branch_unlinked".to_string()
                } else {
                    err
                }
            })?;
        match op {
            "undo" => {
                self.undo.0.pop_back();
                self.redo.push(&self.state);
            }
            "redo" => {
                self.redo.0.pop_back();
                self.undo.push(&self.state);
            }
            _ => {
                self.undo.push(&self.state);
                self.redo.0.clear();
            }
        }
        self.revision = revision;
        self.state = next;
        Ok(None)
    }

    fn publish(&self, ctx: &mut Context<'_>, id: &str, ru: bool) -> Result<(), String> {
        let mut message = json!({"kind":"state","id":id,"locale":if ru {"ru"} else {"en"},
            "revision":self.revision,"undo":!self.undo.0.is_empty(),"redo":!self.redo.0.is_empty()});
        let text = self.state.to_string();
        if text.len() <= 400 * 1024 {
            message["value"] = self.state.clone();
        } else {
            // Leave room for protocol framing and JSON escaping.
            let mut rest = text.as_str();
            let mut count = 0;
            while !rest.is_empty() {
                let (part, tail) = rest.split_at(rest.floor_char_boundary(160 * 1024));
                ctx.post_message(json!({"kind":"chunk","id":id,"index":count,"text":part}))?;
                count += 1;
                rest = tail;
            }
            message["chunks"] = json!(count);
        }
        ctx.post_message(message)
    }
}

fn git(ctx: &mut Context<'_>, operation: &str, args: Value) -> Result<Value, String> {
    let job = ctx.git_start(operation, args)?;
    loop {
        ctx.check_cancelled()?;
        let mut response = ctx.job_poll(job)?;
        if response["state"] != "running" {
            if let Some(error) = response["error"].as_str() {
                return Err(error.into());
            }
            return Ok(response["result"].take());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn run(ctx: &mut Context<'_>, ru: bool) -> Result<Value, String> {
    let events = ctx.open_view(template())?;
    let mut session = Session::default();
    while !ctx.cancelled() {
        let input = match events.recv_timeout(Duration::from_millis(250)) {
            Ok(value) => value,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let id = input["id"].as_str().unwrap_or("");
        let result = match input["action"].as_str() {
            Some("ready") => session.load(ctx).map(|_| None),
            Some("mission") if !id.is_empty() && id.len() <= 64 => session.command(ctx, &input),
            _ => continue,
        };
        match result {
            Ok(None) => session.publish(ctx, id, ru)?,
            Ok(Some(value)) => {
                ctx.post_message(json!({"kind":"response","id":id,"result":value}))?
            }
            Err(error) => ctx.post_message(
                json!({"kind":"response","id":id,"error":error,"locale":if ru {"ru"} else {"en"}}),
            )?,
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
            Permission::Git,
        ]
        .into_iter()
        .all(|p| ctx.allows(p))
        {
            return Err("permission_denied".into());
        }
        run(ctx, task.is_russian())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_template_fits_signed_host() {
        let html = template();
        assert!(html.len() < 800 * 1024, "{} bytes", html.len());
        assert!(html.contains("<!--CSP-->"));
        assert_eq!(html.matches("nonce=\"JDE_NONCE\"").count(), 1);
        assert_eq!(html.matches("</script>").count(), 1);
        assert!(html.contains("Mission · Orbit") && html.contains("MissionDetail"));
    }
    #[test]
    fn histories_keep_recent_states_and_refuse_missing_undo() {
        let mut h = History::default();
        assert!(h.last().is_err());
        for i in 0..45 {
            h.push(&json!(i));
        }
        assert_eq!(h.0.len(), 30);
        assert_eq!(h.last().unwrap(), 44);
    }
}
