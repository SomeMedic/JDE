//! The SDK thread is the only caller of the broker. SSH and SFTP run separately
//! so a transfer does not stop terminal output, resize events or cancellation.
#![forbid(unsafe_code)]
mod docker;
mod files;
mod transport;
mod workspace;
use jde_module_sdk::{Context, Permission, Value, json, serve};
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};
use tokio::{sync::mpsc, task::JoinHandle};
use workspace::{Credential, Server, Workspace};

fn template() -> String {
    let css = [
        include_str!("../ui/vendor/xterm.css"),
        include_str!("../ui/style.css"),
        include_str!("../ui/terminal.css"),
        include_str!("../ui/files.css"),
    ]
    .join("\n");
    let js = [
        include_str!("../ui/vendor/xterm.js"),
        include_str!("../ui/model.js"),
        include_str!("../ui/app.js"),
        include_str!("../ui/terminal.js"),
        include_str!("../ui/files.js"),
    ]
    .join("\n;\n");
    include_str!("../ui/index.html")
        .replace("<!--STYLE-->", &css)
        .replace(
            "<!--BEACON-->",
            include_str!("../../../port/preview/icons/pebble/pioneer.svg"),
        )
        .replace(
            "<!--BURAN-->",
            include_str!("../../../port/preview/icons/pebble/buran.svg"),
        )
        .replace("<!--SPACE-->", include_str!("../ui/space.svg"))
        .replace("<!--ICONS-->", include_str!("../ui/icons.svg"))
        .replace("<!--SCRIPT-->", &js)
}

// Keep the full offline xterm distribution in the nonce-protected document.
// The static Halo fonts travel once with the initial state, before first paint.
fn initial_state(ru: bool, servers: &[Server]) -> Value {
    json!({
        "kind":"state", "locale":if ru {"ru"} else {"en"}, "servers":servers,
        "fontCss":include_str!("../../strata/ui/fonts.css"),
    })
}

