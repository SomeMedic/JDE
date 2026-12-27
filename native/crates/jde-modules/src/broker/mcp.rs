//! One MCP request per explicitly authorized stdio process. The host chooses
//! the executable and every argument. Request data travels only over stdin.
//! MCP 2025-11-25, Basic Protocol / Lifecycle and Transports / stdio.

use super::{
    AtomicBool, Command, DENIED, Duration, FAILED, INVALID, LIMIT, Read, Reply, TEXT_LIMIT, Value,
    check_cancel, json, process::nonblocking,
};
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
use std::io::{ErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};
use std::time::Instant;

const CURRENT: &str = "2025-11-25";
const POLL: Duration = Duration::from_millis(5);

fn operation(body: &str) -> Reply<Value> {
    if body.len() > TEXT_LIMIT {
        return Err(LIMIT.into());
    }
    let mut rpc: Value = if body.trim().is_empty() {
        json!({"method":"tools/list"})
    } else {
        serde_json::from_str(body).map_err(|_| INVALID)?
    };
    let method = rpc["method"].as_str().ok_or(INVALID)?;
    if method.is_empty()
        || method.len() > 256
        || method.chars().any(|c| c.is_control() || c.is_whitespace())
        || method.starts_with("notifications/")
        || rpc.get("jsonrpc").is_some_and(|v| v != "2.0")
        || rpc.get("params").is_some_and(|v| !v.is_object())
        || rpc
            .as_object()
            .ok_or(INVALID)?
            .keys()
            .any(|k| !matches!(k.as_str(), "jsonrpc" | "method" | "params" | "id"))
    {
        return Err(INVALID.into());
    }
    if let Some(id) = rpc.get("id") {
        if !(id.is_i64() || id.is_u64() || id.as_str().is_some_and(|s| s.len() <= 256)) {
            return Err(INVALID.into());
        }
    } else {
        rpc["id"] = json!(1);
    }
    rpc["jsonrpc"] = json!("2.0");
    Ok(rpc)
}

// Notifications may interleave with either response. No client capabilities
// are advertised, so server-initiated requests cannot reach the workspace.
fn response(line: &[u8], expected: Option<&Value>) -> Reply<Option<Value>> {
    let rpc: Value = serde_json::from_slice(line).map_err(|_| INVALID)?;
    if rpc["jsonrpc"] != "2.0" {
        return Err(INVALID.into());
    }
    if let Some(method) = rpc.get("method") {
        if rpc.get("id").is_some() {
            return Err(DENIED.into());
        }
        if method
            .as_str()
            .is_some_and(|s| s.starts_with("notifications/"))
            && rpc.get("result").is_none()
            && rpc.get("error").is_none()
            && rpc.get("params").is_none_or(Value::is_object)
        {
            return Ok(None);
        }
        return Err(INVALID.into());
    }
    if expected.is_none() || rpc.get("id") != expected {
        return Err(INVALID.into());
    }
    match (rpc.get("result"), rpc.get("error")) {
        (Some(result), None) if result.is_object() => Ok(Some(rpc)),
        (None, Some(err)) if err["code"].is_i64() && err["message"].is_string() => Ok(Some(rpc)),
        _ => Err(INVALID.into()),
    }
}

struct Server<'a> {
    child: Child,
    cancel: &'a AtomicBool,
    deadline: Instant,
    received: usize,
    line: Vec<u8>,
    notifications: usize,
    active: Option<Value>,
}

