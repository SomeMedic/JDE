//! Signed, permission-reviewed Pioneer through the real macOS process sandbox.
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
    let exe = fs::read(std::env::var_os("JDE_PIONEER_BIN").expect("JDE_PIONEER_BIN")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/pioneer/module.json")).unwrap();
    let secret = package::generate_key().unwrap();
    let public = package::public_key(&secret).unwrap();
    let bytes = package::pack(&manifest, &exe, &secret).unwrap();
    let source = root.join("JDE-Pioneer.jdemod.json");
    fs::write(
        &source,
        catalog::sign_entry(&manifest, &bytes, "JDE-Pioneer.jdemod", &secret).unwrap(),
    )
    .unwrap();
    fs::write(root.join("JDE-Pioneer.jdemod"), bytes).unwrap();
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
                "jde.pioneer",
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
        .send(json!({"action":"pioneer","id":id,"operation":operation,"args":args}))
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
        "jde.pioneer",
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
                assert_eq!(title, "Pioneer");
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
#[ignore = "JDE_PIONEER_BIN must point at a separately built macOS Pioneer executable"]
fn pioneer_signed_interactive_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let manager = install(temp.path());
    let project = temp.path().join("workspace");
    fs::create_dir(&project).unwrap();
    for ru in [false, true] {
        tab(&manager, &project, ru, |input, message| {
            let next = |id, op, args| request(input, id, op, args);
            let data = &message["result"];
            match message["kind"].as_str().unwrap() {
                "state" => {
                    assert_eq!(message["locale"], if ru { "ru" } else { "en" });
                    assert_eq!(
                        message["servers"].as_array().unwrap().len(),
                        usize::from(ru)
                    );
                    next(
                        "config",
                        "save_server",
                        json!({"id":"loop","config":{
                            "id":"loop","name":"Loopback","user":"demo","host":"127.0.0.1",
                            "port":22,"pin":format!("SHA256:{}","A".repeat(43))
                        }}),
                    );
                }
                "response" => match message["id"].as_str().unwrap() {
                    "config" => {
                        assert_eq!(data[0]["name"], "Loopback", "{message}");
                        assert_eq!(data[0]["saved"], false);
                        next("read", "local_list", json!({"path":""}));
                    }
                    "read" => {
                        assert_eq!(data.as_array().unwrap().len(), usize::from(ru));
                        next("escape", "local_list", json!({"path":".."}));
                    }
                    "escape" => {
                        assert_eq!(message["ok"], false);
                        next(
                            "write",
                            "local_write",
                            json!({"path":"test.bin","offset":0,"data":"AP8=","last":true}),
                        );
                    }
                    "write" => {
                        assert_eq!(message["ok"], !ru, "{message}");
                        if ru {
                            assert_eq!(message["error"], "conflict")
                        }
                        next(
                            "verify",
                            "local_read",
                            json!({"path":"test.bin","offset":0}),
                        );
                    }
                    "verify" => {
                        assert_eq!(data["data"], "AP8=");
                        assert_eq!(data["eof"], true);
                        next("offline", "shell_open", json!({}));
                    }
                    "offline" => {
                        assert_eq!(message["error"], "ssh_disconnected");
                        return true;
                    }
                    _ => panic!("unexpected reply {message}"),
                },
                _ => panic!("unexpected message {message}"),
            }
            false
        });
    }
    manager.remove("jde.pioneer", false).unwrap();
}