type Reply = Result<Value, String>;
type Sender = mpsc::Sender<Value>;
struct Request {
    id: String,
    op: String,
    args: Value,
}
impl Request {
    fn parse(input: &mut Value) -> Result<Self, String> {
        let id = input["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 96)
            .ok_or("invalid_request")?
            .to_string();
        let op = input["operation"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 48)
            .ok_or("invalid_request")?
            .to_string();
        let args = input["args"].take();
        if !args.is_object() || args.to_string().len() > 512 * 1024 {
            return Err("invalid_request".into());
        }
        Ok(Self { id, op, args })
    }
}
fn response(id: &str, result: Reply) -> Value {
    match result {
        Ok(v) => json!({"kind":"response","id":id,"ok":true,"result":v}),
        Err(e) => json!({"kind":"response","id":id,"ok":false,"error":e}),
    }
}
struct Session {
    server: String,
    token: String,
    terminal: mpsc::Sender<Request>,
    files: mpsc::Sender<Request>,
    metrics: mpsc::Sender<Request>,
    docker: docker::Share,
    worker: JoinHandle<()>,
    events: mpsc::Receiver<Value>,
}
impl Session {
    fn start(
        runtime: &tokio::runtime::Runtime,
        server: Server,
        credentials: Credential,
        id: String,
    ) -> Self {
        let (output, events) = mpsc::channel(48);
        let (terminal, mut input) = mpsc::channel::<Request>(64);
        let (files, mut ops) = mpsc::channel::<Request>(8);
        let (metrics, mut dashboard) = mpsc::channel::<Request>(1);
        let (docker, remote) = docker::channel();
        let token = id.clone();
        let server_id = server.id.clone();
        let worker = runtime.spawn(async move {
            let result = tokio::select! {
                biased;
                _ = output.closed() => return,
                result = transport::login(
                    &server.host, server.port, &server.user, &server.pin,
                    &credentials.password, &credentials.key,
                ) => result,
            };
            drop(credentials);
            let client = match result {
                Ok(client) => client,
                Err(e) => {
                    let _ = output.send(response(&id, Err(e))).await;
                    return;
                }
            };
            let connected = response(&id, Ok(json!({"session":id})));
            if output.send(connected).await.is_err() {
                return;
            }
            let mut live = transport::Live::new(client.clone(), output.clone());
            let mut fs = files::Files::new(client.clone());
            let files_task = async {
                while let Some(request) = ops.recv().await {
                    let result = fs.run(&request.op, &request.args).await;
                    if output.send(response(&request.id, result)).await.is_err() {
                        break;
                    }
                }
            };
            let terminal_task = async {
                while let Some(request) = input.recv().await {
                    let result = live.run(&request.op, &request.args).await;
                    if output.send(response(&request.id, result)).await.is_err() {
                        break;
                    }
                }
            };
            // A slow metrics command must not block terminal input or resize events.
            let metrics_task = async {
                let mut samples = transport::Samples::default();
                while let Some(request) = dashboard.recv().await {
                    let result = samples.sample(&client).await;
                    if output.send(response(&request.id, result)).await.is_err() {
                        break;
                    }
                }
            };
            let disconnected = async {
                while !client.is_closed() {
                    tokio::time::sleep(Duration::from_millis(700)).await;
                }
            };
            // Closing the view supersedes queued work, even during a slow transfer.
            tokio::select! {
                biased;
                _ = output.closed() => {},
                _ = disconnected => {},
                _ = files_task => {},
                _ = terminal_task => {},
                _ = metrics_task => {},
                _ = remote.run(&client, &output) => {},
            }
            drop(live);
            fs.close().await;
        });
        Self {
            server: server_id,
            token,
            terminal,
            files,
            metrics,
            docker,
            events,
            worker,
        }
    }
    fn dispatch(&self, request: Request) -> Result<(), String> {
        if request.args["session"] != self.token {
            return Err("ssh_disconnected".into());
        }
        let tx = match request.op.as_str() {
            "list" | "read" | "write" | "mkdir" | "remove" | "rename" | "editor_open"
            | "editor_save" | "cancel" => &self.files,
            "shell_open" | "shell_resize" | "shell_close" | "shell_input" | "forward_start"
            | "forward_stop" | "forwards" => &self.terminal,
            "remote_stats" => &self.metrics,
            _ => return Err("invalid_request".into()),
        };
        tx.try_send(request).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => "session_busy".into(),
            _ => "ssh_disconnected".into(),
        })
    }
    fn stop(self) -> JoinHandle<()> {
        drop(self.events);
        drop(self.terminal);
        drop(self.files);
        drop(self.metrics);
        self.worker
    }
}
#[derive(Default)]
struct Running {
    current: Option<Session>,
    probe: Option<JoinHandle<()>>,
}
impl Running {
    fn process(
        &mut self,
        rt: &tokio::runtime::Runtime,
        ctx: &mut Context<'_>,
        ws: &mut Workspace,
        req: Request,
        tx: &Sender,
    ) -> Result<Option<Value>, String> {
        let args = &req.args;
        let server_id = args["id"].as_str().unwrap_or_default();
        match req.op.as_str() {
            "probe" => {
                if self.probe.as_ref().is_some_and(|t| !t.is_finished()) {
                    return Err("session_busy".into());
                }
                let host = args["host"]
                    .as_str()
                    .ok_or("invalid_connection")?
                    .to_string();
                let port = args["port"]
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .ok_or("invalid_connection")?;
                let tx = tx.clone();
                self.probe = Some(rt.spawn(async move {
                    let result = transport::probe(&host, port).await.map(Value::String);
                    let _ = tx.send(response(&req.id, result)).await;
                }));
            }
            "save_server" | "remove_server" | "forget" => {
                return ws
                    .update(
                        ctx,
                        &req.op,
                        args,
                        self.current.as_ref().map(|s| s.server.as_str()),
                    )
                    .map(Some);
            }
            "login" => {
                if self.current.is_some() {
                    return Err("disconnect_first".into());
                }
                let c = ws.get(server_id)?;
                let credentials = ws.credentials(ctx, &c, args)?;
                self.current = Some(Session::start(rt, c, credentials, req.id));
            }
            "logout" => {
                if self
                    .current
                    .as_ref()
                    .is_some_and(|s| args["session"] != s.token)
                {
                    return Err("ssh_disconnected".into());
                }
                if let Some(s) = self.current.take() {
                    s.stop();
                }
                return Ok(Some(Value::Null));
            }
            "local_list" | "local_read" | "local_mkdir" | "local_cancel" | "local_write" => {
                let op = &req.op[6..];
                return ctx.project_io(op, req.args).map(Some);
            }
            "docker_share" | "docker_revoke" | "docker" => {
                let session = self
                    .current
                    .as_mut()
                    .filter(|s| args["session"] == s.token)
                    .ok_or("ssh_disconnected")?;
                return session.docker.dispatch(req);
            }
            _ => self
                .current
                .as_ref()
                .ok_or("ssh_disconnected")?
                .dispatch(req)?,
        }
        Ok(None)
    }
}
fn run(
    ctx: &mut Context<'_>,
    events: Receiver<Value>,
    ru: bool,
    rt: &tokio::runtime::Runtime,
) -> Result<(), String> {
    let mut ws = Workspace::load(ctx)?;
    let mut state = Running::default();
    let (tx, mut rx) = mpsc::channel(4);
    while !ctx.cancelled() {
        while let Ok(message) = rx.try_recv() {
            ctx.post_message(message)?
        }
        let mut busy = false;
        if let Some(s) = &mut state.current {
            for _ in 0..12 {
                match s.events.try_recv() {
                    Ok(mut event) => {
                        event["session"] = json!(s.token);
                        ctx.post_message(event)?;
                        busy = true;
                    }
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    Err(mpsc::error::TryRecvError::Disconnected) => {
                        ctx.post_message(json!({"kind":"offline","session":s.token}))?;
                        state.current = None;
                        break;
                    }
                }
            }
        }
        let wait = if busy {
            0
        } else if state.current.is_some() || state.probe.as_ref().is_some_and(|t| !t.is_finished())
        {
            8
        } else {
            60
        };
        let mut input = match events.recv_timeout(Duration::from_millis(wait)) {
            Ok(input) => input,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match input["action"].as_str() {
            Some("ready") => ctx.post_message(initial_state(ru, &ws.servers))?,
            Some("pioneer") => {
                let request = match Request::parse(&mut input) {
                    Ok(r) => r,
                    Err(e) => {
                        ctx.post_message(response(input["id"].as_str().unwrap_or(""), Err(e)))?;
                        continue;
                    }
                };
                let id = request.id.clone();
                match state.process(rt, ctx, &mut ws, request, &tx) {
                    Ok(None) => {}
                    Ok(Some(v)) => ctx.post_message(response(&id, Ok(v)))?,
                    Err(err) => ctx.post_message(response(&id, Err(err)))?,
                }
            }
            _ => {}
        }
    }
    if let Some(s) = state.current {
        let worker = s.stop();
        rt.block_on(async {
            let _ = tokio::time::timeout(Duration::from_millis(800), worker).await;
        });
    }
    Ok(())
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
        for permission in [
            Permission::Interactive,
            Permission::Outbound,
            Permission::LoopbackListener,
            Permission::ProjectUpload,
            Permission::ProjectDownload,
            Permission::Secrets,
        ] {
            if !ctx.allows(permission) {
                return Err("permission_denied".into());
            }
        }
        let events = ctx.open_view(template())?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| "worker_failed")?;
        run(ctx, events, task.is_russian(), &rt)?;
        Ok(Value::Null)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_view_fits_wire_budget() {
        let html = template();
        // Reserve 20% of the 800 KiB limit for future terminal updates.
        assert!(html.len() <= 640 * 1024, "{} bytes", html.len());
        assert!(!html.contains("data:font/woff2;base64,"));
        for ru in [false, true] {
            let state = initial_state(ru, &[]);
            let css = state["fontCss"].as_str().unwrap();
            assert_eq!(css.matches("data:font/woff2;base64,").count(), 3);
            // Include the maximum serialized server list allowed by Workspace.
            assert!(state.to_string().len() + 400 * 1024 < 512 * 1024);
        }
        assert!(json!({"html":html}).to_string().len() < 980 * 1024);
        assert!(html.starts_with("<!DOCTYPE html><html><head><!--CSP-->"));
        assert_eq!(html.matches("</script>").count(), 1);
        assert!(html.contains("JDE_NONCE"));
        assert!(html.contains("Buran · Shuttle"));
    }
    #[test]
    fn bounded_messages() {
        assert!(Request::parse(&mut json!({"id":"x","operation":"test","args":[]})).is_err());
    }
}
