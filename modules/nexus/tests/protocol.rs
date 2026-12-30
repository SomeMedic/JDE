//! Exercise the packaged entry point through the SDK. Neither profiles nor
//! credentials ever leave this in-memory stand-in for the JDE broker.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

const SENTINEL: &str = "nexus-test-sensitive-value";
const DATABASE: &str = "nexus_protocol_test";

fn config(port: u16) -> Value {
    json!({"engine":"mongo","id":"dev","name":"Dev","host":"127.0.0.1",
        "database":DATABASE,"port":port,"readOnly":true,"tls":false,"authDb":"admin"})
}

#[derive(Default)]
struct Profile {
    workspace: Value,
    secret: Value,
}

struct Host {
    child: Child,
    input: ChildStdin,
    frames: Receiver<Value>,
    profile: Profile,
    fail_store: bool,
    deny_secret: bool,
    secret_reads: usize,
    sequence: usize,
}
impl Host {
    fn new(grants: Value, locale: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_jde-nexus"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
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
        let mut h = Self {
            child,
            input,
            frames,
            profile: Profile::default(),
            fail_store: false,
            deny_secret: false,
            secret_reads: 0,
            sequence: 0,
        };
        h.send(json!({"type":"hello","protocol":1,"permissions":grants}));
        assert_eq!(h.next(), json!({"type":"ready","protocol":1}));
        h.send(json!({"type":"invoke","command":"open","args":{},"settings":{},"locale":locale}));
        h
    }

    fn open(locale: &str, profile: Profile) -> Self {
        let mut h = Self::new(json!(["interactive", "outbound", "secrets"]), locale);
        h.profile = profile;
        let view = h.next();
        assert_eq!(view["request"]["type"], "open_view");
        let html = view["request"]["html"].as_str().unwrap();
        assert!(html.len() < 800 * 1024);
        for marker in ["JDE_NONCE", "JDE Hubble", "data:image/svg+xml;base64,"] {
            assert!(html.contains(marker), "missing {marker}");
        }
        for marker in [
            "STYLE", "SCRIPT", "ICONS", "FUSION", "MONO", "MONGO", "REDIS",
        ] {
            assert!(
                !html.contains(&format!("<!--{marker}-->")),
                "unresolved {marker}"
            );
        }
        h.reply(&view, Value::Null);
        let load = h.next();
        assert_eq!(load["request"], json!({"type":"load","key":"workspace"}));
        h.reply(&load, h.profile.workspace.clone());
        h
    }

    fn send(&mut self, frame: Value) {
        writeln!(self.input, "{frame}").unwrap();
        self.input.flush().unwrap()
    }
    fn next(&self) -> Value {
        self.frames
            .recv_timeout(Duration::from_secs(8))
            .expect("bounded response from Hubble")
    }
    fn reply(&mut self, frame: &Value, value: Value) {
        assert_eq!(frame["type"], "call");
        self.send(json!({"type":"reply","id":frame["id"],"result":{"Ok":value}}))
    }
    fn reject(&mut self, frame: &Value) {
        self.send(json!({"type":"reply","id":frame["id"],"result":{"Err":"unavailable"}}))
    }
    fn input(&mut self, message: Value) {
        self.send(json!({"type":"input","message":message}))
    }
    fn message(&mut self) -> Value {
        for _ in 0..12 {
            let frame = self.next();
            assert_eq!(frame["type"], "call");
            let req = &frame["request"];
            let kind = req["type"].as_str().unwrap();
            if kind.starts_with("secret_") {
                assert_eq!(req["key"], "connection.dev");
            } else {
                assert!(
                    !req.to_string().contains(SENTINEL),
                    "credential leaked via {kind}"
                );
            }
            match kind {
                "post_message" => {
                    self.reply(&frame, Value::Null);
                    return req["message"].clone();
                }
                "store" => {
                    assert_eq!(req["key"], "workspace");
                    if self.fail_store {
                        self.reject(&frame);
                    } else {
                        self.profile.workspace = req["value"].clone();
                        self.reply(&frame, Value::Null)
                    }
                }
                "secret_get" => {
                    self.secret_reads += 1;
                    if self.deny_secret {
                        self.reject(&frame)
                    } else {
                        self.reply(&frame, self.profile.secret.clone())
                    }
                }
                "secret_store" => {
                    self.profile.secret = req["value"].clone();
                    self.reply(&frame, Value::Null)
                }
                "secret_delete" => {
                    self.profile.secret = Value::Null;
                    self.reply(&frame, Value::Null)
                }
                other => panic!("unexpected request {other}"),
            }
        }
        panic!("no message from Hubble")
    }

