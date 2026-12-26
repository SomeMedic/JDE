//! Database secrets are scoped to one canonical profile, module and pinned publisher.
//! An approved native module may receive its own secret; the webview never needs it.
use super::{DENIED, INVALID, LIMIT, Permission, Reply, id, sha256};
use crate::Manager;
use std::{collections::BTreeMap, path::Path};

pub(super) fn scope(root: &Path, module: &str) -> Reply<(String, String)> {
    id(module)?;
    let manager = Manager::new(root.to_owned(), env!("CARGO_PKG_VERSION").into());
    let installed = manager.installed()?;
    let item = installed
        .iter()
        .find(|item| item.enabled && item.manifest.id == module)
        .ok_or(DENIED)?;
    if !item.manifest.permissions.contains(&Permission::Secrets) {
        return Err(DENIED.into());
    }
    let root = root.canonicalize().map_err(|_| "unavailable")?;
    Ok((
        format!(
            "dev.somemedic.jde.module-secrets.{}",
            sha256(root.as_os_str().as_encoded_bytes())
        ),
        format!("{module}:{}", item.public_key),
    ))
}

#[cfg(target_os = "macos")]
mod vault {
    use super::*;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };
    pub(super) fn load(service: &str, account: &str) -> Reply<BTreeMap<String, String>> {
        match get_generic_password(service, account) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "unavailable".into()),
            Err(error) if error.code() == -25300 => Ok(BTreeMap::new()),
            Err(_) => Err("unavailable".into()),
        }
    }
    pub(super) fn save(
        service: &str,
        account: &str,
        values: &BTreeMap<String, String>,
    ) -> Reply<()> {
        if values.is_empty() {
            return match delete_generic_password(service, account) {
                Ok(()) => Ok(()),
                Err(error) if error.code() == -25300 => Ok(()),
                Err(_) => Err("unavailable".into()),
            };
        }
        let bytes = serde_json::to_vec(values).map_err(|_| INVALID)?;
        if bytes.len() > 64 * 1024 || values.len() > 64 {
            return Err(LIMIT.into());
        }
        set_generic_password(service, account, &bytes).map_err(|_| "unavailable".into())
    }
}

#[cfg(not(target_os = "macos"))]
mod vault {
    use super::*;
    pub(super) fn load(_: &str, _: &str) -> Reply<BTreeMap<String, String>> {
        Err("secure_store_unavailable".into())
    }
    pub(super) fn save(_: &str, _: &str, values: &BTreeMap<String, String>) -> Reply<()> {
        if values.is_empty() {
            Ok(())
        } else {
            Err("secure_store_unavailable".into())
        }
    }
}

pub(crate) fn get(root: &Path, module: &str, key: &str) -> Reply<Option<String>> {
    id(key)?;
    let (service, account) = scope(root, module)?;
    Ok(vault::load(&service, &account)?.remove(key))
}

pub(crate) fn store(root: &Path, module: &str, key: &str, value: &str) -> Reply<()> {
    id(key)?;
    if value.len() > 32 * 1024 {
        return Err(LIMIT.into());
    }
    if value.is_empty() || value.contains('\0') {
        return Err(INVALID.into());
    }
    let (service, account) = scope(root, module)?;
    let mut values = vault::load(&service, &account)?;
    values.insert(key.into(), value.into());
    vault::save(&service, &account, &values)
}

pub(crate) fn delete(root: &Path, module: &str, key: &str) -> Reply<()> {
    id(key)?;
    let (service, account) = scope(root, module)?;
    let mut values = vault::load(&service, &account)?;
    values.remove(key);
    vault::save(&service, &account, &values)
}

pub fn purge_secrets(root: &Path, module: &str) -> Reply<()> {
    // Permission may have been removed in an update, so purge still uses the pinned identity.
    id(module)?;
    let manager = Manager::new(root.to_owned(), env!("CARGO_PKG_VERSION").into());
    let installed = manager.installed()?;
    let item = installed
        .iter()
        .find(|item| item.manifest.id == module)
        .ok_or(DENIED)?;
    let path = root.canonicalize().map_err(|_| "unavailable")?;
    vault::save(
        &format!(
            "dev.somemedic.jde.module-secrets.{}",
            sha256(path.as_os_str().as_encoded_bytes())
        ),
        &format!("{module}:{}", item.public_key),
        &BTreeMap::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_modules_cannot_probe_the_vault() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(scope(tmp.path(), "jde.strata").is_err());
        assert!(get(tmp.path(), "../other", "password").is_err());
        assert!(
            store(
                tmp.path(),
                "jde.strata",
                "connection.one",
                &"x".repeat(32 * 1024 + 1)
            )
            .is_err()
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "uses disposable macOS Keychain entries with synthetic data"]
    fn disposable_database_secret_roundtrip_is_profile_and_module_isolated() {
        use crate::{Manifest, package};
        use serde_json::json;
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        let key = package::generate_key().unwrap();
        let public = package::public_key(&key).unwrap();
        let manifest: Manifest = serde_json::from_value(json!({
            "id":"jde.strata-test","version":"0.1.0","protocol":1,
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "name":{"en":"Synthetic test","ru":"Тест"},"description":{"en":"Test","ru":"Тест"},
            "permissions":["secrets"],"commands":[{"id":"open","title":{"en":"Open","ru":"Открыть"}}]
        })).unwrap();
        for root in [&first, &second] {
            let manager = Manager::new(root.to_owned(), "0.1.1".into());
            manager
                .store
                .install(
                    &package::pack(&manifest, b"test", &key).unwrap(),
                    &public,
                    &manifest.permissions,
                    &std::sync::atomic::AtomicBool::new(false),
                )
                .unwrap();
        }
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = purge_secrets(&self.0, "jde.strata-test");
            }
        }
        let _cleanup = Cleanup(first.clone());
        let _other_cleanup = Cleanup(second.clone());
        store(
            &first,
            "jde.strata-test",
            "connection.demo",
            "synthetic secret only",
        )
        .unwrap();
        assert_eq!(
            get(&first, "jde.strata-test", "connection.demo")
                .unwrap()
                .as_deref(),
            Some("synthetic secret only")
        );
        assert_eq!(
            get(&second, "jde.strata-test", "connection.demo").unwrap(),
            None
        );
        assert!(get(&first, "other.module", "connection.demo").is_err());
        fn assert_no_plaintext(path: &std::path::Path) {
            for entry in std::fs::read_dir(path).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    assert_no_plaintext(&entry.path());
                } else {
                    let bytes = std::fs::read(entry.path()).unwrap();
                    assert!(
                        !bytes
                            .windows(b"synthetic secret only".len())
                            .any(|value| value == b"synthetic secret only")
                    );
                }
            }
        }
        assert_no_plaintext(&first);
        delete(&first, "jde.strata-test", "connection.demo").unwrap();
        assert_eq!(
            get(&first, "jde.strata-test", "connection.demo").unwrap(),
            None
        );
    }
}
