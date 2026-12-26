//! Host-selected local file grants are data, never a module-controlled sandbox rule.
//! Changes take effect only at the next invocation; revocation stops the old process.
use super::{DENIED, INVALID, LIMIT, Permission, Reply, Value, files, id, json};
use crate::Manager;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const FILE: &str = "local-files.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LocalFileKind {
    ReadFile,
    SqliteRead,
    SqliteWrite,
    OracleClient,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocalFileGrant {
    pub(crate) path: PathBuf,
    pub(crate) kind: LocalFileKind,
    publisher: String,
    device: u64,
    inode: u64,
}

fn inspect(path: &Path, kind: LocalFileKind, publisher: String) -> Reply<LocalFileGrant> {
    let name = path.to_str().ok_or(INVALID)?;
    if !path.is_absolute() || name.len() > 4096 || name.contains(char::is_control) {
        return Err(INVALID.into());
    }
    let canonical = path.canonicalize().map_err(|_| INVALID)?;
    if canonical.as_os_str() != path.as_os_str() {
        return Err(INVALID.into());
    }
    let meta = canonical.symlink_metadata().map_err(|_| INVALID)?;
    let expected = if kind == LocalFileKind::OracleClient {
        meta.is_dir()
    } else {
        meta.is_file() && meta.nlink() == 1
    };
    if !expected {
        return Err(INVALID.into());
    }
    if matches!(kind, LocalFileKind::SqliteRead | LocalFileKind::SqliteWrite) {
        for suffix in ["-wal", "-shm", "-journal"] {
            let sidecar = PathBuf::from(format!("{name}{suffix}"));
            match sidecar.symlink_metadata() {
                Ok(meta) if meta.is_file() && meta.nlink() == 1 => {}
                Ok(_) => return Err(INVALID.into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(INVALID.into()),
            }
        }
    }
    Ok(LocalFileGrant {
        path: canonical,
        kind,
        publisher,
        device: meta.dev(),
        inode: meta.ino(),
    })
}

fn identity(root: &Path, module: &str) -> Reply<String> {
    id(module)?;
    let installed = Manager::new(root.to_owned(), env!("CARGO_PKG_VERSION").into()).installed()?;
    let item = installed
        .iter()
        .find(|item| item.enabled && item.manifest.id == module)
        .ok_or(DENIED)?;
    if !item.manifest.permissions.contains(&Permission::LocalFiles) {
        return Err(DENIED.into());
    }
    Ok(item.public_key.clone())
}

/// Called only by native host UI or an explicit developer CLI action. No SDK call creates grants.
/// Adding a grant while running does not change the existing sandbox.
pub fn allow_local_file(
    root: &Path,
    module: &str,
    key: &str,
    path: &Path,
    kind: LocalFileKind,
) -> Reply<()> {
    id(key)?;
    let publisher = identity(root, module)?;
    let grant = inspect(path, kind, publisher)?;
    let dir = files::module_dir(root, module)?;
    let existing = files::load::<LocalFileGrant>(&dir, FILE)?;
    if !existing.contains_key(key) && existing.len() >= 32 {
        return Err(LIMIT.into());
    }
    files::update(&dir, FILE, key, Some(grant), &AtomicBool::new(false))
}

pub fn revoke_local_file(root: &Path, module: &str, key: &str) -> Reply<()> {
    revoke_local_files(root, module, &[key.to_owned()])
}

fn validate_revocation(
    grants: &std::collections::BTreeMap<String, LocalFileGrant>,
    publisher: &str,
    keys: &[String],
) -> Reply<()> {
    if keys.is_empty() || keys.len() > 32 {
        return Err(INVALID.into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for key in keys {
        id(key)?;
        if !seen.insert(key)
            || !grants
                .get(key)
                .is_some_and(|grant| grant.publisher == publisher)
        {
            return Err(DENIED.into());
        }
    }
    Ok(())
}

/// Validate without interrupting the module. Unknown, duplicated or foreign keys never stop it.
pub fn check_local_file_revocation(root: &Path, module: &str, keys: &[String]) -> Reply<()> {
    let publisher = identity(root, module)?;
    let dir = files::module_dir(root, module)?;
    validate_revocation(&files::load(&dir, FILE)?, &publisher, keys)
}

/// Stop the old sandbox first, then remove exactly the requested approvals in one atomic write.
/// A saved connection or another grant pointing at the same path is never inferred or removed.
pub fn revoke_local_files(root: &Path, module: &str, keys: &[String]) -> Reply<()> {
    check_local_file_revocation(root, module, keys)?;
    let manager = Manager::new(root.to_owned(), env!("CARGO_PKG_VERSION").into());
    let _lease = manager.lease(module, true)?;
    let publisher = identity(root, module)?;
    let dir = files::module_dir(root, module)?;
    files::update_values::<LocalFileGrant>(&dir, FILE, &AtomicBool::new(false), |grants| {
        validate_revocation(grants, &publisher, keys)?;
        for key in keys {
            grants.remove(key);
        }
        Ok(())
    })
}

pub(crate) fn approved_local_files(
    root: &Path,
    module: &str,
) -> Reply<Vec<(String, LocalFileGrant)>> {
    let publisher = identity(root, module)?;
    let dir = files::module_dir(root, module)?;
    let grants = files::load::<LocalFileGrant>(&dir, FILE)?;
    Ok(grants
        .into_iter()
        .filter(|(_, grant)| {
            grant.publisher == publisher
                && inspect(&grant.path, grant.kind.clone(), publisher.clone()).is_ok_and(
                    |current| current.device == grant.device && current.inode == grant.inode,
                )
        })
        .collect())
}

pub fn list_file_grants(root: &Path, module: &str) -> Reply<Value> {
    let publisher = identity(root, module)?;
    let dir = files::module_dir(root, module)?;
    Ok(json!(
        files::load::<LocalFileGrant>(&dir, FILE)?
            .into_iter()
            .filter(|(_, grant)| grant.publisher == publisher)
            .map(|(key, grant)| {
                let available = inspect(&grant.path, grant.kind.clone(), publisher.clone())
                    .is_ok_and(|current| {
                        current.device == grant.device && current.inode == grant.inode
                    });
                json!({"key":key,"path":grant.path,"kind":grant.kind,"available":available})
            })
            .collect::<Vec<_>>()
    ))
}

pub(crate) fn read_granted_file(root: &Path, module: &str, key: &str) -> Reply<Value> {
    id(key)?;
    let (_, grant) = approved_local_files(root, module)?
        .into_iter()
        .find(|(name, grant)| name == key && grant.kind == LocalFileKind::ReadFile)
        .ok_or(DENIED)?;
    let flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC
        | rustix::fs::OFlags::NONBLOCK;
    let file = File::from(
        rustix::fs::open(&grant.path, flags, rustix::fs::Mode::empty()).map_err(|_| DENIED)?,
    );
    let meta = file.metadata().map_err(|_| DENIED)?;
    if (meta.dev(), meta.ino()) != (grant.device, grant.inode)
        || !meta.is_file()
        || meta.nlink() != 1
    {
        return Err(DENIED.into());
    }
    let mut bytes = Vec::new();
    file.take(64 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| DENIED)?;
    if bytes.len() > 64 * 1024 {
        return Err(LIMIT.into());
    }
    Ok(json!(String::from_utf8(bytes).map_err(|_| "invalid_utf8")?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[test]
    fn canonical_regular_file_and_directory_kinds_are_distinct() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let file = root.join("database.sqlite");
        std::fs::write(&file, b"sqlite").unwrap();
        assert!(inspect(&file, LocalFileKind::SqliteWrite, "publisher".into()).is_ok());
        assert!(inspect(&root, LocalFileKind::OracleClient, "publisher".into()).is_ok());
        assert!(inspect(&root, LocalFileKind::ReadFile, "publisher".into()).is_err());
        assert!(inspect(&file, LocalFileKind::OracleClient, "publisher".into()).is_err());
        let alias = root.join("alias");
        symlink(&file, &alias).unwrap();
        assert!(inspect(&alias, LocalFileKind::ReadFile, "publisher".into()).is_err());
        assert!(
            inspect(
                &root.join("missing"),
                LocalFileKind::SqliteWrite,
                "publisher".into()
            )
            .is_err()
        );
        let wal = root.join("database.sqlite-wal");
        symlink(&file, &wal).unwrap();
        assert!(inspect(&file, LocalFileKind::SqliteWrite, "publisher".into()).is_err());
        std::fs::remove_file(wal).unwrap();
        let other = root.join("other");
        std::fs::write(&other, b"unrelated").unwrap();
        std::fs::hard_link(&other, root.join("database.sqlite-journal")).unwrap();
        assert!(inspect(&file, LocalFileKind::SqliteWrite, "publisher".into()).is_err());
    }

    #[test]
    fn revocation_is_exact_atomic_publisher_scoped_and_stops_the_old_sandbox_first() {
        use crate::{Manifest, package};
        use std::time::{Duration, Instant};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let profile = root.join("profile");
        let manager = Manager::new(profile.clone(), "0.1.1".into());
        let secret = package::generate_key().unwrap();
        let publisher = package::public_key(&secret).unwrap();
        let manifest: Manifest = serde_json::from_value(json!({
            "id":"jde.strata","version":"0.1.0","protocol":1,
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "name":{"en":"Test","ru":"Тест"},"description":{"en":"Test","ru":"Тест"},
            "permissions":["local_files"],"commands":[{"id":"open","title":{"en":"Open","ru":"Открыть"}}]
        })).unwrap();
        manager
            .store
            .install(
                &package::pack(&manifest, b"test", &secret).unwrap(),
                &publisher,
                &manifest.permissions,
                &AtomicBool::new(false),
            )
            .unwrap();
        let file = root.join("database.sqlite");
        std::fs::write(&file, b"sqlite").unwrap();
        for key in ["first", "shared", "foreign", "stale"] {
            allow_local_file(
                &profile,
                "jde.strata",
                key,
                &file,
                LocalFileKind::SqliteWrite,
            )
            .unwrap();
        }
        let dir = files::module_dir(&profile, "jde.strata").unwrap();
        files::update_values::<LocalFileGrant>(&dir, FILE, &AtomicBool::new(false), |grants| {
            grants.get_mut("foreign").unwrap().publisher = "another publisher".into();
            grants.get_mut("stale").unwrap().inode += 1;
            Ok(())
        })
        .unwrap();
        drop(dir);
        let running = manager.lease("jde.strata", false).unwrap();
        for keys in [
            vec![],
            vec!["first".into(), "first".into()],
            vec!["first".into(), "unknown".into()],
            vec!["first".into(), "foreign".into()],
        ] {
            assert!(revoke_local_files(&profile, "jde.strata", &keys).is_err());
            assert!(
                !manager.stop_file("jde.strata").exists(),
                "invalid revocation must not stop the module"
            );
            assert!(
                approved_local_files(&profile, "jde.strata")
                    .unwrap()
                    .iter()
                    .any(|(key, _)| key == "first")
            );
        }
        assert!(
            check_local_file_revocation(&profile, "another.module", &["first".into()]).is_err()
        );
        let pending_root = profile.clone();
        let revoke = std::thread::spawn(move || {
            revoke_local_files(&pending_root, "jde.strata", &["first".into()])
        });
        let before = Instant::now();
        while !manager.stop_file("jde.strata").exists() {
            assert!(before.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            approved_local_files(&profile, "jde.strata")
                .unwrap()
                .iter()
                .any(|(key, _)| key == "first")
        );
        drop(running);
        revoke.join().unwrap().unwrap();
        let listed = list_file_grants(&profile, "jde.strata").unwrap();
        let listed = listed.as_array().unwrap();
        assert!(!listed.iter().any(|grant| grant["key"] == "first"));
        assert!(
            listed
                .iter()
                .any(|grant| grant["key"] == "shared" && grant["available"] == true)
        );
        assert!(
            listed
                .iter()
                .any(|grant| grant["key"] == "stale" && grant["available"] == false)
        );
        assert!(!listed.iter().any(|grant| grant["key"] == "foreign"));
        revoke_local_files(&profile, "jde.strata", &["shared".into(), "stale".into()]).unwrap();
        assert!(
            list_file_grants(&profile, "jde.strata")
                .unwrap()
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"sqlite");
    }

    #[test]
    fn grants_are_pinned_to_the_file_and_publisher_in_one_profile() {
        use crate::{Manifest, package};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let profile = root.join("profile");
        let other = root.join("other");
        let manager = Manager::new(profile.clone(), "0.1.1".into());
        let key = package::generate_key().unwrap();
        let public = package::public_key(&key).unwrap();
        let manifest: Manifest = serde_json::from_value(json!({
            "id":"jde.strata","version":"0.1.0","protocol":1,
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "name":{"en":"Strata","ru":"Strata"},"description":{"en":"SQL","ru":"SQL"},
            "permissions":["local_files","secrets"],"commands":[{"id":"open","title":{"en":"Open","ru":"Открыть"}}]
        })).unwrap();
        manager
            .store
            .install(
                &package::pack(&manifest, b"test", &key).unwrap(),
                &public,
                &manifest.permissions,
                &AtomicBool::new(false),
            )
            .unwrap();
        let file = root.join("database.sqlite");
        std::fs::write(&file, b"sqlite").unwrap();
        allow_local_file(
            &profile,
            "jde.strata",
            "db",
            &file,
            LocalFileKind::SqliteWrite,
        )
        .unwrap();
        assert_eq!(
            approved_local_files(&profile, "jde.strata").unwrap().len(),
            1
        );
        assert!(approved_local_files(&other, "jde.strata").is_err());
        assert!(read_granted_file(&profile, "jde.strata", "db").is_err());
        let secret_scope = super::super::secrets::scope(&profile, "jde.strata").unwrap();
        let other_manager = Manager::new(other.clone(), "0.1.1".into());
        other_manager
            .store
            .install(
                &package::pack(&manifest, b"test", &key).unwrap(),
                &public,
                &manifest.permissions,
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_ne!(
            secret_scope.0,
            super::super::secrets::scope(&other, "jde.strata")
                .unwrap()
                .0
        );
        let replacement_key = package::generate_key().unwrap();
        let replacement_public = package::public_key(&replacement_key).unwrap();
        // Simulate copied approval data under a different, independently pinned publisher.
        let mut grants = files::load::<LocalFileGrant>(
            &files::module_dir(&profile, "jde.strata").unwrap(),
            FILE,
        )
        .unwrap();
        grants.get_mut("db").unwrap().publisher = replacement_public;
        let dir = files::module_dir(&profile, "jde.strata").unwrap();
        files::update(
            &dir,
            FILE,
            "db",
            Some(grants.remove("db").unwrap()),
            &AtomicBool::new(false),
        )
        .unwrap();
        drop(dir);
        assert!(
            approved_local_files(&profile, "jde.strata")
                .unwrap()
                .is_empty()
        );
        allow_local_file(
            &profile,
            "jde.strata",
            "db",
            &file,
            LocalFileKind::SqliteWrite,
        )
        .unwrap();
        std::fs::rename(&file, root.join("old.sqlite")).unwrap();
        std::fs::write(&file, b"replacement").unwrap();
        assert!(
            approved_local_files(&profile, "jde.strata")
                .unwrap()
                .is_empty()
        );
    }
}
