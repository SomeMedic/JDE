//! Exercise the executable's actual JSON-lines lifecycle with a controlled host.
//! No editor, Git repository, network service or user profile is opened.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

struct Host {
    process: Child,
    input: ChildStdin,
    frames: Receiver<Value>,
}

impl Host {
    fn new(permissions: Value, locale: &str) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_jde-relay"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("module executable");
        let input = process.stdin.take().unwrap();
        let output = process.stdout.take().unwrap();
        let (sender, frames) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                let Ok(frame) = serde_json::from_str(&line) else {
                    break;
                };
                if sender.send(frame).is_err() {
                    break;
                }
            }
        });
        let mut host = Self {
            process,
            input,
            frames,
        };
        host.send(json!({"type":"hello","protocol":1,"permissions":permissions}));
        assert_eq!(host.next(), json!({"type":"ready","protocol":1}));
        host.send(
            json!({"type":"invoke","command":"open","args":{},"settings":{},"locale":locale}),
        );
        host
    }

    fn send(&mut self, value: Value) {
        writeln!(self.input, "{value}").unwrap();
        self.input.flush().unwrap();
    }
    fn next(&self) -> Value {
        self.frames
            .recv_timeout(Duration::from_secs(3))
            .expect("module must remain responsive")
    }
    fn reply(&mut self, frame: &Value, value: Value) {
        assert_eq!(frame["type"], "call");
        self.send(json!({"type":"reply","id":frame["id"],"result":{"Ok":value}}));
    }
    fn event(&mut self, value: Value) {
        self.send(json!({"type":"input","message":value}));
    }
    fn initialize(&mut self, locale: &str, state: Value) {
        let open = self.next();
        assert_eq!(open["request"]["type"], "open_view");
        assert!(
            open["request"]["html"]
                .as_str()
                .unwrap()
                .contains("JDE_NONCE")
        );
        self.reply(&open, Value::Null);
        let load = self.next();
        assert_eq!(load["request"]["type"], "load");
        self.reply(&load, state);
        self.event(json!({"action":"ready"}));
        let snapshot = self.next();
        assert_eq!(snapshot["request"]["message"]["kind"], "state");
        assert_eq!(snapshot["request"]["message"]["locale"], locale);
        self.reply(&snapshot, Value::Null);
    }
    fn acknowledge_until_message(&mut self, id: &str) -> (Value, Vec<Value>) {
        let mut stores = Vec::new();
        for _ in 0..30 {
            let frame = self.next();
            let request = &frame["request"];
            match request["type"].as_str().unwrap_or("") {
                "poll_job" => self.reply(&frame, json!({"state":"running"})),
                "store" => {
                    stores.push(request["value"].clone());
                    self.reply(&frame, Value::Null);
                }
                "post_message" => {
                    let message = request["message"].clone();
                    self.reply(&frame, Value::Null);
                    if message["id"] == id {
                        return (message, stores);
                    }
                }
                other => panic!("unexpected call {other}: {frame}"),
            }
        }
        panic!("expected a bounded response");
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn git_permission_is_required_before_any_view_or_storage_access() {
    let host = Host::new(json!(["interactive"]), "en");
    assert_eq!(
        host.next(),
        json!({"type":"done","result":{"Err":"permission_denied"}})
    );
}

#[test]
fn unsupported_saved_state_is_reported_without_replacing_drafts() {
    let mut host = Host::new(json!(["interactive", "git"]), "en");
    let open = host.next();
    host.reply(&open, Value::Null);
    let load = host.next();
    host.reply(
        &load,
        json!({"version":2,"drafts":{".":{"summary":"keep me"}}}),
    );
    assert_eq!(
        host.next(),
        json!({"type":"done","result":{"Err":"unsupported_state_version"}})
    );
}

#[test]
fn live_job_keeps_drafts_and_cancellation_responsive_in_both_languages() {
    for locale in ["en", "ru"] {
        let mut host = Host::new(
            json!(["interactive", "git", "network", "connections"]),
            locale,
        );
        host.initialize(locale, Value::Null);
        host.event(json!({"action":"relay","id":"status","operation":"status","args":{}}));
        let start = host.next();
        assert_eq!(start["request"]["type"], "start_job");
        assert_eq!(start["request"]["request"]["type"], "git");
        assert_eq!(start["request"]["request"]["operation"], "status");
        host.reply(&start, json!({"job":7}));
        let progress = host.next();
        assert_eq!(progress["request"]["message"]["active"], true);
        assert_eq!(
            progress["request"]["message"]["message"],
            if locale == "ru" {
                "Выполняется операция…"
            } else {
                "Operation in progress…"
            }
        );
        host.reply(&progress, Value::Null);
        let throttled = host.next();
        assert_eq!(throttled["request"]["type"], "poll_job");
        host.send(json!({"type":"reply","id":throttled["id"],"result":{"Err":"rate_limited"}}));
        host.event(json!({"action":"persist","state":{"drafts":{".":{"summary":"Keep unsent draft"}},"preferences":{"diffMode":"split"}}}));
        host.event(json!({"action":"relay","id":"blocked","operation":"commit","args":{"summary":"must not run"}}));
        let (blocked, stored) = host.acknowledge_until_message("blocked");
        assert_eq!(blocked["ok"], false);
        assert_eq!(blocked["error"]["code"], "operation_busy");
        assert!(
            stored
                .iter()
                .any(|state| state["drafts"]["."]["summary"] == "Keep unsent draft")
        );
        host.event(json!({"action":"relay","id":"cancel","operation":"cancel","args":{}}));
        loop {
            let frame = host.next();
            match frame["request"]["type"].as_str().unwrap_or("") {
                "poll_job" => host.reply(&frame, json!({"state":"running"})),
                "cancel_job" => {
                    assert_eq!(frame["request"]["job"], 7);
                    host.reply(&frame, json!({"cancelled":true}));
                    break;
                }
                _ => panic!("unexpected cancel frame: {frame}"),
            }
        }
        let (cancel, _) = host.acknowledge_until_message("cancel");
        assert_eq!(cancel["ok"], true);
        let poll = host.next();
        assert_eq!(poll["request"]["type"], "poll_job");
        host.reply(&poll, json!({"state":"done","error":"cancelled"}));
        let result = host.next();
        assert_eq!(result["request"]["message"]["id"], "status");
        assert_eq!(result["request"]["message"]["ok"], false);
        host.reply(&result, Value::Null);
        let ended = host.next();
        assert_eq!(ended["request"]["message"]["active"], false);
        host.reply(&ended, Value::Null);
        assert!(
            matches!(
                host.frames.recv_timeout(Duration::from_millis(150)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ),
            "an idle module must not poll"
        );
        host.send(json!({"type":"cancel"}));
        assert_eq!(host.next()["type"], "done");
    }
}

#[test]
fn denied_named_git_account_does_not_retry_with_another_credential_source() {
    let mut host = Host::new(
        json!(["interactive", "git", "network", "connections"]),
        "en",
    );
    host.initialize("en",json!({"version":1,"repositories":["."],"activeRepository":".","githubRepositories":{".":{"origin":"https://api.github.com","connection":"personal","gitAuthentication":"connection"}}}));
    host.event(json!({"action":"relay","id":"push","operation":"push","args":{}}));
    let inspect = host.next();
    assert_eq!(inspect["request"]["request"]["operation"], "remotes");
    host.reply(&inspect, json!({"job":7}));
    let progress = host.next();
    host.reply(&progress, Value::Null);
    let poll = host.next();
    assert_eq!(poll["request"]["type"], "poll_job");
    host.reply(&poll,json!({"state":"done","result":[{"name":"origin","url":"https://github.com/sample/repo.git","pushUrls":["https://github.com/sample/repo.git"]}]}));
    let transfer = host.next();
    let request = &transfer["request"]["request"];
    assert_eq!(request["type"], "connected_git");
    assert_eq!(request["connection"], "personal");
    assert_eq!(request["origin"], "https://api.github.com");
    assert_eq!(
        request["args"]["expectedUrl"],
        "https://github.com/sample/repo.git"
    );
    host.send(json!({"type":"reply","id":transfer["id"],"result":{"Err":"connection_not_found"}}));
    let failed = host.next();
    assert_eq!(failed["request"]["message"]["ok"], false);
    assert_eq!(
        failed["request"]["message"]["error"]["code"],
        "connection_not_found"
    );
    host.reply(&failed, Value::Null);
    let ended = host.next();
    assert_eq!(ended["request"]["message"]["active"], false);
    host.reply(&ended, Value::Null);
    assert!(
        matches!(
            host.frames.recv_timeout(Duration::from_millis(150)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ),
        "a failed selected account must not fall back to another Git request"
    );
    host.send(json!({"type":"cancel"}));
    assert_eq!(host.next()["type"], "done");
}
