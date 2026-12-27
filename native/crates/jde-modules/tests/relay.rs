//! Run the actual signed Apollo executable through installation, trust, broker jobs
//! and the interactive bridge. Every Git mutation belongs to a disposable project.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use jde_modules::{Event, Manager, Manifest, Permission, ViewInput, catalog, package};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn git(project: &Path, args: &[&str]) -> String {
    let output = Command::new("/usr/bin/git")
        .current_dir(project)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Git fixture {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn request(input: &ViewInput, id: &str, operation: &str, args: Value) {
    input
        .send(json!({"action":"relay","id":id,"operation":operation,"args":args}))
        .unwrap();
}

fn with_tab(
    manager: &Manager,
    project: &Path,
    ru: bool,
    mut handle: impl FnMut(&ViewInput, &Value) -> bool,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let (done, wait) = mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || {
        if wait.recv_timeout(Duration::from_secs(30)).is_err() {
            flag.store(true, Ordering::Release);
        }
    });
    let mut input = None;
    let mut completed = false;
    let started = Instant::now();
    let result = manager.invoke(
        "jde.relay",
        "open",
        json!({"profile":"Apollo Integration Test"}),
        Some(project),
        true,
        ru,
        &cancel,
        &mut |event| match event {
            Event::OpenView {
                module,
                title,
                html,
                input: channel,
                reply,
                ..
            } => {
                assert_eq!(module, "jde.relay");
                assert_eq!(title, "Apollo");
                assert!(html.contains("<!--CSP-->"));
                assert!(html.contains("nonce=\"JDE_NONCE\""));
                assert!(html.contains("acquireVsCodeApi"));
                channel.send(json!({"action":"ready"})).unwrap();
                input = Some(channel);
                reply.send(Ok(())).unwrap();
            }
            Event::PostMessage { message, reply } => {
                completed |= handle(input.as_ref().unwrap(), &message);
                reply.send(Ok(())).unwrap();
                if completed {
                    cancel.store(true, Ordering::Release);
                }
            }
            _ => panic!("Apollo must not request an unexpected prompt"),
        },
    );
    let _ = done.send(());
    watchdog.join().unwrap();
    assert!(completed, "Apollo response missing: {result:?}");
    assert!(started.elapsed() < Duration::from_secs(30));
    assert!(input.unwrap().send(json!({"action":"ready"})).is_err());
}

fn wait_for(path: &Path) {
    let start = Instant::now();
    while !path.is_file() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(path.is_file(), "The disposable Git hook did not start");
}