impl Server<'_> {
    fn check(&self) -> Reply<()> {
        check_cancel(self.cancel)?;
        if Instant::now() >= self.deadline {
            return Err("timeout".into());
        }
        Ok(())
    }

    fn send(&mut self, frame: &Value) -> Reply<()> {
        self.check()?;
        let mut bytes = serde_json::to_vec(frame).map_err(|_| INVALID)?;
        bytes.push(b'\n');
        if bytes.len() > TEXT_LIMIT {
            return Err(LIMIT.into());
        }
        let mut input = bytes.as_slice();
        while !input.is_empty() {
            self.check()?;
            match self.child.stdin.as_mut().ok_or(FAILED)?.write(input) {
                Ok(0) => return Err(FAILED.into()),
                Ok(n) => input = &input[n..],
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    // Drain notifications so a full stdout pipe cannot block a
                    // server waiting to read the rest of a large request.
                    self.read(None)?;
                    std::thread::sleep(POLL);
                }
                Err(_) => return Err(FAILED.into()),
            }
        }
        Ok(())
    }

    fn read(&mut self, id: Option<&Value>) -> Reply<Option<Value>> {
        let mut bytes = [0; 8192];
        let count = match self.child.stdout.as_mut().ok_or(FAILED)?.read(&mut bytes) {
            Ok(0) => return Err(FAILED.into()),
            Ok(n) => n,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                return Ok(None);
            }
            Err(_) => return Err(FAILED.into()),
        };
        self.received += count;
        if self.received > TEXT_LIMIT {
            return Err(LIMIT.into());
        }
        let mut answer = None;
        for chunk in bytes[..count].split_inclusive(|b| *b == b'\n') {
            self.line.extend_from_slice(chunk);
            if chunk.last() == Some(&b'\n') {
                if let Some(frame) = response(&self.line, id)? {
                    if answer.is_some() {
                        return Err(INVALID.into());
                    }
                    answer = Some(frame);
                } else {
                    self.notifications += 1;
                    if self.notifications > 64 {
                        return Err(LIMIT.into());
                    }
                }
                self.line.clear();
            }
        }
        Ok(answer)
    }

    fn call(&mut self, frame: &Value) -> Reply<Value> {
        self.send(frame)?;
        if frame["method"] != "initialize" {
            self.active = Some(frame["id"].clone());
        }
        loop {
            self.check()?;
            if let Some(reply) = self.read(Some(&frame["id"]))? {
                self.active = None;
                return Ok(reply);
            }
            std::thread::sleep(POLL);
        }
    }

    fn run(&mut self, rpc: Value) -> Reply<Value> {
        nonblocking(self.child.stdin.as_ref().ok_or(FAILED)?)?;
        nonblocking(self.child.stdout.as_ref().ok_or(FAILED)?)?;
        let init_only = rpc["method"] == "initialize";
        let init_id = if init_only {
            rpc["id"].clone()
        } else {
            json!(u8::from(rpc["id"] == 0))
        };
        let hello = self.call(&json!({
            "jsonrpc":"2.0", "id":init_id, "method":"initialize",
            "params":{"protocolVersion":CURRENT,"capabilities":{},
                "clientInfo":{"name":"JDE Voyager","version":env!("CARGO_PKG_VERSION")}}
        }))?;
        if hello.get("error").is_some() {
            return Ok(hello);
        }
        if !matches!(
            hello["result"]["protocolVersion"].as_str(),
            Some(CURRENT | "2025-06-18" | "2025-03-26" | "2024-11-05")
        ) {
            return Err("unsupported_mcp_version".into());
        }
        self.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        if init_only {
            Ok(hello)
        } else {
            self.call(&rpc)
        }
    }
}

