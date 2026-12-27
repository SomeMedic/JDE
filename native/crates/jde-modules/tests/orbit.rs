//! Exercise the separately compiled product through the same signature, approval,
//! installation, process and webview event boundaries as an interactive invocation.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use jde_modules::{Event, Manager, Manifest, Permission, ViewInput, broker, catalog, package};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::net::UnixListener,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// A live module waits for the tab to close. Time out instead of hanging CI if a
/// bridge regression loses an input or a reply.
fn with_tab(
    manager: &Manager,
    dir: &Path,
    ru: bool,
    mut handle: impl FnMut(&ViewInput, &Value) -> bool,
) {
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || {
        if wait.recv_timeout(Duration::from_secs(20)).is_err() {
            flag.store(true, Ordering::Release);
        }
    });
    let mut channel = None;
    let mut received = false;
    let mut events = |event| match event {
        Event::OpenView {
            html,
            title,
            input,
            reply,
            ..
        } => {
            assert_eq!(title, "Voyager");
            assert!(
                html.contains("<!--CSP-->")
                    && html.contains("nonce=\"JDE_NONCE\"")
                    && html.contains("acquireVsCodeApi")
            );
            input.send(json!({"action":"ready"})).unwrap();
            channel = Some(input);
            reply.send(Ok(())).unwrap();
        }
        Event::PostMessage { message, reply } => {
            received |= handle(channel.as_ref().unwrap(), &message);
            reply.send(Ok(())).unwrap();
            if received {
                cancel.store(true, Ordering::Release);
            }
        }
        _ => panic!("unexpected prompt"),
    };
    let result = manager.invoke(
        "jde.orbit",
        "open",
        json!({"profile":"Test"}),
        Some(dir),
        true,
        ru,
        &cancel,
        &mut events,
    );
    let _ = done.send(());
    watchdog.join().unwrap();
    assert!(
        received,
        "Voyager stopped before receiving response: {result:?}"
    );
    assert!(channel.unwrap().send(json!({"action":"ready"})).is_err());
}

fn serve_http(mut client: impl Read + Write) {
    let mut buf = [0; 8192];
    let len = client.read(&mut buf).unwrap();
    let text = String::from_utf8_lossy(&buf[..len]);
    assert!(text.starts_with("GET /orbit?probe=1 HTTP/1.1"));
    client.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}").unwrap();
}

fn get(url: String, options: Value) -> Value {
    json!({"action":"run","id":"roundtrip","request":{
        "method":"GET","protocol":"http","url":url,"headers":{},
        "timeoutMs":3000,"body":"","options":options
    }})
}

