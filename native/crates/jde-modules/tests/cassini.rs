//! Signed, permission-reviewed Cassini through the real macOS process sandbox.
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
    let exe = fs::read(std::env::var_os("JDE_CASSINI_BIN").expect("JDE_CASSINI_BIN")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../../modules/cassini/module.json")).unwrap();
    let secret = package::generate_key().unwrap();
    let public = package::public_key(&secret).unwrap();
    let bytes = package::pack(&manifest, &exe, &secret).unwrap();
    let source = root.join("JDE-Cassini.jdemod.json");
    fs::write(
        &source,
        catalog::sign_entry(&manifest, &bytes, "JDE-Cassini.jdemod", &secret).unwrap(),
    )
    .unwrap();
    fs::write(root.join("JDE-Cassini.jdemod"), bytes).unwrap();
    let manager = Manager::new(root.join("profile"), env!("CARGO_PKG_VERSION").into());
    let cancel = AtomicBool::new(false);
    manager
        .add_catalog(source.to_str().unwrap(), &public)
        .unwrap();
    let entry = manager.catalog(&cancel).unwrap().remove(0);
    assert_eq!(
        manifest.permissions,
        [Permission::Interactive, Permission::ReadDocuments]
    );
    let incomplete = manifest
        .permissions
        .iter()
        .copied()
        .filter(|grant| *grant != Permission::ReadDocuments)
        .collect::<Vec<_>>();
    assert!(manager.install(&entry, &incomplete, &cancel).is_err());
    assert!(manager.installed().unwrap().is_empty());
    manager
        .install(&entry, &manifest.permissions, &cancel)
        .unwrap();
    assert_eq!(
        manager
            .invoke(
                "jde.cassini",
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
        .send(json!({"action":"cassini","id":id,"revision":revision,"operation":operation,"args":args}))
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
        "jde.cassini",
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
                assert_eq!(title, "Cassini");
                assert!(html.contains("nonce=\"JDE_NONCE\"") && html.contains("<!--CSP-->"));
                assert!(html.contains("Cassini · Folio"));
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
#[ignore = "requires JDE_CASSINI_BIN and macOS sandbox-exec"]
fn cassini_signed_interactive_roundtrip() {
    let root = tempfile::tempdir().unwrap();
    let manager = install(root.path());
    let project = root.path().join("Atlas");
    let other = root.path().join("other/Atlas");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&other).unwrap();
    let source = sample_pdf();
    fs::write(project.join("Обзор.pdf"), &source).unwrap();
    fs::write(project.join("broken.doc"), b"not a document").unwrap();
    fs::write(project.join("private.rs"), b"should never be returned").unwrap();
    let path = json!({"path":"Обзор.pdf"});
    let position = json!({"page":1,"offset":0.25,"fit":"width","zoom":125,"mode":"atlas","section":"search","bookmarks":[1],"query":"Cassini","hit":0});
    tab(&manager, &project, true, |input, msg| {
        match msg["id"].as_str().unwrap_or_default() {
            "" => {
                assert_eq!(msg["locale"], "ru");
                assert_eq!(msg["recent"], json!([]));
                request(input, "list", 0, "list", json!({"path":""}));
            }
            "list" => {
                assert_eq!(msg["result"].as_array().unwrap().len(), 2);
                assert!(!msg.to_string().contains("private.rs"));
                request(input, "bad", 0, "open", json!({"path":"broken.doc"}));
            }
            "bad" => {
                assert!(msg["error"].is_string());
                request(input, "open", 0, "open", path.clone());
            }
            "open" => {
                assert_eq!(msg["result"]["pages"], 1, "{msg}");
                request(
                    input,
                    "page",
                    0,
                    "render",
                    json!({"path":"Обзор.pdf","page":1,"width":640}),
                );
            }
            "page" => {
                assert!(
                    msg["result"]["src"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("data:image/jpeg;base64,"))
                );
                assert!(!msg["result"]["spans"].as_array().unwrap().is_empty());
                request(
                    input,
                    "text",
                    0,
                    "text",
                    json!({"path":"Обзор.pdf","page":1}),
                );
            }
            "text" => {
                assert!(msg["result"].as_str().unwrap().contains("Cassini"));
                request(
                    input,
                    "write",
                    0,
                    "save",
                    json!({"path":"Обзор.pdf","position":position}),
                );
            }
            "write" => {
                assert_eq!(msg["result"]["revision"], 1, "{msg}");
                request(
                    input,
                    "stale",
                    0,
                    "save",
                    json!({"path":"Обзор.pdf","position":position}),
                );
            }
            "stale" => {
                assert_eq!(msg["error"], "conflict");
                return true;
            }
            _ => panic!("unexpected response"),
        }
        false
    });
    tab(&manager, &project, false, |input, msg| {
        if msg["kind"] == "state" {
            assert_eq!(msg["locale"], "en");
            assert_eq!(msg["recent"][0]["path"], path["path"]);
            request(input, "restore", 1, "open", path.clone());
            false
        } else {
            assert_eq!(msg["result"]["position"], position);
            true
        }
    });
    assert_eq!(fs::read(project.join("Обзор.pdf")).unwrap(), source);
    tab(&manager, &other, false, |_, msg| {
        assert_eq!(msg["recent"], json!([]));
        true
    });
}

fn sample_pdf() -> Vec<u8> {
    use std::fmt::Write;
    let contents = "BT /F1 18 Tf 30 100 Td (Cassini) Tj ET";
    let objects=[
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".into(),
        format!("<< /Length {} >>\nstream\n{contents}\nendstream",contents.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into()
    ];
    let mut file = String::from("%PDF-1.4\n");
    let mut xref = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (i, body) in objects.iter().enumerate() {
        writeln!(xref, "{:010} 00000 n ", file.len()).unwrap();
        writeln!(file, "{} 0 obj\n{body}\nendobj", i + 1).unwrap();
    }
    let start = file.len();
    writeln!(
        file,
        "{xref}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    file.into_bytes()
}
