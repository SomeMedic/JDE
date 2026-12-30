//! Short path shared by CI and direct releases. Only the macOS test executes
//! binaries. The publisher checks the final signed files without executing them.
use jde_modules::{Manifest, catalog};
use semver::{Version, VersionReq};
use serde_json::Value;
use std::{fs, path::PathBuf, sync::atomic::AtomicBool};

const MODULES: [&str; 9] = [
    "orbit", "relay", "strata", "nexus", "pioneer", "buran", "mission", "horizon", "cassini",
];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn dist() -> PathBuf {
    PathBuf::from(std::env::var_os("JDE_MODULE_DIST").expect("Set JDE_MODULE_DIST"))
        .canonicalize()
        .unwrap()
}

fn manifest(module: &str) -> Manifest {
    let path = repo().join(format!("modules/{module}/module.json"));
    let m: Manifest = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    m.validate().unwrap();
    assert_eq!(m.id, format!("jde.{module}"));
    assert_eq!(m.name.en, m.name.ru);
    assert!(m.commands.iter().any(|cmd| cmd.id == "open"));
    assert_eq!(m.os, "macos");
    assert_eq!(m.arch, "aarch64");
    assert!(
        VersionReq::parse(&m.jde)
            .unwrap()
            .matches(&Version::parse(env!("CARGO_PKG_VERSION")).unwrap())
    );
    m
}

#[test]
fn all_module_manifests_have_distinct_release_names() {
    let names = MODULES.map(|module| manifest(module).name.en);
    let unique: std::collections::BTreeSet<_> = names.iter().collect();
    assert_eq!(unique.len(), MODULES.len());
}