#[test]
#[ignore = "JDE_RELAY_BIN must point at the separately built Apollo executable"]
fn relay_signed_interactive_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let project = dir.join("project");
    fs::create_dir(&project).unwrap();
    git(
        &project,
        &["init", "--quiet", "--initial-branch=main", "--template="],
    );
    for (name, value) in [
        ("user.name", "Apollo Integration Test"),
        ("user.email", "relay@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&project, &["config", "--local", name, value]);
    }
    fs::create_dir_all(project.join(".git/hooks")).unwrap();
    fs::write(project.join("file.txt"), "first\n").unwrap();
    git(&project, &["add", "--", "file.txt"]);
    git(&project, &["commit", "--quiet", "--message=Initial"]);
    fs::write(project.join("file.txt"), "second\n").unwrap();

    let exe = fs::read(std::env::var_os("JDE_RELAY_BIN").unwrap()).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/relay/module.json")).unwrap();
    assert_eq!(manifest.id, "jde.relay");
    assert!(manifest.permissions.contains(&Permission::Git));
    let mut random = [0; 32];
    getrandom::fill(&mut random).unwrap();
    let key = random.map(|byte| format!("{byte:02x}")).join("");
    let public = package::public_key(&key).unwrap();
    let bytes = package::pack(&manifest, &exe, &key).unwrap();
    let signed = catalog::sign_entry(&manifest, &bytes, "JDE-Apollo.jdemod", &key).unwrap();
    let source = dir.join("JDE-Apollo.jdemod.json");
    fs::write(&source, signed).unwrap();
    fs::write(dir.join("JDE-Apollo.jdemod"), bytes).unwrap();
    let manager = Manager::new(dir.join("profile"), env!("CARGO_PKG_VERSION").into());
    let cancel = AtomicBool::new(false);
    manager
        .add_catalog(source.to_str().unwrap(), &public)
        .unwrap();
    let entry = manager.catalog(&cancel).unwrap().remove(0);
    let without_git = manifest
        .permissions
        .iter()
        .copied()
        .filter(|permission| *permission != Permission::Git)
        .collect::<Vec<_>>();
    assert!(manager.install(&entry, &without_git, &cancel).is_err());
    assert!(manager.installed().unwrap().is_empty());
    manager
        .install(&entry, &manifest.permissions, &cancel)
        .unwrap();
    assert_eq!(
        manager
            .invoke(
                "jde.relay",
                "open",
                json!({}),
                Some(&project),
                false,
                false,
                &cancel,
                &mut |_| panic!("An untrusted project must not open Apollo"),
            )
            .unwrap_err(),
        "untrusted_project"
    );

    let draft = json!({"drafts":{".":{"summary":"Черновик","description":"Keep unsent text","coauthors":""}},"preferences":{"diffMode":"split"}});
    with_tab(&manager, &project, true, |input, message| {
        if message["kind"] == "state" {
            assert_eq!(message["locale"], "ru");
            request(input, "persist", "persist", json!({"state":draft}));
        } else if message["kind"] == "response" {
            assert_eq!(message["ok"], true, "{message}");
            match message["id"].as_str().unwrap() {
                "persist" => {
                    assert_eq!(message["result"]["saved"], true);
                    request(input, "status", "status", json!({}));
                }
                "status" => {
                    assert_eq!(message["result"]["repository"]["branch"], "main");
                    assert!(
                        message["result"]["files"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|file| file["path"] == "file.txt" && file["unstaged"] == true)
                    );
                    request(input, "diff", "diff", json!({"path":"file.txt"}));
                }
                "diff" => {
                    let patch = message["result"]["patch"].as_str().unwrap();
                    assert!(patch.contains("-first") && patch.contains("+second"));
                    request(input, "stage", "stage", json!({"paths":["file.txt"]}));
                }
                "stage" => request(
                    input,
                    "commit",
                    "commit",
                    json!({"summary":"Verified Apollo commit"}),
                ),
                "commit" => return true,
                _ => panic!("Unexpected reply: {message}"),
            }
        } else {
            assert_eq!(message["kind"], "progress", "{message}");
        }
        false
    });
    assert_eq!(git(&project, &["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(
        git(&project, &["log", "-1", "--format=%s"]),
        "Verified Apollo commit"
    );
    assert!(git(&project, &["status", "--porcelain"]).is_empty());

    // A real slow hook proves that cancelling a broker job remains responsive
    // while drafts continue to persist. The hook cannot finish a cancelled commit.
    fs::write(project.join("file.txt"), "third\n").unwrap();
    git(&project, &["add", "--", "file.txt"]);
    let hook = project.join(".git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\necho \"$$\" > .git/relay-hook.started\nsleep 20\necho completed > .git/relay-hook.finished\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let marker = project.join(".git/relay-hook.started");
    let mut saved = false;
    let mut cancelled = false;
    let mut stopped = false;
    let mut sent = false;
    with_tab(&manager, &project, false, |input, message| {
        match message["kind"].as_str().unwrap() {
            "state" => {
                assert_eq!(message["locale"], "en");
                assert_eq!(message["state"]["drafts"]["."]["summary"], "Черновик");
                request(
                    input,
                    "slow",
                    "commit",
                    json!({"summary":"Must not commit"}),
                );
            }
            "progress" if message["active"] == true && !sent => {
                wait_for(&marker);
                sent = true;
                request(
                    input,
                    "save",
                    "persist",
                    json!({"state":{"drafts":{".":{"summary":"Survives cancellation"}},"preferences":{"diffMode":"unified"}}}),
                );
                request(input, "cancel", "cancel", json!({}));
            }
            "progress" => {}
            "response" => match message["id"].as_str().unwrap() {
                "save" => {
                    assert_eq!(message["ok"], true, "{message}");
                    saved = true;
                }
                "cancel" => {
                    assert_eq!(message["ok"], true, "{message}");
                    // Cancellation requests are nonblocking. The broker replies
                    // with the current job state; the original operation must
                    // subsequently report its terminal cancellation separately.
                    assert!(
                        message["result"] == json!({"state":"running"})
                            || message["result"] == json!({"state":"done","error":"cancelled"}),
                        "{message}"
                    );
                    cancelled = true;
                }
                "slow" => {
                    assert_eq!(message["ok"], false, "{message}");
                    assert_eq!(message["error"]["code"], "cancelled");
                    stopped = true;
                }
                _ => panic!("Unexpected reply: {message}"),
            },
            _ => panic!("Unexpected message: {message}"),
        }
        saved && cancelled && stopped
    });
    assert_eq!(git(&project, &["rev-list", "--count", "HEAD"]), "2");
    assert!(!project.join(".git/relay-hook.finished").exists());
    assert!(!project.join(".git/index.lock").exists());
    let pid = fs::read_to_string(marker).unwrap();
    assert!(pid.trim().bytes().all(|byte| byte.is_ascii_digit()));
    let start = Instant::now();
    while Command::new("/bin/kill")
        .args(["-0", pid.trim()])
        .output()
        .unwrap()
        .status
        .success()
    {
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "Cancelled Git hook is still alive"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // Reopening acquires the module lock again and restores only profile data.
    with_tab(&manager, &project, false, |input, message| {
        if message["kind"] == "state" {
            assert_eq!(
                message["state"]["drafts"]["."]["summary"],
                "Survives cancellation"
            );
            request(input, "outside", "status", json!({"repo":"../outside"}));
        } else if message["kind"] == "response" {
            assert_eq!(message["id"], "outside");
            assert_eq!(message["ok"], false);
            assert_eq!(message["error"]["code"], "invalid_repository");
            return true;
        } else {
            panic!("Unexpected message: {message}");
        }
        false
    });
    manager.set_enabled("jde.relay", false).unwrap();
    assert!(
        manager
            .invoke(
                "jde.relay",
                "open",
                json!({}),
                Some(&project),
                true,
                false,
                &cancel,
                &mut |_| panic!("Disabled Apollo opened")
            )
            .is_err()
    );
    manager.remove("jde.relay", false).unwrap();
    assert!(manager.installed().unwrap().is_empty());
    assert_eq!(
        fs::read_to_string(project.join("file.txt")).unwrap(),
        "third\n"
    );
}
