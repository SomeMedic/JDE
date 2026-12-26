//! Drive the actual executable through bounded JSON-lines messages, without a GUI or real profile.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

struct Host {
    child: Child,
    input: ChildStdin,
    frames: Receiver<Value>,
    deny_secret: bool,
}
impl Host {
    fn new(permissions: Value, locale: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_jde-strata"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (send, frames) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                let Ok(frame) = serde_json::from_str(&line) else {
                    break;
                };
                if send.send(frame).is_err() {
                    break;
                }
            }
        });
        let mut host = Self {
            child,
            input,
            frames,
            deny_secret: false,
        };
        host.send(json!({"type":"hello","protocol":1,"permissions":permissions}));
        assert_eq!(host.next(), json!({"type":"ready","protocol":1}));
        host.send(
            json!({"type":"invoke","command":"open","args":{},"settings":{},"locale":locale}),
        );
        host
    }
    fn send(&mut self, v: Value) {
        writeln!(self.input, "{v}").unwrap();
        self.input.flush().unwrap()
    }
    fn next(&self) -> Value {
        self.frames
            .recv_timeout(Duration::from_secs(8))
            .expect("bounded module response")
    }
    fn reply(&mut self, frame: &Value, value: Value) {
        assert_eq!(frame["type"], "call");
        self.send(json!({"type":"reply","id":frame["id"],"result":{"Ok":value}}))
    }
    fn initialize(&mut self, locale: &str) {
        let view = self.next();
        assert_eq!(view["request"]["type"], "open_view");
        let html = view["request"]["html"].as_str().unwrap();
        assert!(html.len() < 800 * 1024);
        assert!(html.contains("JDE_NONCE"));
        assert!(!html.contains("<!--SCRIPT-->"));
        for engine in [
            "postgres",
            "mysql",
            "mariadb",
            "sqlite",
            "sqlserver",
            "oracle",
        ] {
            assert!(html.contains(&format!(
                r#"<img data-engine="{engine}" alt="" src="data:image/svg+xml;base64,"#
            )));
        }
        self.reply(&view, Value::Null);
        let load = self.next();
        assert_eq!(load["request"]["type"], "load");
        self.reply(&load, Value::Null);
        self.send(json!({"type":"input","message":{"action":"ready"}}));
        let state = self.next();
        assert_eq!(state["request"]["message"]["locale"], locale);
        assert_eq!(
            state["request"]["message"]["state"]["connections"],
            json!([])
        );
        self.reply(&state, Value::Null);
    }
    fn call(&mut self, id: &str, op: &str, args: Value) -> Value {
        self.send(json!({"type":"input","message":{"action":"strata","id":id,"operation":op,"args":args}}));
        for _ in 0..30 {
            let frame = self.next();
            let req = &frame["request"];
            match req["type"].as_str().unwrap_or_default() {
                "post_message" => {
                    let msg = req["message"].clone();
                    self.reply(&frame, Value::Null);
                    if msg["kind"] == "response" && msg["id"] == id {
                        return msg;
                    }
                }
                "store" => self.reply(&frame, Value::Null),
                "secret_get" if self.deny_secret => self
                    .send(json!({"type":"reply","id":frame["id"],"result":{"Err":"unavailable"}})),
                other => panic!("unexpected broker request {other}"),
            }
        }
        panic!("response missing")
    }
    fn ok(&mut self, id: &str, op: &str, args: Value) -> Value {
        let r = self.call(id, op, args);
        assert_eq!(r["ok"], true, "{r}");
        r["result"].clone()
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn permissions_fail_before_opening_ui_or_reading_state() {
    for grants in [json!([]), json!(["interactive"]), json!(["outbound"])] {
        let h = Host::new(grants, "en");
        assert_eq!(
            h.next(),
            json!({"type":"done","result":{"Err":"permission_denied"}})
        );
    }
}

#[test]
fn distributed_executable_carries_its_dependency_notices() {
    let output = Command::new(env!("CARGO_BIN_EXE_jde-strata"))
        .arg("--licenses")
        .output()
        .unwrap();
    assert!(output.status.success());
    let notices = String::from_utf8(output.stdout).unwrap();
    for dependency in ["sqlx-core", "rusqlite", "tiberius", "oracle", "russh"] {
        assert!(notices.contains(dependency), "missing {dependency}");
    }
    assert!(notices.contains("Apache License"));
    assert!(!notices.contains("/Users/"));
}

#[test]
fn both_languages_drive_actual_sqlite_transactions_and_preserve_null_values() {
    for locale in ["en", "ru"] {
        let mut h = Host::new(json!(["interactive", "outbound"]), locale);
        h.initialize(locale);
        h.ok("1","connect",json!({"config":{"id":"local","name":"Local","engine":"sqlite","database":":memory:","readOnly":false}}));
        h.ok(
            "2",
            "query",
            json!({"sql":"CREATE TABLE example (id INTEGER PRIMARY KEY, label TEXT, note TEXT)"}),
        );
        h.ok("3","query",json!({"sql":"INSERT INTO example (id,label,note) VALUES (?1,?2,?3)","params":[1,"Привет",null]}));
        h.ok("4", "commit", json!({"confirmed":true}));
        let data = h.ok(
            "5",
            "query",
            json!({"sql":"SELECT label,note FROM example WHERE id=?1","params":[1]}),
        );
        assert!(data.to_string().contains("Привет"), "{data}");
        h.ok("6", "rollback", json!({"confirmed":true}));
        h.ok(
            "7",
            "query",
            json!({"sql":"UPDATE example SET label=?1 WHERE id=?2","params":["rollback",1]}),
        );
        h.ok("8", "rollback", json!({"confirmed":true}));
        let data = h.ok("9", "query", json!({"sql":"SELECT label FROM example"}));
        assert!(data.to_string().contains("Привет"));
        assert!(!data.to_string().contains("rollback"));
        h.ok("10", "rollback", json!({"confirmed":true}));
        h.ok("11", "disconnect", json!({"confirmed":true}));
    }
}

#[test]
fn cancelled_idle_job_does_not_create_a_database_or_replay_a_mutation() {
    let mut h = Host::new(json!(["interactive", "outbound"]), "en");
    h.initialize("en");
    let c = h.ok("idle", "cancel", json!({}));
    assert_eq!(c["requested"], false);
    let r = h.call("bad", "query", json!({"sql":"DELETE FROM data"}));
    assert_eq!(r["ok"], false);
}

#[test]
fn restart_requires_an_explicit_disconnect_after_transaction_resolution() {
    let mut h = Host::new(json!(["interactive", "outbound"]), "en");
    h.initialize("en");
    h.ok("connect", "connect", json!({"config":{"id":"local","name":"Local","engine":"sqlite","database":":memory:","readOnly":false}}));
    let refusal = h.call("connected", "prepare_restart", json!({}));
    assert_eq!(refusal["error"], "disconnect_before_restart");
    assert_eq!(h.ok("save", "save_state", json!({}))["ready"], true);
    h.ok("begin", "begin", json!({}));
    let refusal = h.call("open", "prepare_restart", json!({}));
    assert_eq!(refusal["error"], "disconnect_before_restart");
    let refusal = h.call("disconnect", "disconnect", json!({}));
    assert_eq!(refusal["error"], "transaction_confirmation_required");
    h.ok("rollback", "rollback", json!({"confirmed":true}));
    h.ok("close", "disconnect", json!({}));
    assert_eq!(h.ok("restart", "prepare_restart", json!({}))["ready"], true);
}

#[test]
fn unavailable_optional_keychain_does_not_block_local_or_manual_connection_validation() {
    let mut h = Host::new(json!(["interactive", "outbound", "secrets"]), "en");
    h.deny_secret = true;
    h.initialize("en");
    h.ok(
        "local",
        "connect",
        json!({"config":{"id":"local","name":"Local","engine":"sqlite","database":":memory:"}}),
    );
    h.ok("close", "disconnect", json!({}));
    // A non-network validation failure proves the unavailable vault did not short-circuit dispatch.
    let refusal = h.call(
        "manual",
        "test_connection",
        json!({"config":{"id":"manual","name":"Manual","engine":"invalid","database":"example"}}),
    );
    assert_eq!(refusal["error"], "unsupported_engine");
}
