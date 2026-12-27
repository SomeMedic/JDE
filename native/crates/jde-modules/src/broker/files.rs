//! Directory descriptors keep all file operations relative to a validated parent.
//! A second pathname lookup through a replaced directory or symlink is never used for the write.

use super::{BTreeMap, DENIED, FAILED, LIMIT, Reply, TEXT_LIMIT, check_cancel, sha256};
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use serde::{Serialize, de::DeserializeOwned};
use std::fs::{DirBuilder, File};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[cfg(any(test, target_os = "macos"))]
pub(crate) mod project_io;
#[cfg(any(test, target_os = "macos"))]
pub(crate) mod workspace;

const INVALID_PATH: &str = "invalid_path";
const CONFLICT: &str = "conflict";
const STORAGE_LIMIT: usize = 512 * 1024;

fn open_flags() -> OFlags {
    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK
}

fn directory(path: &Path) -> Reply<File> {
    fs::open(path, open_flags() | OFlags::DIRECTORY, Mode::empty())
        .map(File::from)
        .map_err(|_| INVALID_PATH.into())
}

fn subdir(dir: &File, name: &str) -> Reply<File> {
    fs::openat(dir, name, open_flags() | OFlags::DIRECTORY, Mode::empty())
        .map(File::from)
        .map_err(|_| INVALID_PATH.into())
}

pub(super) fn module_dir(root: &Path, module: &str) -> Reply<File> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)
        .map_err(|_| FAILED)?;
    let mut dir = directory(root)?;
    for name in ["data", module] {
        match fs::mkdirat(&dir, name, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(_) => return Err(FAILED.into()),
        }
        dir = subdir(&dir, name)?;
    }
    Ok(dir)
}

pub(super) fn parent<'a>(root: &Path, project: &Path, path: &'a str) -> Reply<(File, &'a str)> {
    if path.len() > 4096
        || path.contains(['\0', '\\'])
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(INVALID_PATH.into());
    }
    let project = project.canonicalize().map_err(|_| INVALID_PATH)?;
    let root = root.canonicalize().map_err(|_| INVALID_PATH)?;
    if project.starts_with(&root) {
        return Err(DENIED.into());
    }
    let private = root.metadata().map_err(|_| INVALID_PATH)?;
    let mut parts = path.split('/');
    let name = parts.next_back().ok_or(INVALID_PATH)?;
    let mut dir = directory(&project)?;
    for part in parts {
        dir = subdir(&dir, part)?;
        let meta = dir.metadata().map_err(|_| INVALID_PATH)?;
        // A user may open a parent of the profile as a project. The broker's own grants,
        // trust pins, and installed executables must remain inaccessible even in that case.
        if (meta.dev(), meta.ino()) == (private.dev(), private.ino()) {
            return Err(DENIED.into());
        }
    }
    Ok((dir, name))
}

fn regular(dir: &File, name: &str) -> Reply<Option<File>> {
    let file = match fs::openat(dir, name, open_flags(), Mode::empty()) {
        Err(Errno::NOENT) => return Ok(None),
        Err(_) => return Err(INVALID_PATH.into()),
        Ok(fd) => File::from(fd),
    };
    let meta = file.metadata().map_err(|_| FAILED)?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(INVALID_PATH.into());
    }
    Ok(Some(file))
}

fn contents(file: &File, limit: usize) -> Reply<Vec<u8>> {
    let mut bytes = vec![];
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    if bytes.len() > limit {
        return Err(LIMIT.into());
    }
    Ok(bytes)
}

pub(super) fn read(dir: &File, name: &str, limit: usize) -> Reply<Vec<u8>> {
    contents(&regular(dir, name)?.ok_or("not_found")?, limit)
}

fn temporary(dir: &File) -> Reply<(String, File)> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| FAILED)?;
    let name = format!(".jde-module-{:032x}", u128::from_le_bytes(bytes));
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let file = fs::openat(dir, &*name, flags, Mode::RUSR | Mode::WUSR).map_err(|_| FAILED)?;
    Ok((name, File::from(file)))
}

fn same_file(dir: &File, name: &str, file: &File) -> bool {
    let Ok(stat) = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    let Ok(meta) = fs::fstat(file) else {
        return false;
    };
    (stat.st_dev, stat.st_ino) == (meta.st_dev, meta.st_ino)
}

