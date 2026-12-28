//! Signed, permission-reviewed Horizon through the real macOS process sandbox.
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
    let exe = fs::read(std::env::var_os("JDE_HORIZON_BIN").expect("JDE_HORIZON_BIN")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/horizon/module.json")).unwrap();
    let secret = package::generate_key().unwrap();
    let public = package::public_key(&secret).unwrap();
    let bytes = package::pack(&manifest, &exe, &secret).unwrap();
    let source = root.join("JDE-Horizon.jdemod.json");
    fs::write(
        &source,
        catalog::sign_entry(&manifest, &bytes, "JDE-Horizon.jdemod", &secret).unwrap(),
    )
    .unwrap();
    fs::write(root.join("JDE-Horizon.jdemod"), bytes).unwrap();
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
                "jde.horizon",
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

fn request(input: &ViewInput, id: &str, revision: u64, operation: &str, args: Value) {
    input
        .send(json!({"action":"horizon","id":id,"revision":revision,"operation":operation,"args":args}))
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
        "jde.horizon",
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
                assert_eq!(title, "Horizon");
                assert!(html.contains("nonce=\"JDE_NONCE\"") && html.contains("<!--CSP-->"));
                assert!(html.contains("Horizon · Transit"));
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
#[ignore = "requires JDE_HORIZON_BIN and macOS sandbox-exec"]
fn horizon_signed_interactive_roundtrip() {
    let root = tempfile::tempdir().unwrap();
    let manager = install(root.path());
    let first = root.path().join("one").join("Atlas");
    let second = root.path().join("two").join("Atlas");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
    let bookmarks = json!([{"title":"JDE","url":"https://example.org/"}]);
    tab(&manager, &first, true, |input, msg| {
        assert_eq!(msg["locale"], "ru", "{msg}");
        match msg["id"].as_str().unwrap() {
            "" => {
                assert_eq!(msg["kind"], "state", "{msg}");
                assert_eq!(msg["revision"], 0);
                assert_eq!(msg["project"], "Atlas");
                assert_eq!(msg["servers"][0]["url"], "http://localhost:5173/");
                let mut value = msg["value"].clone();
                assert_eq!(value["bookmarks"], json!([]));
                value["bookmarks"] = bookmarks.clone();
                request(input, "first", 0, "save", json!({"value":value}));
            }
            "first" => {
                assert_eq!(msg["revision"], 1, "{msg}");
                assert_eq!(msg["value"]["bookmarks"], bookmarks);
                let mut value = msg["value"].clone();
                value["tabs"][0]["url"] = json!("file:///local");
                request(input, "invalid", 1, "save", json!({"value":value}));
            }
            "invalid" => {
                assert_eq!(msg["error"], "invalid_url", "{msg}");
                request(input, "stale", 0, "save", json!({}));
            }
            "stale" => {
                assert_eq!(msg["error"], "conflict", "{msg}");
                request(input, "verify", 1, "reload", json!({}));
            }
            "verify" => {
                assert_eq!(msg["revision"], 1, "{msg}");
                assert_eq!(msg["value"]["tabs"][0]["url"], "");
                assert_eq!(msg["value"]["bookmarks"], bookmarks);
                return true;
            }
            _ => panic!("unexpected Horizon response: {msg}"),
        }
        false
    });
    tab(&manager, &first, false, |_, msg| {
        assert_eq!(msg["locale"], "en", "{msg}");
        assert_eq!(msg["revision"], 1);
        assert_eq!(msg["value"]["bookmarks"], bookmarks);
        true
    });
    tab(&manager, &second, false, |_, msg| {
        assert_eq!(msg["project"], "Atlas", "{msg}");
        assert_eq!(msg["revision"], 0);
        assert_eq!(msg["servers"], json!([]));
        assert_eq!(msg["value"]["bookmarks"], json!([]));
        true
    });
}
