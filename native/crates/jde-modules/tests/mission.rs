//! Signed, permission-reviewed Mission through the real macOS process sandbox.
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
    let exe = fs::read(std::env::var_os("JDE_MISSION_BIN").expect("JDE_MISSION_BIN")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/mission/module.json")).unwrap();
    let secret = package::generate_key().unwrap();
    let public = package::public_key(&secret).unwrap();
    let bytes = package::pack(&manifest, &exe, &secret).unwrap();
    let source = root.join("JDE-Mission.jdemod.json");
    fs::write(
        &source,
        catalog::sign_entry(&manifest, &bytes, "JDE-Mission.jdemod", &secret).unwrap(),
    )
    .unwrap();
    fs::write(root.join("JDE-Mission.jdemod"), bytes).unwrap();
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
        .filter(|grant| *grant != Permission::ReadProject)
        .collect::<Vec<_>>();
    assert!(manager.install(&entry, &incomplete, &cancel).is_err());
    assert!(manager.installed().unwrap().is_empty());
    manager
        .install(&entry, &manifest.permissions, &cancel)
        .unwrap();
    assert_eq!(
        manager
            .invoke(
                "jde.mission",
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
        .send(json!({"action":"mission","id":id,"revision":revision,"operation":operation,"args":args}))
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
        "jde.mission",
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
                assert_eq!(title, "Mission");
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

fn git(root: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Mission Test",
            "-c",
            "user.email=mission@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

#[test]
#[ignore = "requires JDE_MISSION_BIN and macOS sandbox-exec"]
fn mission_signed_interactive_roundtrip() {
    let root = tempfile::tempdir().unwrap();
    let m = install(root.path());
    let dir = root.path().join("Atlas");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    git(&dir, &["init", "-b", "main"]);
    git(&dir, &["add", "main.rs"]);
    git(&dir, &["commit", "-m", "Initial file"]);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    tab(&m, &dir, true, |i, msg| {
        match msg["id"].as_str().unwrap_or_default() {
            "" => {
                assert_eq!(msg["locale"], "ru", "{msg}");
                assert_eq!(msg["value"]["tasks"], json!([]));
                request(
                    i,
                    "s",
                    0,
                    "sprint",
                    json!({"name":"Спринт","goal":"Работа без сети","start":"2028-03-01","end":"2028-03-14"}),
                );
            }
            "s" => {
                assert_eq!(msg["value"]["activeSprint"], 1, "{msg}");
                request(
                    i,
                    "create",
                    1,
                    "create",
                    json!({"title":"Retry","sprint":1,"files":["main.rs"]}),
                );
            }
            "create" => {
                assert_eq!(msg["revision"], 2, "{msg}");
                request(i, "stale", 1, "delete", json!({"id":1}));
            }
            "stale" => {
                assert_eq!(msg["error"], "conflict", "{msg}");
                request(i, "read", 2, "read", json!({"path":"main.rs"}));
            }
            "read" => {
                assert_eq!(msg["result"], "fn main() {}\n", "{msg}");
                request(i, "denied", 2, "read", json!({"path":".git/config"}));
            }
            "denied" => {
                assert_eq!(msg["error"], "invalid_path");
                request(i, "git", 2, "gitInfo", json!({}));
            }
            "git" => {
                assert_eq!(msg["result"]["branch"], "main", "{msg}");
                assert_eq!(msg["result"]["commits"][0]["hash"], head, "{msg}");
                assert_eq!(
                    msg["result"]["commits"][0]["subject"], "Initial file",
                    "{msg}"
                );
                request(
                    i,
                    "branch",
                    2,
                    "branch",
                    json!({"id":1,"branch":"task/atl-1"}),
                );
            }
            "branch" => {
                assert_eq!(msg["value"]["tasks"][0]["branch"], "task/atl-1", "{msg}");
                request(i, "move", 3, "move", json!({"id":1,"status":"doing"}));
            }
            "move" => {
                assert_eq!(msg["value"]["tasks"][0]["status"], "doing", "{msg}");
                request(i, "close", 4, "close", json!({"id":1}));
            }
            "close" => {
                assert_eq!(msg["value"]["tasks"][0]["sprint"], 0, "{msg}");
                request(i, "undo", 5, "undo", json!({}));
            }
            "undo" => {
                assert_eq!(msg["value"]["tasks"][0]["sprint"], 1, "{msg}");
                assert_eq!(msg["redo"], true);
                request(i, "redo", 6, "redo", json!({}));
            }
            "redo" => {
                assert_eq!(msg["revision"], 7, "{msg}");
                return true;
            }
            _ => panic!("{msg}"),
        }
        false
    });
    assert_eq!(git(&dir, &["branch", "--show-current"]), "main");
    assert_eq!(git(&dir, &["rev-parse", "task/atl-1"]), head);
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    tab(&m, &dir, false, |_, msg| {
        assert_eq!(msg["locale"], "en");
        assert_eq!(msg["revision"], 7, "{msg}");
        assert_eq!(msg["value"]["tasks"][0]["sprint"], 0);
        assert_eq!(msg["value"]["tasks"][0]["branch"], "task/atl-1");
        assert_eq!(msg["undo"], false);
        true
    });
    let other = root.path().join("copy").join("Atlas");
    fs::create_dir_all(&other).unwrap();
    tab(&m, &other, false, |_, msg| {
        assert_eq!(msg["revision"], 0);
        assert_eq!(msg["value"]["tasks"], json!([]));
        true
    });
}
