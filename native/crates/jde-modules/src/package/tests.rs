use super::*;
use jde_module_sdk::{Permission, json};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tempfile::tempdir;

const ID: &str = "demo.clock";
const JDE: &str = "0.1.0-beta.3";
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn manifest(version: &str) -> Manifest {
    let title = json!({"en":"Clock","ru":"Часы"});
    serde_json::from_value(json!({
        "id": ID, "version": version, "protocol": PROTOCOL,
        "os":std::env::consts::OS, "arch":std::env::consts::ARCH,
        "name":title,"description":title,
        "commands":[{"id":"time","title":title}]
    }))
    .unwrap()
}

fn package(version: &str, secret: &str) -> Vec<u8> {
    pack(&manifest(version), version.as_bytes(), secret).unwrap()
}

fn keys() -> (String, String) {
    let secret = generate_key().unwrap();
    let public = public_key(&secret).unwrap();
    (secret, public)
}

fn store(path: &Path) -> Store {
    Store::new(path.to_owned(), JDE.into())
}

#[test]
fn rejects_signature_substitution_tampering_and_invalid_lengths_before_install() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    let bytes = package("1.0.0", &secret);
    let len = header_size(&bytes).unwrap();
    assert_eq!(db.inspect(&bytes, &key).unwrap(), manifest("1.0.0"));
    assert!(db.inspect(&bytes, &keys().1).is_err());
    assert!(db.inspect(&bytes, &"+1".repeat(32)).is_err());
    assert!(db.inspect(&bytes, &"00".repeat(32)).is_err());
    for i in [0, 8, 12, PREFIX + 1, len - 1, len] {
        let mut tampered = bytes.clone();
        tampered[i] ^= 1;
        assert!(db.install(&tampered, &key, &[], &ACTIVE).is_err());
    }
    for i in [0, 1, PREFIX - 1, PREFIX, len - 1, len, bytes.len() - 1] {
        assert!(db.inspect(&bytes[..i], &key).is_err());
    }
    let mut invalid = bytes;
    invalid[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(db.inspect(&invalid, &key).is_err());
    assert!(pack(&manifest("1.0.0"), &[], &secret).is_err());
    assert!(dir.path().read_dir().unwrap().next().is_none());
}

#[test]
fn checks_platform_protocol_and_host_version_including_prereleases() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    let inspect = |m: &Manifest| db.inspect(&pack(m, b"test", &secret).unwrap(), &key);
    let mut m = manifest("1.0.0");
    m.jde = ">=0.1.0-beta.2, <0.2.0".into();
    assert!(inspect(&m).is_ok());
    m.jde = ">=0.1.0".into();
    assert!(inspect(&m).is_err());
    m.jde = "*".into();
    m.protocol += 1;
    assert!(inspect(&m).is_err());
    m.protocol = PROTOCOL;
    m.arch = "foreign".into();
    assert!(inspect(&m).is_err());
    m.arch = std::env::consts::ARCH.into();
    m.os = "foreign".into();
    assert!(inspect(&m).is_err());
}

