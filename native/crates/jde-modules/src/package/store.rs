//! Profile-scoped, immutable generations. The single commit point for an
//! install, update or rollback is an atomic replacement of state.json.
//! The process-wide file lock serializes independent JDE windows and the CLI.

use super::{
    BLOCK, MAX_HEADER, MAX_PACKAGE, PREFIX, Verified, check_cancel, compatible, decode, hex,
    sha256, verify, verify_header,
};
use jde_module_sdk::{Manifest, Permission, valid_id};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
    jde_version: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub manifest: Manifest,
    pub enabled: bool,
    pub public_key: String,
    pub previous: Option<Manifest>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    public_key: String,
    enabled: bool,
    // A publisher pin survives removal when a user keeps local data.
    current: Option<String>,
    previous: Option<String>,
}

fn io_err(e: io::Error) -> String {
    format!("Module storage error: {}", e.kind())
}

fn directory(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err("Invalid module directory".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_err(e)),
    }
}

fn ensure_dir(path: &Path) -> Result<(), String> {
    if !directory(path)? {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        builder.mode(0o700);
        builder.recursive(true).create(path).map_err(io_err)?;
        if !directory(path)? {
            return Err("Missing module directory".into());
        }
    }
    Ok(())
}

fn file_exists(path: &Path) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_err(e)),
    };
    if !meta.is_file() {
        return Err("Invalid module file".into());
    }
    #[cfg(unix)]
    if meta.nlink() != 1 {
        return Err("Unexpected module hard link".into());
    }
    Ok(true)
}

fn read_small(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    if !file_exists(path)? {
        return Err("Missing module file".into());
    }
    let mut bytes = vec![];
    File::open(path)
        .map_err(io_err)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_err)?;
    if bytes.len() > max {
        return Err("Module metadata exceeds the size limit".into());
    }
    Ok(bytes)
}

fn check_id(id: &str) -> Result<(), String> {
    valid_id(id)
        .then_some(())
        .ok_or_else(|| "Invalid module ID".into())
}