    fn ready(&mut self, locale: &str) -> Value {
        self.input(json!({"action":"ready"}));
        let m = self.message();
        assert_eq!(m["kind"], "state");
        assert_eq!(m["locale"], locale);
        m["state"].clone()
    }

    fn call(&mut self, op: &str, args: Value) -> Value {
        self.sequence += 1;
        let id = self.sequence.to_string();
        // Match the webview transport for operations that depend on BSON
        // field order, even when JDE's own JSON maps use sorted keys.
        let ordered = matches!(
            op,
            "find"
                | "aggregate"
                | "count"
                | "explain"
                | "review"
                | "indexes"
                | "schema"
                | "stats"
                | "redis_get"
        );
        let mut request = json!({"action":"nexus","id":id,"operation":op});
        if ordered {
            request["ordered"] = json!(args.to_string());
        } else {
            request["args"] = args;
        }
        self.input(request);
        let mut m = self.message();
        if m["kind"] == "progress" {
            assert_eq!(m, json!({"kind":"progress","operation":op,"active":true}));
            assert_eq!(
                self.message(),
                json!({"kind":"progress","operation":op,"active":false})
            );
            m = self.message();
        }
        assert_eq!(m["kind"], "response");
        assert_eq!(m["id"], id);
        if ordered && m["ok"] == true {
            m["result"] =
                serde_json::from_str(m["result"].as_str().expect("ordered JSON result")).unwrap();
        }
        m
    }
    fn ok(&mut self, op: &str, args: Value) -> Value {
        let m = self.call(op, args);
        assert_eq!(m["ok"], true, "{op}: {m}");
        m["result"].clone()
    }
    fn error(&mut self, op: &str, args: Value, error: &str) {
        let m = self.call(op, args);
        assert_eq!(m["ok"], false, "{op}: {m}");
        assert_eq!(m["error"], error, "{op}");
    }
    fn review(&mut self, op: &str, args: &Value) -> Value {
        let review = self.ok("review", json!({"operation":op,"args":args}));
        assert_eq!(review["operation"], op);
        assert!(review["token"].is_string());
        assert_eq!(review["before"], args["before"]);
        if let Some(doc) = args.get("document") {
            assert_eq!(review["after"], *doc)
        }
        json!({"token":review["token"]})
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn permissions_precede_view_and_profile_access() {
    for grants in [
        json!([]),
        json!(["interactive"]),
        json!(["outbound", "secrets"]),
    ] {
        let host = Host::new(grants, "en");
        assert_eq!(
            host.next(),
            json!({"type":"done","result":{"Err":"permission_denied"}})
        );
    }
}

#[test]
fn ready_and_persist_only_round_trip_explicit_query_state() {
    let mut h = Host::open("ru", Profile::default());
    let blank = json!({"connections":[],"saved":[],"history":[]});
    assert_eq!(h.ready("ru"), blank);
    let query = json!({"name":"Проверка","database":DATABASE,"collection":"docs","code":"db.docs.find({})","at":42});
    h.input(json!({"action":"persist","state":{
        "saved":[query],"history":[query],"connections":[{"password":SENTINEL}],
        "draft":SENTINEL,"results":[{"private":SENTINEL}]
    }}));
    let state = json!({"saved":[query],"history":[query],"connections":[]});
    assert_eq!(h.ready("ru"), state);
    assert_eq!(
        h.profile.workspace,
        json!({"version":1,"saved":[query],"history":[query],"connections":[]})
    );
    h.input(json!({"action":"persist","state":{"saved":[{"password":SENTINEL}],"history":[]}}));
    assert_eq!(h.message(), json!({"kind":"error","error":"invalid_state"}));
    assert_eq!(h.ready("ru"), state);
    let profile = std::mem::take(&mut h.profile);
    drop(h);
    let mut h = Host::open("en", profile);
    assert_eq!(h.ready("en"), state);
    assert_eq!(h.secret_reads, 0);
}

#[test]
fn saved_query_identity_round_trips_independently_of_the_last_edit() {
    let mut h = Host::open("en", Profile::default());
    h.ready("en");
    let query = |id: &str| json!({"id":id,"name":"Orders","database":DATABASE,"collection":"docs","code":"db.docs.find({})","at":88});
    let state = json!({"saved":[query("42"),query("q-123456abcdef123456abcdef")],"history":[],"connections":[]});
    h.input(json!({"action":"persist","state":state}));
    assert_eq!(h.ready("en"), state);
    let profile = std::mem::take(&mut h.profile);
    drop(h);
    let mut h = Host::open("en", profile);
    assert_eq!(h.ready("en"), state);
    for bad in ["0", "042", "9007199254740992", "q-1234", "db.docs.find({})"] {
        h.input(json!({"action":"persist","state":{"saved":[query(bad)],"history":[]}}));
        assert_eq!(h.message(), json!({"kind":"error","error":"invalid_state"}));
        assert_eq!(h.ready("en"), state);
    }
}

#[test]
fn credentials_stay_in_broker_and_follow_the_original_destination() {
    let mut h = Host::open("en", Profile::default());
    h.ready("en");
    let mut cfg = config(27017);
    cfg["username"] = json!("reader");
    cfg["password"] = json!(SENTINEL);
    h.error(
        "save_connection",
        json!({"config":cfg}),
        "invalid_connection",
    );
    cfg.as_object_mut().unwrap().remove("password");
    let saved = h.ok("save_connection", json!({"config":cfg,"password":SENTINEL}));
    let saved = &saved["connections"][0];
    assert_eq!(saved["hasPassword"], true);
    assert_eq!(h.profile.workspace["connections"][0], *saved);
    let secret: Value = serde_json::from_str(h.profile.secret.as_str().unwrap()).unwrap();
    assert_eq!(secret["password"], SENTINEL);
    let profile = std::mem::take(&mut h.profile);
    drop(h);

    let mut h = Host::open("ru", profile);
    assert_eq!(h.ready("ru")["connections"][0], *saved);
    for (field, new) in [
        ("port", json!(27018)),
        ("tls", json!(true)),
        ("authDb", json!("other")),
        ("username", json!("other")),
    ] {
        let mut redirected = saved.clone();
        redirected[field] = new;
        h.error("test", json!({"config":redirected}), "password_required");
        h.error(
            "save_connection",
            json!({"config":redirected}),
            "password_required",
        );
    }
    assert_eq!(h.secret_reads, 0);
    h.deny_secret = true;
    h.error("connect", json!({"config":saved}), "keychain_failed");
    assert_eq!(h.secret_reads, 1);
    h.deny_secret = false;
    let original = h.profile.secret.clone();
    h.fail_store = true;
    h.error("remove_connection", json!({"id":"dev"}), "unavailable");
    assert_eq!(h.profile.secret, original);
    assert_eq!(h.ready("ru")["connections"][0], *saved);
    h.fail_store = false;
    h.ok("remove_connection", json!({"id":"dev"}));
    assert!(h.profile.secret.is_null());
    assert_eq!(h.profile.workspace["connections"], json!([]));
}

#[test]
fn invalid_requests_and_disconnected_writes_fail_without_persisting() {
    let mut h = Host::open("en", Profile::default());
    h.ready("en");
    for msg in [
        json!({"operation":"apply","args":[],"id":"a"}),
        json!({"operation":"review","ordered":"{","id":"c"}),
        json!({"operation":"insert","id":""}),
        json!({"operation":"db.runCommand","id":"b"}),
    ] {
        let mut msg = msg;
        msg["action"] = json!("nexus");
        h.input(msg);
        assert_eq!(
            h.message(),
            json!({"kind":"error","error":"invalid_request"})
        );
    }
    for op in ["insert", "redis_set", "review", "apply"] {
        h.error(op, json!({"token":"1","force":true}), "not_connected");
    }
    assert_eq!(h.ok("cancel", json!({})), json!({"requested":false}));
    assert!(h.profile.workspace.is_null());
    assert_eq!(h.secret_reads, 0);
}

#[test]
#[ignore = "Requires an isolated, disposable local mongod on NEXUS_MONGO_PORT"]
fn live_nexus_protocol_mongo_review_and_session_boundaries() {
    let port = std::env::var("NEXUS_MONGO_PORT").unwrap().parse().unwrap();
    let mut cfg = config(port);
    let mut h = Host::open("ru", Profile::default());
    h.ready("ru");
    let connection = json!({"config":cfg});
    let info = h.ok("connect", connection);
    assert!(info["version"].is_string());
    let collection = format!("sdk_{}", mongodb::bson::oid::ObjectId::new().to_hex());
    let target = json!({"database":DATABASE,"collection":collection});
    let doc = json!({"_id":"a","total":{"$numberLong":"9223372036854775807"},"status":"new"});
    let mut insert = target.clone();
    insert["document"] = doc.clone();
    h.error(
        "review",
        json!({"operation":"insert","args":insert}),
        "read_only",
    );
    cfg["readOnly"] = json!(false);
    let connection = json!({"config":cfg});
    h.ok("connect", connection.clone());
    h.error("insert", insert.clone(), "unknown_operation");
    let discarded = h.review("insert", &insert);
    h.ok("discard_review", discarded.clone());
    h.error("apply", discarded, "invalid_review");
    h.error("apply", json!({"token":"1"}), "invalid_review");
    let mut aggregate = target.clone();
    aggregate["pipeline"] = json!([{"$out":collection}]);
    h.error("aggregate", aggregate.clone(), "unsafe_query");
    let token = h.review("insert", &insert);
    h.ok("connect", connection);
    h.error("apply", token, "invalid_review");
    let token = h.review("insert", &insert);
    let mut apply = token.clone();
    apply["document"] = json!({"_id":"unreviewed"});
    assert_eq!(h.ok("apply", apply)["changed"], true);
    h.error("apply", token, "invalid_review");
    let page = h.ok("find", target.clone());
    assert_eq!(page["rows"], json!([doc]));
    assert_eq!(
        page["rows"][0].to_string(),
        doc.to_string(),
        "BSON field order"
    );
    aggregate["pipeline"] = json!([{"$match":{"status":"new"}},{"$project":{"_id":0,"total":1}}]);
    assert_eq!(
        h.ok("aggregate", aggregate)["rows"][0],
        json!({"total":doc["total"]})
    );
    let mut replacement = insert;
    replacement["before"] = doc.clone();
    replacement["document"]["status"] = json!("processed");
    let token = h.review("replace", &replacement);
    h.ok("apply", token);
    let mut stale = target.clone();
    stale["before"] = doc;
    let token = h.review("delete", &stale);
    h.error("apply", token, "conflict");
    assert_eq!(
        h.ok("find", target.clone())["rows"][0],
        replacement["document"]
    );
    let token = h.review("drop_collection", &target);
    h.ok("apply", token);
    assert_eq!(h.ok("disconnect", json!({}))["connected"], false);
    h.error("find", target, "not_connected");
    assert!(h.profile.workspace.is_null());
    assert_eq!(h.secret_reads, 0);
}