impl Drop for Server<'_> {
    fn drop(&mut self) {
        if let Some(mut stdin) = self.child.stdin.take()
            && let Some(id) = self.active.take()
        {
            // Best effort only. Never let a peer that stopped reading stall cancellation.
            let notice = json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":id}});
            let _ = writeln!(stdin, "{notice}");
        }
        self.child.stdout.take();
        // Keep the leader unreaped until after the final group signal so its
        // PID cannot be reused while we clean up any remaining descendants.
        let pid = Pid::from_child(&self.child);
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        for (grace, signal) in [(100, Signal::TERM), (50, Signal::KILL)] {
            let until = Instant::now() + Duration::from_millis(grace);
            while Instant::now() < until && matches!(waitid(WaitId::Pid(pid), options), Ok(None)) {
                std::thread::sleep(POLL);
            }
            let _ = kill_process_group(pid, signal);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) fn exchange(cmd: Command, body: &str, cancel: &AtomicBool) -> Reply<Value> {
    execute(cmd, body, cancel, Duration::from_secs(30))
}

fn execute(mut cmd: Command, body: &str, cancel: &AtomicBool, timeout: Duration) -> Reply<Value> {
    check_cancel(cancel)?;
    let rpc = operation(body)?;
    let deadline = Instant::now() + timeout;
    let child = cmd
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let mut server = Server {
        child,
        cancel,
        deadline,
        received: 0,
        line: Vec::new(),
        notifications: 0,
        active: None,
    };
    let body = server.run(rpc)?.to_string();
    if body.len() > TEXT_LIMIT {
        return Err(LIMIT.into());
    }
    Ok(json!({"status":200,"statusText":"OK","headers":{},"bytes":body.len(),"body":body}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    // Fixed fixture program only. Test input is JSON on stdin, never program
    // text, an argument from a module or an inherited environment variable.
    fn peer(mode: &str) -> Command {
        const FIXTURE: &str = r#"
import json, os, signal, sys, time
mode = sys.argv[1]
def read():
    return json.loads(sys.stdin.readline())
def send(obj):
    print(json.dumps(dict(jsonrpc="2.0", **obj)), flush=True)
assert "JDE_TEST_SECRET" not in os.environ
init = read()
assert init["method"] == "initialize"
assert init["params"]["capabilities"] == {}
assert init["params"]["protocolVersion"] == "2025-11-25"
version = "unsupported" if mode == "version" else "2025-06-18"
send(dict(id=init["id"], result=dict(protocolVersion=version, capabilities={},serverInfo=dict(name="fixture",version="1"))))
assert read() == dict(jsonrpc="2.0",method="notifications/initialized")
rpc = read()
assert rpc["id"] != init["id"]
assert rpc["jsonrpc"] == "2.0"
if mode == "wrong-id":
    send(dict(id=init["id"], result={}))
elif mode == "interactive":
    send(dict(id=rpc["id"],method="elicitation/create",params={}))
elif mode == "oversize":
    sys.stdout.write("x"*140000)
elif mode == "error":
    send(dict(id=rpc["id"], error=dict(code=-32601,message="No such method")))
elif mode == "stall":
    signal.signal(signal.SIGTERM,signal.SIG_IGN)
    send(dict(id=rpc["id"],result=dict(pid=os.getpid())))
    time.sleep(20)
else:
    sys.stderr.write("diagnostic"*20000)
    send(dict(method="notifications/progress", params=dict(progress=1)))
    send(dict(id=rpc["id"], result=dict(received=rpc)))
"#;
        let mut cmd = Command::new("/usr/bin/python3");
        cmd.env("JDE_TEST_SECRET", "must not pass");
        cmd.args(["-I", "-S", "-B", "-c", FIXTURE, mode]);
        cmd
    }

    fn call(mode: &str, body: &str) -> Reply<Value> {
        let reply = execute(
            peer(mode),
            body,
            &AtomicBool::new(false),
            Duration::from_secs(4),
        )?;
        assert_eq!(reply["status"], 200);
        assert_eq!(reply["statusText"], "OK");
        let body = reply["body"].as_str().unwrap();
        assert_eq!(reply["bytes"], body.len());
        Ok(serde_json::from_str(body).unwrap())
    }

    #[test]
    fn negotiates_before_one_call_with_bounded_duplex_io() {
        let params = json!({"name":"echo", "arguments":{"text":"a\nb", "value":"v".repeat(90000)}});
        let request = json!({"id":0,"method":"tools/call","params":params});
        let reply = call("normal", &request.to_string()).unwrap();
        assert_eq!(reply["id"], 0);
        let sent = &reply["result"]["received"];
        assert_eq!(sent["method"], "tools/call");
        assert_eq!(sent["params"], params);
        assert_eq!(
            call("normal", "").unwrap()["result"]["received"]["method"],
            "tools/list"
        );
        let err = call("error", r#"{"method":"unknown","id":"custom"}"#).unwrap();
        assert_eq!(err["id"], "custom");
        assert_eq!(err["error"]["code"], -32601);
    }

    #[test]
    fn checks_response_ids_and_declines_interactive_calls() {
        for (mode, expected) in [
            ("wrong-id", INVALID),
            ("interactive", DENIED),
            ("oversize", LIMIT),
            ("version", "unsupported_mcp_version"),
        ] {
            assert_eq!(call(mode, "").unwrap_err(), expected, "{mode}");
        }
    }

    #[test]
    fn stdio_grants_are_separate_from_plain_tool_approval() {
        use crate::broker::{allow_mcp, allow_tool, handle, revoke_mcp};
        use jde_module_sdk::{Permission, Request};
        use std::path::Path;

        let profile = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = profile.path();
        let cmd = peer("normal");
        let binary = Path::new(cmd.get_program());
        let args = cmd
            .get_args()
            .map(|s| s.to_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        let invoke = |permissions: &[Permission], trusted| {
            handle(
                root,
                "orbit",
                permissions,
                Some(project.path()),
                trusted,
                Request::McpStdio {
                    program: "demo".into(),
                    body: String::new(),
                },
                &AtomicBool::new(false),
            )
        };
        let run = &[Permission::RunProcess];
        allow_tool(root, "orbit", "demo", binary, &args).unwrap();
        assert_eq!(invoke(run, true).unwrap_err(), DENIED);
        allow_mcp(root, "orbit", "demo", binary, &args).unwrap();
        assert_eq!(invoke(&[], true).unwrap_err(), DENIED);
        assert_eq!(invoke(run, false).unwrap_err(), "untrusted_project");
        assert_eq!(invoke(run, true).unwrap()["status"], 200);
        revoke_mcp(root, "orbit", "demo").unwrap();
        assert_eq!(invoke(run, true).unwrap_err(), DENIED);
    }

    #[test]
    fn rejects_invalid_frames_before_starting_any_process() {
        for body in [
            r#"{"method":"tools/list","id":null}"#,
            r#"{"method":"tools/list","params":[]}"#,
            r#"{"method":"notifications/initialized"}"#,
            r#"{"method":"tools/list","result":{}}"#,
            r#"{"method":"tools/list"} {"method":"tools/list"}"#,
        ] {
            assert_eq!(
                exchange(Command::new("unused"), body, &AtomicBool::new(false)).unwrap_err(),
                INVALID
            );
        }
        assert_eq!(operation(&"x".repeat(TEXT_LIMIT + 1)).unwrap_err(), LIMIT);
    }

    #[test]
    fn cancellation_timeout_and_reaping_a_server_that_ignores_eof() {
        let cancel = AtomicBool::new(false);
        let sleeper = || {
            let mut cmd = Command::new("/bin/sleep");
            cmd.arg("20");
            cmd
        };
        let started = Instant::now();
        assert_eq!(
            execute(sleeper(), "", &cancel, Duration::from_millis(20)).unwrap_err(),
            "timeout"
        );
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(30));
                cancel.store(true, Ordering::Release);
            });
            assert_eq!(exchange(sleeper(), "", &cancel).unwrap_err(), "cancelled");
        });
        let result = call("stall", "").unwrap();
        let pid = Pid::from_raw(result["result"]["pid"].as_i64().unwrap() as i32).unwrap();
        assert_eq!(
            rustix::process::test_kill_process(pid),
            Err(rustix::io::Errno::SRCH)
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