fn is_generation(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn check_grants(
    old: Option<&Manifest>,
    next: &Manifest,
    approved: &[Permission],
) -> Result<(), String> {
    for permission in &next.permissions {
        if !approved.contains(permission)
            && !old.is_some_and(|m| m.permissions.contains(permission))
        {
            return Err(format!("Permission approval required: {}", permission.id()));
        }
    }
    Ok(())
}

fn sync_directory(path: &Path) {
    // Some filesystems reject directory fsync. Once the rename has succeeded
    // we must never report an uncommitted install or delete the new files.
    #[cfg(unix)]
    if let Ok(dir) = File::open(path) {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn read_state(dir: &Path) -> Result<Option<State>, String> {
    let path = dir.join("state.json");
    if !directory(dir)? || !file_exists(&path)? {
        return Ok(None);
    }
    let state: State =
        serde_json::from_slice(&read_small(&path, 4096)?).map_err(|_| "Invalid module state")?;
    if state.current.as_deref().is_some_and(|s| !is_generation(s))
        || state.previous.as_deref().is_some_and(|s| !is_generation(s))
        || (state.current.is_none() && (state.previous.is_some() || state.enabled))
    {
        return Err("Invalid module generation".into());
    }
    decode::<32>(&state.public_key)?;
    Ok(Some(state))
}

fn active(dir: &Path) -> Result<State, String> {
    read_state(dir)?
        .filter(|s| s.current.is_some())
        .ok_or_else(|| "Module is not installed".into())
}

fn commit(dir: &Path, state: &State, cancel: Option<&AtomicBool>) -> Result<(), String> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(io_err)?;
    serde_json::to_writer(&mut tmp, state).map_err(|_| "Cannot save module state")?;
    tmp.as_file().sync_all().map_err(io_err)?;
    if let Some(cancel) = cancel {
        check_cancel(cancel)?;
    }
    tmp.persist(dir.join("state.json"))
        .map_err(|e| io_err(e.error))?;
    sync_directory(dir);
    Ok(())
}

fn load(
    dir: &Path,
    generation: &str,
    public_key: &str,
    verify_binary: bool,
) -> Result<Manifest, String> {
    let slot = dir.join(generation);
    if !directory(&slot)? {
        return Err("Missing module generation".into());
    }
    let header = read_small(&slot.join("header"), MAX_HEADER)?;
    if sha256(&header) != generation {
        return Err("Installed module header changed".into());
    }
    let manifest = verify_header(&header, public_key)?;
    if dir.file_name() != Some(manifest.id.as_ref()) {
        return Err("Installed module ID does not match".into());
    }
    if verify_binary {
        let path = slot.join("module");
        if !file_exists(&path)? {
            return Err("Missing module executable".into());
        }
        let mut file = File::open(path).map_err(io_err)?;
        #[cfg(unix)]
        if file.metadata().map_err(io_err)?.mode() & 0o7777 != 0o500 {
            return Err("Invalid module executable permissions".into());
        }
        let mut digest = Sha256::new();
        let mut buffer = vec![0; BLOCK];
        let mut size = 0;
        loop {
            let count = file.read(&mut buffer).map_err(io_err)?;
            if count == 0 {
                break;
            }
            size += count;
            if size > MAX_PACKAGE - header.len() {
                return Err("Invalid module executable size".into());
            }
            digest.update(&buffer[..count]);
        }
        if size == 0 || digest.finalize()[..] != header[12..PREFIX] {
            return Err("Installed module checksum mismatch".into());
        }
    }
    Ok(manifest)
}

fn installed(dir: &Path, state: &State, verify_binary: bool) -> Result<Installed, String> {
    let current = state.current.as_deref().ok_or("Module is not installed")?;
    let manifest = load(dir, current, &state.public_key, verify_binary)?;
    // A damaged rollback copy must not take the working generation offline.
    let previous = state
        .previous
        .as_deref()
        .and_then(|s| load(dir, s, &state.public_key, false).ok());
    Ok(Installed {
        manifest,
        enabled: state.enabled,
        public_key: state.public_key.clone(),
        previous,
    })
}

fn stage(
    dir: &Path,
    generation: &str,
    package: &Verified<'_>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let destination = dir.join(generation);
    let tmp = tempfile::Builder::new()
        .prefix(".jde-stage-")
        .tempdir_in(dir)
        .map_err(io_err)?;
    for (name, bytes) in [("header", package.header), ("module", package.executable)] {
        let mut open = OpenOptions::new();
        open.create_new(true).write(true);
        #[cfg(unix)]
        open.mode(if name == "module" { 0o500 } else { 0o400 });
        let mut file = open.open(tmp.path().join(name)).map_err(io_err)?;
        for chunk in bytes.chunks(BLOCK) {
            check_cancel(cancel)?;
            file.write_all(chunk).map_err(io_err)?;
        }
        file.sync_all().map_err(io_err)?;
    }
    sync_directory(tmp.path());
    check_cancel(cancel)?;
    fs::rename(tmp.path(), destination).map_err(io_err)?;
    sync_directory(dir);
    Ok(())
}

// Only remove module-owned directories, never follow a link at the slot.
fn prune(dir: &Path, keep: &State) -> Result<(), String> {
    for item in fs::read_dir(dir).map_err(io_err)? {
        let item = item.map_err(io_err)?;
        let name = item.file_name();
        let Some(name) = name.to_str() else { continue };
        if (is_generation(name) || name.starts_with(".jde-stage-"))
            && keep.current.as_deref() != Some(name)
            && keep.previous.as_deref() != Some(name)
            && directory(&item.path())?
        {
            fs::remove_dir_all(item.path()).map_err(io_err)?;
        }
    }
    Ok(())
}

impl Store {
    /// The caller selects the profile root. Never use a workspace-provided path.
    pub fn new(root: PathBuf, jde_version: String) -> Self {
        Self { root, jde_version }
    }

    pub(crate) fn supports(&self, manifest: &Manifest) -> bool {
        compatible(manifest, &self.jde_version).is_ok()
    }

    pub fn inspect(&self, bytes: &[u8], trusted_key: &str) -> Result<Manifest, String> {
        Ok(verify(
            bytes,
            trusted_key,
            &self.jde_version,
            &AtomicBool::new(false),
        )?
        .manifest)
    }

    fn packages(&self) -> PathBuf {
        self.root.join("packages")
    }

    fn lock(&self) -> Result<crate::FileLock, String> {
        ensure_dir(&self.root)?;
        let path = self.root.join("store.lock");
        file_exists(&path)?;
        let mut options = OpenOptions::new();
        options.create(true).read(true).write(true);
        #[cfg(unix)]
        options.mode(0o600);
        let lock = options.open(&path).map_err(io_err)?;
        lock.lock().map_err(io_err)?;
        let lock = crate::FileLock(lock);
        ensure_dir(&self.packages())?;
        Ok(lock)
    }

    /// Reading manifests never starts a module or reads the executable.
    pub fn list(&self) -> Result<Vec<Installed>, String> {
        if !directory(&self.root)? || !directory(&self.packages())? {
            return Ok(vec![]);
        }
        let _guard = self.lock()?;
        let mut result = vec![];
        for entry in fs::read_dir(self.packages()).map_err(io_err)? {
            let item = entry.map_err(io_err)?;
            if let Some(id) = item.file_name().to_str()
                && valid_id(id)
                && let Some(state) = read_state(&item.path())?
                && state.current.is_some()
            {
                result.push(installed(&item.path(), &state, false)?);
            }
        }
        result.sort_unstable_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        Ok(result)
    }

    /// Installs and updates use the same transaction. Updates cannot change
    /// publisher, cross a semver downgrade, or silently expand permissions.
    pub fn install(
        &self,
        bytes: &[u8],
        trusted_key: &str,
        approved: &[Permission],
        cancel: &AtomicBool,
    ) -> Result<Installed, String> {
        let package = verify(bytes, trusted_key, &self.jde_version, cancel)?;
        let key = hex(&decode::<32>(trusted_key)?);
        let dir = self.packages().join(&package.manifest.id);
        let _guard = self.lock()?;
        check_cancel(cancel)?;
        let old = read_state(&dir)?;
        if old.as_ref().is_some_and(|s| s.public_key != key) {
            return Err("Publisher key differs from the profile pin".into());
        }
        let previous = old.as_ref().and_then(|s| s.current.clone());
        let prior = previous
            .as_deref()
            .map(|s| load(&dir, s, &key, false))
            .transpose()?;
        if let Some(prior) = &prior {
            let parse =
                |m: &Manifest| Version::parse(&m.version).map_err(|_| "Invalid module version");
            if !parse(&package.manifest)?
                .cmp_precedence(&parse(prior)?)
                .is_gt()
            {
                return Err("An update must have a newer version".into());
            }
        }
        check_grants(prior.as_ref(), &package.manifest, approved)?;
        ensure_dir(&dir)?;
        let generation = sha256(package.header);
        let state = State {
            enabled: old
                .as_ref()
                .is_none_or(|s| s.current.is_none() || s.enabled),
            public_key: key.clone(),
            current: Some(generation.clone()),
            previous,
        };
        // A previous rollback or interrupted install can leave an intact slot.
        // Verify bytes on disk in either case, and only undo our own writes.
        let destination = dir.join(&generation);
        let created = !directory(&destination)?;
        if created {
            stage(&dir, &generation, &package, cancel)?;
        }
        let outcome =
            load(&dir, &generation, &key, true).and_then(|_| commit(&dir, &state, Some(cancel)));
        if let Err(e) = outcome {
            if created {
                let _ = fs::remove_dir_all(destination);
            }
            return Err(e);
        }
        // Unreferenced slots never count as installed. Cleanup is retryable.
        let _ = prune(&dir, &state);
        Ok(Installed {
            manifest: package.manifest,
            enabled: state.enabled,
            public_key: key,
            previous: prior,
        })
    }

    pub fn rollback(&self, id: &str, approved: &[Permission]) -> Result<Installed, String> {
        check_id(id)?;
        let _guard = self.lock()?;
        let dir = self.packages().join(id);
        let mut state = active(&dir)?;
        let target = state
            .previous
            .as_deref()
            .ok_or("No rollback version available")?;
        let next = load(&dir, target, &state.public_key, true)?;
        compatible(&next, &self.jde_version)?;
        let current = state
            .current
            .as_deref()
            .and_then(|s| load(&dir, s, &state.public_key, false).ok());
        check_grants(current.as_ref(), &next, approved)?;
        std::mem::swap(&mut state.current, &mut state.previous);
        commit(&dir, &state, None)?;
        Ok(Installed {
            manifest: next,
            enabled: state.enabled,
            public_key: state.public_key,
            previous: current,
        })
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        check_id(id)?;
        let _guard = self.lock()?;
        let dir = self.packages().join(id);
        let mut state = active(&dir)?;
        if enabled {
            compatible(&installed(&dir, &state, true)?.manifest, &self.jde_version)?;
        }
        state.enabled = enabled;
        commit(&dir, &state, None)
    }

    /// Retrieve only a currently enabled and compatible executable. Always
    /// recheck the signed manifest and payload immediately before launch.
    pub fn executable(&self, id: &str) -> Result<(Installed, PathBuf), String> {
        check_id(id)?;
        let _guard = self.lock()?;
        let dir = self.packages().join(id);
        let state = active(&dir)?;
        if !state.enabled {
            return Err("Module is disabled".into());
        }
        let module = installed(&dir, &state, true)?;
        compatible(&module.manifest, &self.jde_version)?;
        let generation = state.current.as_deref().ok_or("Module is not installed")?;
        Ok((module, dir.join(generation).join("module")))
    }

    /// Disable the executable first. Keep its publisher pin until any
    /// requested purge completes, including when a previous cleanup failed.
    pub fn remove(&self, id: &str, purge: bool) -> Result<(), String> {
        check_id(id)?;
        let _guard = self.lock()?;
        let dir = self.packages().join(id);
        let mut state = read_state(&dir)?.ok_or("Module is not installed")?;
        let data = self.root.join("data");
        let settings = self.root.join("settings");
        let data_path = data.join(id);
        let settings_path = settings.join(format!("{id}.json"));
        let delete_data = purge && directory(&data)? && directory(&data_path)?;
        let delete_settings = purge && directory(&settings)? && file_exists(&settings_path)?;
        state.enabled = false;
        state.current = None;
        state.previous = None;
        commit(&dir, &state, None)?;
        prune(&dir, &state)?;
        if delete_data {
            fs::remove_dir_all(data_path).map_err(io_err)?;
        }
        if delete_settings {
            fs::remove_file(settings_path).map_err(io_err)?;
        }
        if purge {
            fs::remove_file(dir.join("state.json")).map_err(io_err)?;
            sync_directory(&dir);
        }
        Ok(())
    }
}
