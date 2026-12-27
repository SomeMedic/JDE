//! Signed, permission-reviewed Hubble through the real macOS process sandbox.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use jde_modules::{Event, Manager, Manifest, Permission, ViewInput, catalog, package};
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
    let exe = fs::read(std::env::var_os("JDE_NEXUS_BIN").expect("JDE_NEXUS_BIN")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/nexus/module.json")).unwrap();
    let secret = package::generate_key().unwrap();
    let public = package::public_key(&secret).unwrap();
    let bytes = package::pack(&manifest, &exe, &secret).unwrap();
    let source = root.join("JDE-Hubble.jdemod.json");
    fs::write(
        &source,
        catalog::sign_entry(&manifest, &bytes, "JDE-Hubble.jdemod", &secret).unwrap(),
    )
    .unwrap();
    fs::write(root.join("JDE-Hubble.jdemod"), bytes).unwrap();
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
        .filter(|grant| *grant != Permission::Outbound)
        .collect::<Vec<_>>();
    assert!(manager.install(&entry, &incomplete, &cancel).is_err());
    assert!(manager.installed().unwrap().is_empty());
    manager
        .install(&entry, &manifest.permissions, &cancel)
        .unwrap();
    assert_eq!(
        manager
            .invoke(
                "jde.nexus",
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
        .send(json!({"action":"nexus","id":id,"operation":operation,"args":args}))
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
        "jde.nexus",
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
                assert_eq!(title, "Hubble");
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

#[test]
#[ignore = "JDE_NEXUS_BIN must point at a separately built macOS Hubble executable"]
fn nexus_signed_interactive_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let manager = install(temp.path());
    for ru in [false, true] {
        tab(&manager, temp.path(), ru, |input, message| {
            match message["kind"].as_str().unwrap() {
                "state" => {
                    assert_eq!(message["locale"], if ru { "ru" } else { "en" });
                    assert_eq!(
                        message["state"]["connections"].as_array().unwrap().len(),
                        usize::from(ru)
                    );
                    request(
                        input,
                        "save",
                        "save_connection",
                        json!({"config":{
                            "id":"loopback","name":"Dev","host":"127.0.0.1","port":27017,
                            "engine":"mongo","readOnly":true
                        }}),
                    );
                }
                "response" if message["id"] == "save" => {
                    assert_eq!(message["result"]["connections"][0]["name"], "Dev");
                    request(input, "query", "find", json!({}));
                }
                "response" => {
                    assert_eq!(message["id"], "query");
                    assert_eq!(message["error"], "not_connected");
                    return true;
                }
                "progress" => {}
                _ => panic!("unexpected message {message}"),
            }
            false
        });
    }
    manager.remove("jde.nexus", false).unwrap();
    assert!(manager.installed().unwrap().is_empty());
}

#[test]
#[ignore = "Run inside modules/nexus/tests/isolated.py with JDE_NEXUS_BIN"]
fn nexus_sandbox_can_read_both_engines() {
    let temp = tempfile::tempdir().unwrap();
    let manager = install(temp.path());
    for (engine, variable, database, operation) in [
        ("mongo", "NEXUS_MONGO_PORT", "nexus", "find"),
        ("redis", "NEXUS_REDIS_PORT", "0", "scan"),
    ] {
        let port = std::env::var(variable).unwrap().parse::<u16>().unwrap();
        tab(&manager, temp.path(), false, |input, message| {
            match message["kind"].as_str().unwrap() {
                "state" => request(
                    input,
                    "connect",
                    "connect",
                    json!({
                        "config":{"id":"loopback","name":"Dev","host":"127.0.0.1","port":port,
                                  "engine":engine,"database":database,"readOnly":true}
                    }),
                ),
                "response" if message["id"] == "connect" => {
                    assert_eq!(message["ok"], true, "{message}");
                    assert!(message["result"]["version"].is_string());
                    request(
                        input,
                        "read",
                        operation,
                        json!({"database":database,"collection":"sample","limit":5}),
                    );
                }
                "response" => {
                    assert_eq!(message["id"], "read");
                    assert_eq!(message["ok"], true, "{message}");
                    let field = if engine == "mongo" { "rows" } else { "keys" };
                    assert!(message["result"][field].is_array());
                    return true;
                }
                "progress" => {}
                _ => panic!("unexpected message {message}"),
            }
            false
        });
    }
    manager.remove("jde.nexus", false).unwrap();
}
