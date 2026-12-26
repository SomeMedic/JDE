//! Signed, permission-reviewed Strata through the real macOS process sandbox.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use jde_modules::{Event, Manager, Manifest, Permission, ViewInput, broker, catalog, package};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

fn install(root: &Path) -> Manager {
    let exe = fs::read(std::env::var_os("JDE_STRATA_BIN").expect("JDE_STRATA_BIN")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/strata/module.json")).unwrap();
    let secret = package::generate_key().unwrap();
    let public = package::public_key(&secret).unwrap();
    let bytes = package::pack(&manifest, &exe, &secret).unwrap();
    let source = root.join("JDE-Strata.jdemod.json");
    fs::write(
        &source,
        catalog::sign_entry(&manifest, &bytes, "JDE-Strata.jdemod", &secret).unwrap(),
    )
    .unwrap();
    fs::write(root.join("JDE-Strata.jdemod"), bytes).unwrap();
    let manager = Manager::new(root.join("profile"), env!("CARGO_PKG_VERSION").into());
    let cancel = AtomicBool::new(false);
    manager
        .add_catalog(source.to_str().unwrap(), &public)
        .unwrap();
    let entry = manager.catalog(&cancel).unwrap().remove(0);
    let incomplete = manifest
        .permissions
        .iter()
        .copied()
        .filter(|grant| *grant != Permission::LocalFiles)
        .collect::<Vec<_>>();
    assert!(manager.install(&entry, &incomplete, &cancel).is_err());
    assert!(manager.installed().unwrap().is_empty());
    manager
        .install(&entry, &manifest.permissions, &cancel)
        .unwrap();
    assert_eq!(
        manager
            .invoke(
                "jde.strata",
                "open",
                json!({}),
                Some(root),
                false,
                false,
                &cancel,
                &mut |_| panic!("untrusted code ran")
            )
            .unwrap_err(),
        "untrusted_project"
    );
    manager
}

fn request(input: &ViewInput, id: &str, operation: &str, args: Value) {
    input
        .send(json!({"action":"strata","id":id,"operation":operation,"args":args}))
        .unwrap();
}

fn tab(
    manager: &Manager,
    project: &Path,
    ru: bool,
    mut handle: impl FnMut(&ViewInput, &Value) -> bool,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || {
        if wait.recv_timeout(Duration::from_secs(30)).is_err() {
            flag.store(true, Ordering::Release);
        }
    });
    let mut input = None;
    let mut complete = false;
    let result = manager.invoke(
        "jde.strata",
        "open",
        json!({}),
        Some(project),
        true,
        ru,
        &cancel,
        &mut |event| match event {
            Event::OpenView {
                title,
                html,
                input: channel,
                reply,
                ..
            } => {
                assert_eq!(title, "Strata");
                assert!(html.contains("nonce=\"JDE_NONCE\"") && html.contains("<!--CSP-->"));
                channel.send(json!({"action":"ready"})).unwrap();
                input = Some(channel);
                reply.send(Ok(())).unwrap();
            }
            Event::PostMessage { message, reply } => {
                reply.send(Ok(())).unwrap();
                complete |= handle(input.as_ref().unwrap(), &message);
                if complete {
                    cancel.store(true, Ordering::Release);
                }
            }
            _ => panic!("unexpected module prompt"),
        },
    );
    let _ = done.send(());
    watchdog.join().unwrap();
    assert!(
        complete,
        "module stopped before completing the scenario: {result:?}"
    );
    assert!(input.unwrap().send(json!({"action":"ready"})).is_err());
}

fn config(database: &str, read_only: bool) -> Value {
    json!({"id":"local","name":"Local SQLite","engine":"sqlite","database":database,"readOnly":read_only,"timeoutSeconds":3})
}

