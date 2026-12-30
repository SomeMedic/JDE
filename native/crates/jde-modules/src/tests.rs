use super::*;
use serde_json::json;
use tempfile::tempdir;

fn manager(path: &Path) -> Manager {
    Manager::new(path.join("modules"), "0.1.0-beta.3".into())
}

#[test]
fn lease_releases_its_lock_even_when_a_process_inherits_the_descriptor() {
    let tmp = tempdir().unwrap();
    let manager = manager(tmp.path());
    let guard = manager.lease("sample", false).unwrap();
    // A duplicated descriptor shares the same open file description as a child
    // between fork and exec. Keep it alive past the owning lease.
    let inherited = guard.0.try_clone().unwrap();
    assert_eq!(manager.lease("sample", false).unwrap_err(), "module_busy");
    drop(guard);
    assert!(manager.lease("sample", false).is_ok());
    drop(inherited);
}

#[test]
fn leases_exclude_the_same_module_across_windows_and_deliver_stop() {
    let tmp = tempdir().unwrap();
    let first = manager(tmp.path());
    let other = first.clone();
    assert!(other.lease("../x", false).is_err());
    let guard = first.lease("sample", false).unwrap();
    assert_eq!(other.lease("sample", false).unwrap_err(), "module_busy");
    assert!(other.lease("other", false).is_ok());
    let wait = std::thread::spawn(move || other.lease("sample", true));
    let before = Instant::now();
    while !first.stop_file("sample").exists() {
        assert!(before.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(guard);
    drop(wait.join().unwrap().unwrap());
    assert!(!first.stop_file("sample").exists());
    assert!(first.lease("sample", false).is_ok());
}

#[test]
fn offline_host_and_package_upgrades_in_either_order_preserve_the_active_slot() {
    let tmp = tempdir().unwrap();
    let key = package::generate_key().unwrap();
    let public = package::public_key(&key).unwrap();
    let cancel = AtomicBool::new(false);
    for (n, slug) in [
        "orbit", "relay", "strata", "nexus", "pioneer", "buran", "mission", "horizon", "cassini",
    ]
    .into_iter()
    .enumerate()
    {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../../modules/{slug}/module.json"));
        let mut current: Manifest = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        current.arch = std::env::consts::ARCH.into();
        current.os = std::env::consts::OS.into();
        let mut old = current.clone();
        old.jde = ">=0.1.0, <0.2.0".into();
        old.version = if slug == "orbit" { "0.4.1" } else { "0.1.0" }.into();
        let previous = package::pack(&old, b"old", &key).unwrap();
        let update = package::pack(&current, b"new", &key).unwrap();
        for host_first in [false, true] {
            let root = tmp
                .path()
                .join(if host_first { "host" } else { "packages" });
            let stable = Manager::new(root.clone(), "0.1.10".into());
            let next = Manager::new(root.clone(), "0.2.0".into());
            stable
                .store
                .install(&previous, &public, &old.permissions, &cancel)
                .unwrap();
            let id = &current.id;
            if host_first {
                assert!(next.store.executable(id).is_err());
                assert_eq!(next.installed().unwrap().len(), n + 1);
                assert!(next.catalog(&cancel).unwrap().is_empty());
                assert!(stable.store.executable(id).is_ok());
            }
            let updater = if host_first { &next } else { &stable };
            updater
                .store
                .install(&update, &public, &current.permissions, &cancel)
                .unwrap();
            assert!(next.store.executable(id).is_ok());
            assert!(next.rollback(id, &old.permissions).is_err());
            assert_eq!(next.store.executable(id).unwrap().0.manifest, current);
            assert!(stable.rollback(id, &old.permissions).is_ok());
            assert_eq!(stable.store.executable(id).unwrap().0.manifest, old);
            stable
                .store
                .install(&update, &public, &current.permissions, &cancel)
                .unwrap();
            // Restart with a mixture of old and new packages during transition.
            assert_eq!(
                Manager::new(root, "0.2.0".into())
                    .store
                    .executable(id)
                    .unwrap()
                    .0
                    .manifest,
                current
            );
        }
    }
}

#[test]
fn settings_are_typed_isolated_resettable_and_survive_compatible_rollback() {
    let tmp = tempdir().unwrap();
    let manager = manager(tmp.path());
    let name = json!({"en":"Timer","ru":"Таймер"});
    let mut manifest: Manifest = serde_json::from_value(json!({
        "id":"sample","version":"1.0.0","protocol":1,
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "name":name,"description":name,
        "commands":[{"id":"run","title":name}],
        "settings":[{"id":"time","title":name,"default":5}]
    }))
    .unwrap();
    let secret = package::generate_key().unwrap();
    let key = package::public_key(&secret).unwrap();
    let install = |m: &Manifest| {
        manager
            .store
            .install(
                &package::pack(m, b"test", &secret).unwrap(),
                &key,
                &[],
                &AtomicBool::new(false),
            )
            .unwrap()
    };
    install(&manifest);
    assert!(manager.set_setting("sample", "other", json!(6)).is_err());
    assert!(manager.set_setting("sample", "time", json!("30")).is_err());
    manager.set_setting("sample", "time", json!(30)).unwrap();
    assert_eq!(manager.settings("sample").unwrap(), json!({"time":30}));
    manifest.version = "1.1.0".into();
    manifest.settings[0].default = json!(true);
    install(&manifest);
    assert_eq!(manager.settings("sample").unwrap(), json!({"time":true}));
    manager.rollback("sample", &[]).unwrap();
    assert_eq!(manager.settings("sample").unwrap(), json!({"time":30}));
    manager.set_setting("sample", "time", Value::Null).unwrap();
    assert_eq!(manager.settings("sample").unwrap(), json!({"time":5}));
}

#[test]
#[cfg(target_os = "macos")]
fn delegation_cannot_multiply_grants_or_borrow_credentials() {
    use Permission::*;
    assert!(runtime::may_delegate(
        &[InvokeModule, ReadProject],
        &[ReadProject]
    ));
    assert!(!runtime::may_delegate(&[], &[]));
    assert!(!runtime::may_delegate(&[InvokeModule], &[Network]));
    for p in [
        RunProcess,
        Connections,
        Outbound,
        Interactive,
        LoopbackListener,
        LocalFiles,
        Secrets,
    ] {
        assert!(!runtime::may_delegate(&[InvokeModule, p], &[p]));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn pre_cancel_stops_before_loading_any_code() {
    let tmp = tempdir().unwrap();
    let manager = manager(tmp.path());
    let mut events = |_: Event| panic!("unexpected progress");
    let mut session = runtime::Session::new(&manager, None, false, false, &mut events);
    assert_eq!(
        session
            .run("x", "run", Value::Null, &AtomicBool::new(true))
            .unwrap_err(),
        "cancelled"
    );
    assert!(!manager.root.exists());
}

#[test]
#[cfg(target_os = "macos")]
fn local_files_and_secrets_require_trust_before_starting_any_process() {
    let tmp = tempdir().unwrap();
    let manager = manager(tmp.path());
    let secret = package::generate_key().unwrap();
    let publisher = package::public_key(&secret).unwrap();
    for (index, permission) in [Permission::LocalFiles, Permission::Secrets]
        .into_iter()
        .enumerate()
    {
        let id = format!("sample{index}");
        let manifest: Manifest = serde_json::from_value(json!({
            "id":id,"version":"1.0.0","protocol":1,
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "name":{"en":"Test","ru":"Тест"},"description":{"en":"Test","ru":"Тест"},
            "permissions":[permission],"commands":[{"id":"run","title":{"en":"Run","ru":"Запуск"}}]
        }))
        .unwrap();
        manager
            .store
            .install(
                &package::pack(&manifest, b"this must never execute", &secret).unwrap(),
                &publisher,
                &[permission],
                &AtomicBool::new(false),
            )
            .unwrap();
        for (project, trusted) in [(Some(tmp.path()), false), (None, true)] {
            assert_eq!(
                manager
                    .invoke(
                        &id,
                        "run",
                        Value::Null,
                        project,
                        trusted,
                        false,
                        &AtomicBool::new(false),
                        &mut |_| panic!("untrusted module started")
                    )
                    .unwrap_err(),
                "untrusted_project"
            );
        }
    }
}
