//! A real OpenSSH session. Run only through tests/isolated.py on macOS.
#![cfg(unix)]

#[path = "../src/files.rs"]
mod files;
#[path = "../src/transport.rs"]
mod transport;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use files::Files;
use serde_json::{Value, json};
use std::{env, fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::{sleep, timeout},
};
use transport::Live;

const LOCAL: &str = "127.0.0.1";

#[tokio::test]
#[ignore = "requires a disposable sshd from tests/isolated.py"]
async fn live_pioneer() {
    timeout(Duration::from_secs(75), exercise())
        .await
        .expect("disposable SSH scenario timed out");
}

async fn exercise() {
    let dir = env::var("PIONEER_FIXTURE").expect("run through tests/isolated.py");
    let root = Path::new(&dir);
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("jde-pioneer-")
    );
    let port: u16 = env::var("PIONEER_FIXTURE_PORT").unwrap().parse().unwrap();
    let user = env::var("PIONEER_FIXTURE_USER").unwrap();
    let pin = env::var("PIONEER_FIXTURE_PIN").unwrap();
    let key = fs::read_to_string(root.join("client")).unwrap();

    assert_eq!(transport::probe(LOCAL, port).await.unwrap(), pin);
    let changed = format!(
        "SHA256:{}",
        STANDARD.encode([0_u8; 32]).trim_end_matches('=')
    );
    assert_eq!(
        transport::login(LOCAL, port, &user, &changed, "", &key)
            .await
            .err()
            .as_deref(),
        Some("ssh_host_key_changed")
    );

    // Only the first connection goes through a disposable relay. Dropping it
    // simulates a transport failure without touching a system service.
    let proxy = TcpListener::bind((LOCAL, 0)).await.unwrap();
    let proxy_port = proxy.local_addr().unwrap().port();
    let relay = tokio::spawn(async move {
        let (mut incoming, _) = proxy.accept().await.unwrap();
        let mut outgoing = TcpStream::connect((LOCAL, port)).await.unwrap();
        let _ = tokio::io::copy_bidirectional(&mut incoming, &mut outgoing).await;
    });
    let client = transport::login(LOCAL, proxy_port, &user, &pin, "", &key)
        .await
        .expect("authenticate with the disposable client key");
    let (tx, mut events) = mpsc::channel(32);
    let mut session = Live::new(client.clone(), tx);
    let stats = transport::Samples::default().sample(&client).await.unwrap();
    assert!(stats["os"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(stats["latency"].is_number());
    let mut files = Files::new(client.clone());
    let project = files.run("list", &json!({"path":""})).await.unwrap();
    let scratch = root.join("scratch");
    assert_eq!(project["path"], scratch.to_str().unwrap());
    files
        .run(
            "write",
            &json!({
                "path": scratch.join("sample.c"), "offset": 0, "last": true,
                "data": STANDARD.encode(b"int sum(void) { return 19 + 23; }\n")
            }),
        )
        .await
        .unwrap();
    shell(&mut session, &mut events).await;
    assert!(fs::metadata(scratch.join("sample.o")).unwrap().len() > 0);
    tunnel(&mut session).await;
    transfers(&mut files, &root.join("scratch")).await;
    files.close().await;
    relay.abort();
    let _ = relay.await;
    while !client.is_closed() {
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        session.run("forwards", &json!({})).await.unwrap_err(),
        "ssh_disconnected"
    );
    drop(session);
    let second = transport::login(LOCAL, port, &user, &pin, "", &key)
        .await
        .unwrap();
    let mut reconnected = Files::new(second);
    let home = reconnected.run("list", &json!({"path":""})).await.unwrap();
    assert_eq!(home["path"], root.join("scratch").to_str().unwrap());
    reconnected.close().await;
}

async fn shell(session: &mut Live, events: &mut mpsc::Receiver<Value>) {
    session
        .run("shell_open", &json!({"id":"pty","cols":80,"rows":24}))
        .await
        .unwrap();
    session
        .run("shell_resize", &json!({"id":"pty","cols":114,"rows":37}))
        .await
        .unwrap();
    // Verify both a real PTY size change and computed output, not just echoed input.
    let data = STANDARD
        .encode(b"stty size; make -s sample.o && printf 'pioneer=%s\\n' $((19+23)); exit\r");
    session
        .run("shell_input", &json!({"id":"pty","data":data}))
        .await
        .unwrap();
    let mut buffer = Vec::new();
    loop {
        let event = events.recv().await.expect("shell event channel closed");
        assert_eq!(event["id"], "pty");
        if event["kind"] == "exit" {
            break;
        }
        assert_eq!(event["kind"], "output");
        buffer.extend(STANDARD.decode(event["data"].as_str().unwrap()).unwrap());
        assert!(buffer.len() < 65536);
    }
    let text = String::from_utf8_lossy(&buffer);
    assert!(text.contains("37 114"), "terminal size did not propagate");
    assert!(
        text.contains("pioneer=42"),
        "remote shell did not evaluate input"
    );
    session
        .run("shell_close", &json!({"id":"pty"}))
        .await
        .unwrap();
}

async fn tunnel(session: &mut Live) {
    let target: u16 = env::var("PIONEER_ECHO_PORT").unwrap().parse().unwrap();
    let forward = session
        .run(
            "forward_start",
            &json!({
                "id":"echo", "host":LOCAL, "port":target, "localPort":0
            }),
        )
        .await
        .unwrap();
    let port = u16::try_from(forward["localPort"].as_u64().unwrap()).unwrap();
    assert_ne!(port, 0);
    assert_eq!(
        session.run("forwards", &json!({})).await.unwrap(),
        json!([forward])
    );
    let mut socket = TcpStream::connect((LOCAL, port)).await.unwrap();
    let mut received = [0_u8; 8];
    socket.write_all(b"Pioneer!").await.unwrap();
    socket.read_exact(&mut received).await.unwrap();
    assert_eq!(&received, b"Pioneer!");
    drop(socket);
    session
        .run("forward_stop", &json!({"id":"echo"}))
        .await
        .unwrap();
    assert!(TcpStream::connect((LOCAL, port)).await.is_err());
}

async fn transfers(files: &mut Files, home: &Path) {
    let project = home.join("Project 01");
    files.run("mkdir", &json!({"path":project})).await.unwrap();
    let tree = files.run("list", &json!({"path":home})).await.unwrap();
    assert!(
        tree["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["name"] == "Project 01" && e["dir"] == true)
    );
    let path = project.join("transfer.bin");
    let bytes = vec![0xa5_u8; 65536];
    let start = json!({"path":path,"offset":0,"data":STANDARD.encode(&bytes),"last":false});
    files.run("write", &start).await.unwrap();
    assert!(!path.exists());
    files.run("cancel", &json!({"path":path})).await.unwrap();
    assert_eq!(fs::read_dir(&project).unwrap().count(), 0);
    files.run("write", &start).await.unwrap();
    files
        .run(
            "write",
            &json!({"path":path,"offset":bytes.len(),"data":"AP8=","last":true}),
        )
        .await
        .unwrap();
    let mut expected = bytes;
    expected.extend([0, 255]);
    let mut received = Vec::new();
    loop {
        let chunk = files
            .run("read", &json!({"path":path,"offset":received.len()}))
            .await
            .unwrap();
        let data = STANDARD.decode(chunk["data"].as_str().unwrap()).unwrap();
        assert!(!data.is_empty() && data.len() <= 65536);
        received.extend(data);
        assert!(received.len() <= expected.len());
        if chunk["eof"] == true {
            break;
        }
    }
    assert_eq!(received, expected);
    let blank = json!({"path":path,"offset":0,"data":"","last":true});
    assert_eq!(files.run("write", &blank).await.unwrap_err(), "conflict");
    assert_eq!(fs::read(&path).unwrap(), expected);
    files.run("remove", &json!({"path":path})).await.unwrap();
    files.run("write", &blank).await.unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);

    let script = project.join("build.sh");
    files
        .run("rename", &json!({"path":path,"to":script}))
        .await
        .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o750)).unwrap();
    let original = files
        .run("editor_open", &json!({"path":script}))
        .await
        .unwrap();
    let saved = files
        .run(
            "editor_save",
            &json!({
                "path":script,"digest":original["digest"],"text":"echo ok\n"
            }),
        )
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo ok\n");
    assert_eq!(
        fs::metadata(&script).unwrap().permissions().mode() & 0o777,
        0o750
    );
    fs::write(&script, "echo outside\n").unwrap();
    let pending = json!({"path":script,"digest":saved["digest"],"text":"echo stale\n"});
    assert_eq!(
        files.run("editor_save", &pending).await.unwrap_err(),
        "conflict"
    );
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo outside\n");
    files.run("remove", &json!({"path":script})).await.unwrap();
    files.run("remove", &json!({"path":project})).await.unwrap();
}