#[test]
#[ignore = "JDE_ORBIT_BIN must point at the separately built Voyager executable"]
fn orbit_signed_interactive_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let exe = fs::read(std::env::var_os("JDE_ORBIT_BIN").unwrap()).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/orbit/module.json")).unwrap();
    let mut random = [0; 32];
    getrandom::fill(&mut random).unwrap();
    let key = random.map(|b| format!("{b:02x}")).join("");
    let public = package::public_key(&key).unwrap();
    let package = package::pack(&manifest, &exe, &key).unwrap();
    let catalog = catalog::sign_entry(&manifest, &package, "JDE-Voyager.jdemod", &key).unwrap();
    let source = dir.join("JDE-Voyager.jdemod.json");
    fs::write(&source, catalog).unwrap();
    fs::write(dir.join("JDE-Voyager.jdemod"), package).unwrap();
    let manager = Manager::new(dir.join("profile"), env!("CARGO_PKG_VERSION").into());
    let cancel = AtomicBool::new(false);
    manager
        .add_catalog(source.to_str().unwrap(), &public)
        .unwrap();
    let entry = manager.catalog(&cancel).unwrap().remove(0);
    assert!(manager.installed().unwrap().is_empty());
    assert!(
        manager
            .install(&entry, &[Permission::Network], &cancel)
            .is_err()
    );
    manager
        .install(&entry, &manifest.permissions, &cancel)
        .unwrap();
    let id = manifest.id.as_str();
    assert_eq!(
        manager
            .invoke(
                id,
                "open",
                json!({}),
                Some(dir),
                false,
                false,
                &cancel,
                &mut |_| panic!("untrusted panel")
            )
            .unwrap_err(),
        "untrusted_project"
    );

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        for _ in 0..400 {
            if let Ok((client, _)) = listener.accept() {
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                serve_http(client);
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    });
    // Exercise a collection above Voyager's original limit through the real profile broker.
    let state =
        json!({"collections":[{"name":"Local","description":"x".repeat(460*1024)}],"version":1});
    with_tab(&manager, dir, true, |input, message| {
        match message["kind"].as_str().unwrap() {
            "init" => {
                assert_eq!(message["locale"], "ru");
                assert!(message["state"].is_null());
                input
                    .send(json!({"action":"persist","state":state}))
                    .unwrap();
                input
                    .send(get(format!("http://{addr}/orbit?probe=1"), json!({})))
                    .unwrap();
            }
            "error" => panic!("{message}"),
            "result" => {
                assert_eq!(message["status"], 200, "{message}");
                assert!(message["body"].as_str().unwrap().contains("true"));
                return true;
            }
            _ => {}
        }
        false
    });
    assert!(server.join().unwrap());

    with_tab(&manager, dir, false, |input, message| {
        match message["kind"].as_str().unwrap() {
            "init" => {
                assert_eq!(message["locale"], "en");
                assert_eq!(message["state"], state);
                input
                    .send(json!({"action":"run","id":"hook","request":{
                        "protocol":"webhook","url":"http://127.0.0.1:0/hook","method":"POST",
                        "headers":{},"options":{"maxMessages":1},"body":"","timeoutMs":5000
                    }}))
                    .unwrap();
            }
            "connected" => {
                let addr = message["url"]
                    .as_str()
                    .unwrap()
                    .strip_prefix("http://")
                    .unwrap()
                    .strip_suffix("/hook")
                    .unwrap();
                assert!(addr.starts_with("127.0.0.1:"));
                let mut client = TcpStream::connect(addr).unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                write!(client,"POST /hook HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 5\r\n\r\nprobe").unwrap();
                let mut reply = [0; 128];
                let len = client.read(&mut reply).unwrap();
                assert!(reply[..len].starts_with(b"HTTP/1.1 2"));
            }
            "message" => {
                assert!(message.to_string().contains("probe"), "{message}");
                return true;
            }
            "error" | "result" => panic!("missing webhook: {message}"),
            _ => {}
        }
        false
    });

    let short = tempfile::tempdir_in("/private/tmp").unwrap();
    let socket = short.path().join("orbit.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        for _ in 0..400 {
            if let Ok((client, _)) = listener.accept() {
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                serve_http(client);
                return listener;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("no Unix socket request")
    });
    let unix_request = get(
        "http://localhost/orbit?probe=1".into(),
        json!({"unixSocket":socket}),
    );
    for allowed in [true, false] {
        if allowed {
            broker::allow_socket(manager.profile_root(), id, &socket).unwrap();
        } else {
            broker::revoke_socket(manager.profile_root(), id).unwrap();
        }
        with_tab(&manager, dir, false, |input, message| {
            match message["kind"].as_str().unwrap() {
                "init" => input.send(unix_request.clone()).unwrap(),
                "error" | "result" => {
                    if allowed {
                        assert_eq!(message["status"], 200, "{message}");
                    } else {
                        assert_eq!(message["kind"], "error", "{message}");
                    }
                    return true;
                }
                _ => {}
            }
            false
        });
    }
    assert!(server.join().unwrap().accept().is_err());
    manager.set_enabled(id, false).unwrap();
    assert!(
        manager
            .invoke(
                id,
                "open",
                json!({}),
                Some(dir),
                true,
                false,
                &cancel,
                &mut |_| panic!("disabled")
            )
            .is_err()
    );
    manager.remove(id, false).unwrap();
    assert!(manager.installed().unwrap().is_empty());
}