#[test]
#[ignore = "requires JDE_PIONEER_BIN and the disposable server in modules/pioneer/tests/isolated.py"]
fn pioneer_signed_ssh_roundtrip() {
    let fixture = std::env::var("PIONEER_FIXTURE").unwrap();
    let fixture = Path::new(&fixture);
    assert!(
        fixture
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("jde-pioneer-")
    );
    let host = "127.0.0.1";
    let port: u16 = std::env::var("PIONEER_FIXTURE_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let echo: u16 = std::env::var("PIONEER_ECHO_PORT").unwrap().parse().unwrap();
    let user = std::env::var("PIONEER_FIXTURE_USER").unwrap();
    let pin = std::env::var("PIONEER_FIXTURE_PIN").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let manager = install(temp.path());
    let project = temp.path().join("workspace");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("input"), b"pioneer\x00\xff").unwrap();
    let hold = fixture.join("scratch/hold-metrics");
    fs::write(&hold, []).unwrap();
    tab(&manager, &project, false, |input, message| {
        let next = |op, mut args: Value| {
            args["session"] = json!("login");
            request(input, op, op, args);
        };
        match message["kind"].as_str().unwrap() {
            "state" => next("probe", json!({"host":host,"port":port})),
            "output" | "exit" => {}
            "response" => {
                let op = message["id"].as_str().unwrap();
                if matches!(op, "stale_shell" | "stale_logout") {
                    assert_eq!(message["ok"], false);
                    assert_eq!(message["error"], "ssh_disconnected");
                    if op == "stale_shell" {
                        request(
                            input,
                            "stale_logout",
                            "logout",
                            json!({"session":"previous"}),
                        );
                    } else {
                        next("remote_stats", json!({}));
                        next("shell_open", json!({"id":"term","cols":80,"rows":24}));
                    }
                    return false;
                }
                assert_eq!(message["ok"], true, "{op} failed: {}", message["error"]);
                let data = &message["result"];
                match op {
                    "probe" => {
                        assert_eq!(data, &pin);
                        next(
                            "save_server",
                            json!({"id":"local","config":{
                                "id":"local","name":"Test","host":host,"port":port,"user":user,"pin":pin
                            }}),
                        );
                    }
                    "save_server" => next(
                        "login",
                        json!({"id":"local","credentials":{
                            "key":fs::read_to_string(fixture.join("client")).unwrap()
                        }}),
                    ),
                    "login" => request(
                        input,
                        "stale_shell",
                        "shell_open",
                        json!({
                            "session":"previous","id":"term","cols":80,"rows":24
                        }),
                    ),
                    "shell_open" => fs::remove_file(&hold).unwrap(),
                    "remote_stats" => {
                        assert!(!hold.exists(), "metrics blocked terminal startup");
                        assert!(data["latency"].is_number());
                        next("local_read", json!({"path":"input","offset":0}));
                    }
                    "local_read" => next(
                        "write",
                        json!({"path":fixture.join("scratch/upload"),"offset":0,"last":true,"data":data["data"]}),
                    ),
                    "write" => next(
                        "read",
                        json!({"path":fixture.join("scratch/upload"),"offset":0}),
                    ),
                    "read" => next(
                        "local_write",
                        json!({"path":"output","offset":0,"last":true,"data":data["data"]}),
                    ),
                    "local_write" => next(
                        "forward_start",
                        json!({"id":"test","host":host,"port":echo,"localPort":0}),
                    ),
                    "forward_start" => {
                        use std::io::{Read, Write};
                        let bound = u16::try_from(data["localPort"].as_u64().unwrap()).unwrap();
                        let mut socket = std::net::TcpStream::connect((host, bound)).unwrap();
                        socket
                            .set_read_timeout(Some(Duration::from_secs(4)))
                            .unwrap();
                        socket.write_all(b"ok").unwrap();
                        let mut response = [0; 2];
                        socket.read_exact(&mut response).unwrap();
                        assert_eq!(&response, b"ok");
                        next("logout", json!({}));
                    }
                    "logout" => return true,
                    _ => panic!("unexpected response"),
                }
            }
            _ => panic!("unexpected event"),
        }
        false
    });
    assert_eq!(
        fs::read(project.join("output")).unwrap(),
        b"pioneer\x00\xff"
    );
    manager.remove("jde.pioneer", false).unwrap();
}