#[test]
#[ignore = "requires the signed release directory and the public key pinned in the DMG"]
fn published_catalog() {
    let dist = dist();
    let key = fs::read_to_string(dist.join("orbit.pub")).unwrap();
    let cancel = AtomicBool::new(false);
    // Use the unfiltered catalog on the Linux publisher. Manager::catalog
    // deliberately hides entries targeting another architecture.
    for module in MODULES {
        let m = manifest(module);
        let asset = format!("JDE-{}.jdemod", m.name.en);
        let index = dist.join(format!("{asset}.json"));
        let temp = tempfile::tempdir().unwrap();
        catalog::add_catalog(temp.path(), index.to_str().unwrap(), &key).unwrap();
        let entries = catalog::list(temp.path(), &cancel).unwrap();
        assert_eq!(entries.len(), 1, "{asset}");
        let entry = &entries[0];
        assert_eq!(entry.manifest, m);
        assert_eq!(entry.public_key, key);
        let signed: Value = serde_json::from_slice(&fs::read(index).unwrap()).unwrap();
        let payload: Value =
            serde_json::from_str(signed["entries"][0]["payload"].as_str().unwrap()).unwrap();
        assert_eq!(payload["file"], asset);
        // Verify the exact file referenced by the signed catalog, including
        // the size and SHA-256 digest, with the production catalog reader.
        catalog::fetch(entry, &cancel).unwrap();
        println!("{} {} · {asset} verified", m.id, m.version);
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod macos {
    use super::*;
    use jde_modules::{Event, Manager, package};
    use serde_json::json;
    use std::{
        path::Path,
        process::Command,
        sync::{Arc, atomic::Ordering, mpsc},
        time::Duration,
    };

    fn tab(manager: &Manager, project: &Path, m: &Manifest, locale: &str) {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (done, wait) = mpsc::channel::<()>();
        let watchdog = std::thread::spawn(move || {
            if wait.recv_timeout(Duration::from_secs(30)).is_err() {
                flag.store(true, Ordering::Release);
            }
        });
        let scratch = tempfile::tempdir().unwrap();
        let mut view = None;
        let mut handed_off = false;
        let result = manager.invoke(
            &m.id,
            "open",
            json!({}),
            Some(project),
            true,
            locale == "ru",
            &cancel,
            &mut |event| match event {
                Event::OpenView {
                    module,
                    title,
                    html,
                    input,
                    reply,
                } => {
                    assert_eq!(module, m.id);
                    assert_eq!(title, m.name.en);
                    assert!(view.is_none());
                    let size = html.len();
                    let limit = 800 * 1024;
                    assert!((1..=limit).contains(&size));
                    println!(
                        "{title} {locale}: {size}/{limit} bytes, {} free",
                        limit - size
                    );
                    if module == "jde.pioneer" {
                        println!(
                            "Pioneer change vs audited 730286 bytes: {:+}",
                            size as i64 - 730_286
                        );
                        assert!(size <= 640 * 1024, "Reserve 20% for the terminal");
                    }
                    assert!(html.contains("<!--CSP-->") && html.contains("nonce=\"JDE_NONCE\""));
                    fs::write(scratch.path().join("view.html"), html).unwrap();
                    input.send(json!({"action":"ready"})).unwrap();
                    view = Some(input);
                    reply.send(Ok(())).unwrap();
                }
                Event::PostMessage { message, reply } => {
                    reply.send(Ok(())).unwrap();
                    if !matches!(message["kind"].as_str(), Some("state" | "init")) {
                        return;
                    }
                    assert_eq!(message["locale"], locale);
                    fs::write(
                        scratch.path().join("state.json"),
                        serde_json::to_vec(&message).unwrap(),
                    )
                    .unwrap();
                    let status = Command::new("node")
                        .arg(repo().join("port/tools/jde-modules/handoff.cjs"))
                        .args([m.id.as_str(), locale])
                        .current_dir(scratch.path())
                        .status()
                        .unwrap();
                    assert!(status.success(), "{} {locale}: panel handoff failed", m.id);
                    handed_off = true;
                    cancel.store(true, Ordering::Release);
                }
                _ => panic!("unexpected prompt or progress"),
            },
        );
        let _ = done.send(());
        watchdog.join().unwrap();
        assert!(
            handed_off,
            "{} {locale}: ended before handoff: {result:?}",
            m.id
        );
        assert!(view.unwrap().send(json!({"action":"ready"})).is_err());
    }

    #[test]
    #[ignore = "requires nine real arm64 binaries, Node and headless Chrome"]
    fn signed_panel_handoffs() {
        let dist = dist();
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("Project");
        fs::create_dir(&project).unwrap();
        let manager = Manager::new(
            temp.path().join("profile"),
            env!("CARGO_PKG_VERSION").into(),
        );
        let cancel = AtomicBool::new(false);
        let secret = package::generate_key().unwrap();
        let public = package::public_key(&secret).unwrap();
        assert!(manager.installed().unwrap().is_empty());
        for module in MODULES {
            let m = manifest(module);
            let exe = fs::read(dist.join(format!("jde-{module}"))).unwrap();
            let asset = format!("JDE-{}.jdemod", m.name.en);
            let index = temp.path().join(format!("{asset}.json"));
            let source = index.to_str().unwrap();
            manager.add_catalog(source, &public).unwrap();
            // Same SHA and binary on both sides. Only the first manifest's
            // version is synthetic. No download of an older public release.
            let mut older = m.clone();
            older.version = if module == "orbit" { "0.4.0" } else { "0.1.0" }.into();
            for candidate in [&older, &m] {
                let bytes = package::pack(candidate, &exe, &secret).unwrap();
                fs::write(
                    &index,
                    catalog::sign_entry(candidate, &bytes, &asset, &secret).unwrap(),
                )
                .unwrap();
                fs::write(temp.path().join(&asset), bytes).unwrap();
                let entries = manager
                    .pinned_local_catalog(source, &public, &cancel)
                    .unwrap();
                assert_eq!(entries.len(), 1);
                assert_eq!(&entries[0].manifest, candidate);
                let installed = manager
                    .install(&entries[0], &candidate.permissions, &cancel)
                    .unwrap();
                assert_eq!(&installed.manifest, candidate);
                assert_eq!(
                    installed.previous.as_ref(),
                    (candidate == &m).then_some(&older)
                );
                assert!(installed.enabled);
            }
            for locale in ["en", "ru"] {
                tab(&manager, &project, &m, locale);
            }
        }
        assert_eq!(manager.installed().unwrap().len(), MODULES.len());
    }
}