pub(super) fn write(
    dir: &File,
    name: &str,
    bytes: &[u8],
    expected: Option<&str>,
    cancel: &AtomicBool,
) -> Reply<()> {
    let current = regular(dir, name)?;
    let mode = match (&current, expected) {
        (None, None) => None,
        (Some(file), Some(expected)) => {
            file.try_lock().map_err(|_| CONFLICT)?;
            let mode = file.metadata().map_err(|_| FAILED)?.mode();
            if mode & 0o222 == 0 || mode & 0o6000 != 0 {
                return Err(DENIED.into());
            }
            if sha256(&contents(file, TEXT_LIMIT)?) != expected {
                return Err(CONFLICT.into());
            }
            Some(Mode::from_bits_truncate((mode & 0o777) as _))
        }
        _ => return Err(CONFLICT.into()),
    };
    let (temp, mut staged) = temporary(dir)?;
    let result = (|| -> Reply<()> {
        staged.write_all(bytes).map_err(|_| FAILED)?;
        if let Some(mode) = mode {
            fs::fchmod(&staged, mode).map_err(|_| FAILED)?;
        }
        staged.sync_all().map_err(|_| FAILED)?;
        check_cancel(cancel)?;
        if !same_file(dir, &temp, &staged) {
            return Err(CONFLICT.into());
        }
        if let (Some(file), Some(expected)) = (&current, expected) {
            if !same_file(dir, name, file) || sha256(&read(dir, name, TEXT_LIMIT)?) != expected {
                return Err(CONFLICT.into());
            }
            // Keep the displaced file until its identity and contents have been rechecked.
            // If another writer won the race, restore their version. If recovery races too,
            // leave the displaced file intact rather than unlinking an unknown version.
            fs::renameat_with(dir, &*temp, dir, name, RenameFlags::EXCHANGE)
                .map_err(|_| CONFLICT)?;
            let displaced_matches = same_file(dir, &temp, file)
                && read(dir, &temp, TEXT_LIMIT).is_ok_and(|bytes| sha256(&bytes) == expected);
            if !displaced_matches {
                if same_file(dir, name, &staged) {
                    let _ = fs::renameat_with(dir, &*temp, dir, name, RenameFlags::EXCHANGE);
                }
                return Err(CONFLICT.into());
            }
            fs::unlinkat(dir, &*temp, AtFlags::empty()).map_err(|_| FAILED)?;
        } else {
            fs::renameat_with(dir, &*temp, dir, name, RenameFlags::NOREPLACE)
                .map_err(|_| CONFLICT)?;
        }
        Ok(())
    })();
    if result.is_err() && same_file(dir, &temp, &staged) {
        let _ = fs::unlinkat(dir, &*temp, AtFlags::empty());
    }
    result
}

pub(super) fn load<T: DeserializeOwned>(dir: &File, name: &str) -> Reply<BTreeMap<String, T>> {
    let Some(file) = regular(dir, name)? else {
        return Ok(BTreeMap::new());
    };
    serde_json::from_slice(&contents(&file, STORAGE_LIMIT)?).map_err(|_| FAILED.into())
}

pub(super) fn update<T: Serialize + DeserializeOwned>(
    dir: &File,
    name: &str,
    key: &str,
    value: Option<T>,
    cancel: &AtomicBool,
) -> Reply<()> {
    update_values(dir, name, cancel, |values| {
        if let Some(value) = value {
            values.insert(key.to_owned(), value);
        } else {
            values.remove(key);
        }
        Ok(())
    })
}

/// Apply one validated mutation atomically while holding the existing directory lock.
pub(super) fn update_values<T: Serialize + DeserializeOwned>(
    dir: &File,
    name: &str,
    cancel: &AtomicBool,
    update: impl FnOnce(&mut BTreeMap<String, T>) -> Reply<()>,
) -> Reply<()> {
    // Lock the module directory across read-modify-write, including across windows.
    dir.try_lock().map_err(|_| "busy")?;
    let _lock = crate::FileLock(dir);
    let mut values = load(dir, name)?;
    update(&mut values)?;
    let bytes = serde_json::to_vec(&values).map_err(|_| FAILED)?;
    if bytes.len() > STORAGE_LIMIT || values.len() > 1024 {
        return Err(LIMIT.into());
    }
    replace_locked(dir, name, &bytes, cancel)
}

/// Callers hold the module directory lock from revision check through rename.
fn replace_locked(dir: &File, name: &str, bytes: &[u8], cancel: &AtomicBool) -> Reply<()> {
    let (temp, mut staged) = temporary(dir)?;
    let result = (|| -> Reply<()> {
        staged.write_all(bytes).map_err(|_| FAILED)?;
        staged.sync_all().map_err(|_| FAILED)?;
        check_cancel(cancel)?;
        fs::renameat(dir, &*temp, dir, name).map_err(|_| FAILED.into())
    })();
    if result.is_err() {
        let _ = fs::unlinkat(dir, &*temp, AtFlags::empty());
    }
    result
}
