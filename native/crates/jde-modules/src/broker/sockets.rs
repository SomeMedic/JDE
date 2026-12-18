//! One exact Unix-domain endpoint per profile and module, provisioned only on the host.
//! A sandbox can grant a pathname for the life of a process. Recheck the socket
//! identity on each launch and stop the process before revoking its grant.
use super::{DENIED, Permission, Reply, files, id};
use crate::Manager;
use serde::{Deserialize, Serialize};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const INVALID: &str = "invalid_socket";
const FILE: &str = "sockets.json";
const ENDPOINT: &str = "outbound";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct SocketGrant {
    path: PathBuf,
    device: u64,
    inode: u64,
    changed: (i64, i64),
}

impl SocketGrant {
    fn inspect(path: &Path) -> Reply<Self> {
        let name = path.to_str().ok_or(INVALID)?;
        if !path.is_absolute()
            || name.contains(char::is_control)
            || SocketAddr::from_pathname(path).is_err()
        {
            return Err(INVALID.into());
        }
        let canonical = path.canonicalize().map_err(|_| INVALID)?;
        // Compare the unnormalized spelling too, including dot components.
        if canonical.as_os_str() != path.as_os_str() {
            return Err(INVALID.into());
        }
        let meta = canonical.symlink_metadata().map_err(|_| INVALID)?;
        if !meta.file_type().is_socket() || meta.nlink() != 1 {
            return Err(INVALID.into());
        }
        Ok(Self {
            path: canonical,
            device: meta.dev(),
            inode: meta.ino(),
            changed: (meta.ctime(), meta.ctime_nsec()),
        })
    }
}

fn save(root: &Path, module: &str, grant: Option<SocketGrant>) -> Reply<()> {
    id(module)?;
    let dir = files::module_dir(root, module)?;
    files::update(&dir, FILE, ENDPOINT, grant, &AtomicBool::new(false))
}

/// Approve the exact endpoint for the installed publisher. Hold the same lease
/// as install, purge and invocation, so no running module retains a replaced grant.
pub fn allow_socket(root: &Path, module: &str, socket: &Path) -> Reply<()> {
    let manager = Manager::new(root.to_owned(), env!("CARGO_PKG_VERSION").into());
    let _lease = manager.lease(module, false)?;
    let manifest = manager.manifest(module)?;
    if !manifest.permissions.contains(&Permission::Outbound) {
        return Err(DENIED.into());
    }
    save(root, module, Some(SocketGrant::inspect(socket)?))
}

/// A running sandbox cannot shed individual rules. Cancel it before returning.
pub fn revoke_socket(root: &Path, module: &str) -> Reply<()> {
    let manager = Manager::new(root.to_owned(), env!("CARGO_PKG_VERSION").into());
    let _lease = manager.lease(module, true)?;
    save(root, module, None)
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn approved_socket(root: &Path, module: &str) -> Reply<Option<PathBuf>> {
    id(module)?;
    let dir = files::module_dir(root, module)?;
    let mut grants = files::load::<SocketGrant>(&dir, FILE)?;
    // A daemon restart or a missing endpoint must not block other protocols.
    Ok(grants
        .remove(ENDPOINT)
        .filter(|grant| SocketGrant::inspect(&grant.path).is_ok_and(|current| current == *grant))
        .map(|grant| grant.path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Manifest, package};
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    #[test]
    fn only_a_canonical_socket_is_eligible() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let dir = base.join("real");
        fs::create_dir(&dir).unwrap();
        let socket = dir.join("listener");
        let _listener = UnixListener::bind(&socket).unwrap();
        let linked = base.join("endpoint");
        symlink(&socket, &linked).unwrap();
        symlink(&dir, base.join("alias")).unwrap();
        let regular = base.join("file");
        fs::write(&regular, b"").unwrap();
        for path in [
            regular,
            dir.clone(),
            linked,
            base.join("absent"),
            base.join("alias/listener"),
            base.join("real/../real/listener"),
            PathBuf::from("real/listener"),
            PathBuf::from("/nonexistent\0socket"),
        ] {
            assert!(SocketGrant::inspect(&path).is_err());
        }
        assert!(SocketGrant::inspect(&socket).is_ok());
    }

    #[test]
    fn approval_is_scoped_rechecked_and_revocable() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = base.join("a");
        let socket = base.join("one.sock");
        let another = base.join("two.sock");
        let _listener = UnixListener::bind(&socket).unwrap();
        let _second = UnixListener::bind(&another).unwrap();
        let id = "test.orbit";
        assert!(allow_socket(&root, id, &socket).is_err());
        let manager = Manager::new(root.clone(), env!("CARGO_PKG_VERSION").into());
        let key = package::generate_key().unwrap();
        let public = package::public_key(&key).unwrap();
        let install = |version: &str, permissions: &[Permission]| {
            let label = json!({"en":"Socket Probe","ru":"Проверка сокета"});
            let manifest: Manifest = serde_json::from_value(json!({
                "id":id, "version":version,"protocol":jde_module_sdk::PROTOCOL,
                "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
                "permissions":permissions,"name":label,"description":label,
                "commands":[{"id":"probe","title":label}]
            }))
            .unwrap();
            manager
                .store
                .install(
                    &package::pack(&manifest, b"probe", &key).unwrap(),
                    &public,
                    permissions,
                    &AtomicBool::new(false),
                )
                .unwrap();
        };
        install("1.0.0", &[]);
        assert_eq!(allow_socket(&root, id, &socket).unwrap_err(), DENIED);
        assert_eq!(approved_socket(&root, id).unwrap(), None);
        install("1.1.0", &[Permission::Outbound]);
        allow_socket(&root, id, &socket).unwrap();
        assert_eq!(approved_socket(&root, id).unwrap().as_ref(), Some(&socket));
        assert_eq!(approved_socket(&root, "other").unwrap(), None);
        assert_eq!(approved_socket(&base.join("b"), id).unwrap(), None);
        assert!(approved_socket(&root, "../other").is_err());

        fs::rename(&socket, base.join("old")).unwrap();
        symlink(&another, &socket).unwrap();
        assert_eq!(approved_socket(&root, id).unwrap(), None);
        fs::remove_file(&socket).unwrap();
        fs::rename(&another, &socket).unwrap();
        assert_eq!(approved_socket(&root, id).unwrap(), None);
        allow_socket(&root, id, &socket).unwrap();
        assert_eq!(approved_socket(&root, id).unwrap().as_ref(), Some(&socket));
        revoke_socket(&root, id).unwrap();
        assert_eq!(approved_socket(&root, id).unwrap(), None);
    }
}