#[test]
fn upgrade_requires_consent_and_cannot_change_publisher_or_replay_an_old_version() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    let mut manifest = manifest("1.0.0");
    manifest.permissions = vec![Permission::ReadProject];
    let first = pack(&manifest, b"first", &secret).unwrap();
    assert!(db.install(&first, &key, &[], &ACTIVE).is_err());
    db.install(&first, &key, &manifest.permissions, &ACTIVE)
        .unwrap();
    let first_path = db.executable(ID).unwrap().1;
    manifest.version = "2.0.0".into();
    manifest.permissions.push(Permission::Network);
    let second = pack(&manifest, b"second", &secret).unwrap();
    let (other, impostor) = keys();
    assert!(
        db.install(
            &pack(&manifest, b"other", &other).unwrap(),
            &impostor,
            &manifest.permissions,
            &ACTIVE
        )
        .is_err()
    );
    assert!(db.install(&second, &key, &[], &ACTIVE).is_err());
    assert!(
        db.install(&second, &key, &manifest.permissions, &AtomicBool::new(true))
            .is_err()
    );
    assert_eq!(db.executable(ID).unwrap().1, first_path);
    let changed = db
        .install(&second, &key, &[Permission::Network], &ACTIVE)
        .unwrap();
    assert_eq!(changed.previous.unwrap().version, "1.0.0");
    assert_eq!(fs::read(db.executable(ID).unwrap().1).unwrap(), b"second");
    assert!(db.install(&first, &key, &[], &ACTIVE).is_err());
    db.rollback(ID, &[]).unwrap();
    assert!(db.rollback(ID, &[]).is_err());
    assert_eq!(db.executable(ID).unwrap().1, first_path);
    db.rollback(ID, &[Permission::Network]).unwrap();
    assert_eq!(store(dir.path()).list().unwrap()[0].manifest, manifest);
}