#[test]
#[ignore = "JDE_STRATA_BIN must point at the separately built Strata executable"]
fn strata_signed_interactive_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let manager = install(temp.path());
    for ru in [false, true] {
        let mut query_cancelled = false;
        let mut cancellation_acknowledged = false;
        let mut sent_cancel = false;
        tab(&manager, temp.path(), ru, |input, message| {
            if message["kind"] == "state" {
                assert_eq!(message["locale"], if ru { "ru" } else { "en" });
                request(
                    input,
                    "connect",
                    "connect",
                    json!({"config":config(":memory:",false)}),
                );
            } else if message["kind"] == "progress"
                && message["active"] == true
                && message["operation"] == "query"
                && sent_cancel
            {
                request(input, "cancel", "cancel", json!({}));
                sent_cancel = false;
            } else if message["kind"] == "response" {
                let id = message["id"].as_str().unwrap();
                if id == "readonly" {
                    assert_eq!(message["ok"], false);
                } else if id == "slow" {
                    assert_eq!(message["ok"], false, "{message}");
                    assert!(
                        matches!(
                            message["error"].as_str(),
                            Some("query_cancelled" | "cancelled" | "query_timeout")
                        ),
                        "{message}"
                    );
                    query_cancelled = true;
                } else {
                    assert_eq!(message["ok"], true, "{message}");
                }
                match id {
                    "connect" => request(
                        input,
                        "create",
                        "query",
                        json!({"sql":"CREATE TABLE example(id INTEGER PRIMARY KEY, label TEXT, note TEXT)"}),
                    ),
                    "create" => request(
                        input,
                        "insert",
                        "query",
                        json!({"sql":"INSERT INTO example VALUES(?1,?2,?3)","params":[1,"Привет",null]}),
                    ),
                    "insert" => request(input, "commit", "commit", json!({"confirmed":true})),
                    "commit" => {
                        assert_eq!(message["result"]["committed"], true);
                        request(
                            input,
                            "read",
                            "query",
                            json!({"sql":"SELECT label,note FROM example"}),
                        );
                    }
                    "read" => {
                        assert_eq!(message["result"]["rows"], json!([["Привет", null]]));
                        request(input, "rollback", "rollback", json!({"confirmed":true}));
                    }
                    "rollback" => request(
                        input,
                        "roconnect",
                        "connect",
                        json!({"config":config(":memory:",true)}),
                    ),
                    "roconnect" => request(
                        input,
                        "readonly",
                        "query",
                        json!({"sql":"CREATE TABLE forbidden(id INTEGER)"}),
                    ),
                    "readonly" => request(
                        input,
                        "reconnect",
                        "connect",
                        json!({"config":config(":memory:",false),"confirmed":true}),
                    ),
                    "reconnect" => {
                        sent_cancel = true;
                        request(
                            input,
                            "slow",
                            "query",
                            json!({"sql":"WITH RECURSIVE n(x) AS (VALUES(0) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n"}),
                        );
                    }
                    "cancel" => {
                        assert_eq!(message["result"]["requested"], true);
                        cancellation_acknowledged = true;
                    }
                    _ => {}
                }
            }
            query_cancelled && cancellation_acknowledged
        });
    }
}

#[test]
#[ignore = "JDE_STRATA_BIN must point at the separately built Strata executable"]
fn strata_signed_sandbox_opens_only_an_explicitly_granted_sqlite_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let manager = install(&root);
    let database = root.join("selected.sqlite");
    let denied = root.join("unselected.sqlite");
    fs::write(&database, []).unwrap();
    fs::write(&denied, []).unwrap();
    broker::allow_local_file(
        manager.profile_root(),
        "jde.strata",
        "database",
        &database,
        broker::LocalFileKind::SqliteWrite,
    )
    .unwrap();
    tab(&manager, &root, false, |input, message| {
        if message["kind"] == "state" {
            request(
                input,
                "denied",
                "connect",
                json!({"config":config(denied.to_str().unwrap(),false)}),
            );
        } else if message["kind"] == "response" {
            let id = message["id"].as_str().unwrap();
            if id == "denied" {
                assert_eq!(message["ok"], false);
                request(
                    input,
                    "allowed",
                    "connect",
                    json!({"config":config(database.to_str().unwrap(),false)}),
                );
            } else {
                assert_eq!(message["ok"], true, "{message}");
                match id {
                    "allowed" => request(
                        input,
                        "create",
                        "query",
                        json!({"sql":"CREATE TABLE approved(id INTEGER)"}),
                    ),
                    "create" => request(input, "commit", "commit", json!({"confirmed":true})),
                    "commit" => request(input, "close", "disconnect", json!({"confirmed":true})),
                    "close" => return true,
                    _ => {}
                }
            }
        }
        false
    });
    let before_revocation = fs::read(&database).unwrap();
    broker::revoke_local_files(manager.profile_root(), "jde.strata", &["database".into()]).unwrap();
    assert!(
        broker::list_file_grants(manager.profile_root(), "jde.strata")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
    tab(&manager, &root, false, |input, message| {
        if message["kind"] == "state" {
            request(
                input,
                "revoked",
                "connect",
                json!({"config":config(database.to_str().unwrap(),false)}),
            );
        } else if message["kind"] == "response" && message["id"] == "revoked" {
            assert_eq!(
                message["ok"], false,
                "the restarted process retained revoked access: {message}"
            );
            return true;
        }
        false
    });
    assert_eq!(fs::read(&database).unwrap(), before_revocation);
    assert!(fs::metadata(database).unwrap().len() > 0);
    assert_eq!(fs::metadata(denied).unwrap().len(), 0);
}
