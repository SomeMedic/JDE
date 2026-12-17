//! Keep the previous file intact until a checked, complete replacement is ready.
//! Like diskFileSystemProvider.ts's atomic write, stage on the destination volume.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

use super::{SaveError, write_error};

/// An absent baseline (old backups, new files) never authorizes replacing an existing file.
pub(in crate::workbench) fn check_version(path: &Path, expected: Option<[u8; 32]>) -> Result<(), SaveError> {
    if current_version(path)? != expected {
        return Err(SaveError::ModifiedSince);
    }
    Ok(())
}

pub(in crate::workbench) fn current_version(path: &Path) -> Result<Option<[u8; 32]>, SaveError> {
    match fs::metadata(path) {
        Ok(meta) if !meta.is_file() => return Err(SaveError::Other(crate::nls::tr("The destination is not a regular file.").into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(write_error(path, error, false)),
        _ => {}
    }
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(write_error(path, error, false)),
    };
    let mut digest = Sha256::new();
    let mut buffer = [0; 32 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| write_error(path, error, false))?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(Some(digest.finalize().into()))
}

pub(in crate::workbench) fn write(path: &Path, bytes: &[u8], check: impl FnOnce(&Path) -> Result<(), SaveError>, unlock: bool) -> Result<(), SaveError> {
    replace(path, |file| file.write_all(bytes), check, unlock)
}

fn replace(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>, check: impl FnOnce(&Path) -> Result<(), SaveError>, unlock: bool) -> Result<(), SaveError> {
    let failure = |error| write_error(path, error, unlock);
    let target = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => fs::canonicalize(path).map_err(failure)?,
        Ok(_) => path.to_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => path.to_owned(),
        Err(error) => return Err(failure(error)),
    };
    let original = match fs::metadata(&target) {
        Ok(meta) => {
            if !meta.is_file() {
                return Err(SaveError::Other(crate::nls::tr("The destination is not a regular file.").into()));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() > 1 {
                    return Err(SaveError::Other(crate::nls::tr("Replacing this file would break its hard links. Use Save As to write a separate copy.").into()));
                }
            }
            // A writable parent alone must not grant write access to a protected file.
            OpenOptions::new().write(true).open(&target).map_err(failure)?;
            Some(meta)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(failure(error)),
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if original.is_some() {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let (temp, mut file) = loop {
        let temp = target.with_file_name(format!(".jde-{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match options.open(&temp) {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(failure(error)),
        }
    };
    let result = (|| {
        write(&mut file).map_err(failure)?;
        if let Some(meta) = &original {
            #[cfg(unix)]
            {
                use std::os::unix::fs::{MetadataExt, fchown};
                let staged = file.metadata().map_err(failure)?;
                if (meta.uid(), meta.gid()) != (staged.uid(), staged.gid()) {
                    fchown(&file, Some(meta.uid()), Some(meta.gid())).map_err(failure)?;
                }
            }
            file.set_permissions(meta.permissions()).map_err(failure)?;
        }
        file.sync_all().map_err(failure)?;
        drop(file);
        check(&target)?;
        fs::rename(&temp, &target).map_err(failure)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_write_and_late_conflict_keep_the_previous_file() {
        let dir = std::env::temp_dir().join(format!("jde-staged-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a");
        fs::write(&path, "original").unwrap();
        for kind in [io::ErrorKind::StorageFull, io::ErrorKind::PermissionDenied, io::ErrorKind::Interrupted] {
            let result = replace(&path, |file| { file.write_all(b"half")?; Err(kind.into()) }, |_| Ok(()), false);
            assert!(result.is_err());
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
        let result = write(&path, b"mine", |target| {
            fs::write(target, b"external").unwrap();
            check_version(target, Some(crate::editor::disk_version(b"original")))
        }, false);
        assert!(matches!(result, Err(SaveError::ModifiedSince)));
        assert_eq!(fs::read(&path).unwrap(), b"external");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn keeps_symlinks_and_permissions_and_refuses_to_split_hard_links() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!("jde-links-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a");
        let link = dir.join("link");
        fs::write(&path, "original").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        symlink("a", &link).unwrap();
        write(&link, b"mine", |_| Ok(()), false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"mine");
        assert!(link.is_symlink());
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o750);
        fs::hard_link(&path, dir.join("hard")).unwrap();
        assert!(write(&link, b"no", |_| Ok(()), false).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"mine");
        assert_eq!(fs::read(dir.join("hard")).unwrap(), b"mine");
        fs::remove_dir_all(dir).unwrap();
    }
}