#[test]
fn interrupted_update_is_invisible_and_old_generations_are_collected() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    db.install(&package("1.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    let original = db.executable(ID).unwrap().1;
    let module_dir = original.parent().unwrap().parent().unwrap();
    let abandoned = module_dir.join(".jde-stage-abandoned");
    fs::create_dir(&abandoned).unwrap();
    fs::write(abandoned.join("module"), b"partial").unwrap();
    let bytes = package("2.0.0", &secret);
    let n = header_size(&bytes).unwrap();
    let slot = module_dir.join(sha256(&bytes[..n]));
    fs::create_dir(&slot).unwrap();
    fs::write(slot.join("header"), &bytes[..n]).unwrap();
    fs::write(slot.join("module"), &bytes[n..]).unwrap();
    let recovered = store(dir.path());
    assert_eq!(recovered.executable(ID).unwrap().1, original);
    #[cfg(unix)]
    {
        assert!(recovered.install(&bytes, &key, &[], &ACTIVE).is_err());
        assert_eq!(recovered.executable(ID).unwrap().1, original);
        fs::set_permissions(slot.join("module"), fs::Permissions::from_mode(0o500)).unwrap();
    }
    recovered.install(&bytes, &key, &[], &ACTIVE).unwrap();
    assert!(!abandoned.exists());
    recovered
        .install(&package("3.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    assert!(!original.exists());
    assert_eq!(
        recovered.rollback(ID, &[]).unwrap().manifest.version,
        "2.0.0"
    );
}

#[test]
fn profiles_are_separate_and_disabling_survives_updates_and_restarts() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("one");
    let db = store(&root);
    let other = store(&dir.path().join("two"));
    let (secret, key) = keys();
    db.install(&package("1.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    assert!(other.list().unwrap().is_empty());
    assert!(!dir.path().join("two").exists());
    db.set_enabled(ID, false).unwrap();
    let item = db
        .install(&package("2.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    assert!(!item.enabled);
    assert!(store(&root).executable(ID).is_err());
    db.set_enabled(ID, true).unwrap();
    assert!(db.executable(ID).is_ok());
    assert!(other.executable(ID).is_err());
}

#[test]
fn upgrades_can_replace_incompatible_modules_but_cannot_roll_back_into_them() {
    let dir = tempdir().unwrap();
    let (secret, key) = keys();
    let mut old = manifest("1.0.0");
    old.jde = format!("={JDE}");
    let first = pack(&old, b"first", &secret).unwrap();
    store(dir.path())
        .install(&first, &key, &[], &ACTIVE)
        .unwrap();
    let upgraded = Store::new(dir.path().to_owned(), "0.2.0".into());
    assert!(upgraded.executable(ID).is_err());
    upgraded
        .install(&package("2.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    assert!(upgraded.rollback(ID, &[]).is_err());
    assert_eq!(upgraded.executable(ID).unwrap().0.manifest.version, "2.0.0");
}

#[test]
fn purge_is_explicit_and_never_touches_other_data() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    db.install(&package("1.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    let data = dir.path().join("data").join(ID);
    let settings = dir.path().join("settings").join(format!("{ID}.json"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let keep = dir.path().join("data").join("keep");
    fs::write(&keep, b"other").unwrap();
    fs::write(data.join("my-file"), b"value").unwrap();
    fs::write(&settings, b"{}").unwrap();
    db.remove(ID, false).unwrap();
    assert!(db.list().unwrap().is_empty());
    assert!(data.exists() && settings.exists());
    let (other, impostor) = keys();
    assert!(
        db.install(&package("2.0.0", &other), &impostor, &[], &ACTIVE)
            .is_err()
    );
    db.remove(ID, true).unwrap();
    assert!(!data.exists() && !settings.exists());
    assert_eq!(fs::read(&keep).unwrap(), b"other");
    db.install(&package("2.0.0", &other), &impostor, &[], &ACTIVE)
        .unwrap();
}

#[test]
fn payload_is_reverified_before_activation_and_rollback() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    db.install(&package("1.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    let original = db.executable(ID).unwrap().1;
    fs::remove_file(&original).unwrap();
    fs::write(&original, b"modified").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&original, fs::Permissions::from_mode(0o500)).unwrap();
    assert!(db.executable(ID).unwrap_err().contains("checksum"));
    db.install(&package("2.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    assert!(db.rollback(ID, &[]).is_err());
    let new = db.executable(ID).unwrap().1;
    let header = new.parent().unwrap().join("header");
    fs::remove_file(&header).unwrap();
    fs::write(header, b"tampered").unwrap();
    assert!(db.executable(ID).is_err());
    db.remove(ID, true).unwrap();
}

#[test]
fn no_traversal_via_commands_or_persisted_generation_names() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    for id in ["", ".", "..", "../project", "x/y", "/absolute"] {
        assert!(db.remove(id, true).is_err());
        assert!(db.set_enabled(id, true).is_err());
        assert!(db.rollback(id, &[]).is_err());
        assert!(db.executable(id).is_err());
    }
    let (secret, key) = keys();
    db.install(&package("1.0.0", &secret), &key, &[], &ACTIVE)
        .unwrap();
    let path = dir.path().join("packages").join(ID).join("state.json");
    let mut state: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    state["current"] = json!("../../bad");
    fs::write(path, serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(db.executable(ID).is_err());
    assert!(db.remove(ID, true).is_err());
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_package_data_and_payload() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let external = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    let package = package("1.0.0", &secret);
    let packages = dir.path().join("packages");
    symlink(external.path(), &packages).unwrap();
    assert!(db.install(&package, &key, &[], &ACTIVE).is_err());
    fs::remove_file(&packages).unwrap();
    db.install(&package, &key, &[], &ACTIVE).unwrap();
    let path = db.executable(ID).unwrap().1;
    let external_file = external.path().join("module");
    fs::hard_link(&path, &external_file).unwrap();
    assert!(db.executable(ID).is_err());
    fs::remove_file(&external_file).unwrap();
    fs::rename(&path, &external_file).unwrap();
    symlink(&external_file, &path).unwrap();
    assert!(db.executable(ID).is_err());
    symlink(external.path(), dir.path().join("data")).unwrap();
    assert!(db.remove(ID, true).is_err());
    assert!(external_file.exists());
}

#[test]
fn concurrent_installs_are_serialized() {
    let dir = tempdir().unwrap();
    let db = store(dir.path());
    let (secret, key) = keys();
    let bytes = package("1.0.0", &secret);
    let results = std::thread::scope(|s| {
        let install = || db.install(&bytes, &key, &[], &ACTIVE);
        let a = s.spawn(install);
        let b = s.spawn(install);
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(db.list().unwrap().len(), 1);
}
