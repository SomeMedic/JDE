//! Signed, permission-reviewed Buran through the real macOS process sandbox.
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
    let exe = fs::read(std::env::var_os("JDE_BURAN_BIN").expect("JDE_BURAN_BIN")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/buran/module.json")).unwrap();
    let secret = package::generate_key().unwrap();
    let public = package::public_key(&secret).unwrap();
    let bytes = package::pack(&manifest, &exe, &secret).unwrap();
    let source = root.join("JDE-Buran.jdemod.json");
    fs::write(
        &source,
        catalog::sign_entry(&manifest, &bytes, "JDE-Buran.jdemod", &secret).unwrap(),
    )
    .unwrap();
    fs::write(root.join("JDE-Buran.jdemod"), bytes).unwrap();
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
        .filter(|grant| *grant != Permission::Containers)
        .collect::<Vec<_>>();
    assert!(manager.install(&entry, &incomplete, &cancel).is_err());
    assert!(manager.installed().unwrap().is_empty());
    manager
        .install(&entry, &manifest.permissions, &cancel)
        .unwrap();
    assert_eq!(
        manager
            .invoke(
                "jde.buran",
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
        .send(json!({"action":"buran","id":id,"operation":operation,"args":args}))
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
        "jde.buran",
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
                assert_eq!(title, "Buran");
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
#[ignore = "needs JDE_BURAN_BIN and macOS sandbox-exec"]
fn buran_signed_interactive_roundtrip() {
    let root = tempfile::tempdir().unwrap();
    let manager = install(root.path());
    for ru in [false, true] {
        tab(&manager, root.path(), ru, |input, msg| {
            match msg["kind"].as_str() {
                Some("state") => {
                    assert_eq!(msg["locale"], if ru { "ru" } else { "en" });
                    assert_eq!(msg["settings"]["engine"], "jde-buran");
                    assert_eq!(msg["settings"]["refresh"], if ru { 8 } else { 5 });
                    request(input, "1", "engines", json!({}));
                }
                Some("response") => match msg["id"].as_str() {
                    Some("1") => {
                        assert_eq!(msg["ok"], true, "{msg}");
                        assert_eq!(msg["result"]["engines"][0]["id"], "jde-buran");
                        request(input, "2", "snapshot", json!({"engine":"not_an_engine"}));
                    }
                    Some("2") => {
                        assert_eq!(msg["error"], "unknown_engine", "{msg}");
                        request(input, "3", "preferences", json!({"refresh":8,"share":true}));
                    }
                    Some("3") => {
                        assert_eq!(msg["result"]["refresh"], 8);
                        assert!(msg["result"].get("share").is_none());
                        return true;
                    }
                    _ => panic!("unexpected response {msg}"),
                },
                _ => panic!("unexpected event {msg}"),
            }
            false
        });
    }
}

#[test]
#[ignore = "JDE_BURAN_LIVE=1, JDE_BURAN_BIN and isolated test container"]
fn buran_live_terminal_roundtrip() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    assert_eq!(std::env::var("JDE_BURAN_LIVE").unwrap(), "1");
    let id = std::env::var("JDE_BURAN_CONTAINER").unwrap();
    assert_eq!(id.len(), 64);
    let root = tempfile::tempdir().unwrap();
    let manager = install(root.path());
    let mut session = Value::Null;
    let mut output = vec![];
    tab(&manager, root.path(), true, |input, msg| {
        let send = |op: &str, mut args: Value| {
            args["engine"] = json!("jde-buran");
            request(input, op, op, args)
        };
        if msg["kind"] == "state" {
            send("shell_open", json!({"id":id,"cols":80,"rows":24}));
            return false;
        }
        assert_eq!(msg["ok"], true, "{msg}");
        let reply = &msg["result"];
        match msg["id"].as_str().unwrap() {
            "shell_open" => {
                session = reply["session"].clone();
                send(
                    "shell_resize",
                    json!({"session":session,"cols":98,"rows":31}),
                );
            }
            "shell_resize" => send(
                "shell_input",
                json!({"session":session,"data":STANDARD.encode("echo $((4550+987))\r")}),
            ),
            "shell_input" | "shell_read" => {
                if let Some(data) = reply["data"].as_str() {
                    output.extend(STANDARD.decode(data).unwrap());
                }
                if String::from_utf8_lossy(&output).contains("5537") {
                    send("shell_close", json!({"session":session}));
                } else {
                    std::thread::sleep(Duration::from_millis(40));
                    send("shell_read", json!({"session":session}));
                }
            }
            "shell_close" => send("stats", json!({})),
            "stats" => {
                assert!(reply.as_array().unwrap().iter().any(|row| row["ID"] == id));
                send("system", json!({}));
            }
            "system" => {
                assert!(reply["capacity"]["memory"].as_u64().unwrap() > 0);
                send("events", json!({}));
            }
            "events" => {
                assert!(reply.is_array());
                send("builds", json!({}));
            }
            "builds" => {
                assert!(reply.is_array());
                return true;
            }
            _ => panic!("unexpected event {msg}"),
        }
        false
    });
}
