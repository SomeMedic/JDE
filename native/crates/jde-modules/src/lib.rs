//! Profile-scoped, signed modules for JDE. Module executables never run in the editor process.
//! The blocking API is for workers. No network, disk or process operations belong in a GPUI render.
#![forbid(unsafe_code)]

mod document_paths;
pub use catalog::Entry;
pub use document_paths::is_document_path;
pub use jde_module_sdk::{Command, Manifest, Permission, Setting, Surface, Text, valid_id};
pub use package::Installed;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(unix)]
pub mod broker;
#[cfg(unix)]
pub use broker::{
    WorkspaceCandidate, WorkspaceExport, WorkspaceRecovery, WorkspaceRestored, WorkspaceSource,
};
pub mod catalog;
pub mod package;
mod runtime;
#[cfg(test)]
mod tests;

/// An input channel is valid only for the job which opened it. Keeping a tab alive
/// cannot keep the process pipes open after the invocation ends.
#[derive(Clone, Debug, Default)]
pub struct ViewInput(std::sync::Weak<std::sync::mpsc::SyncSender<jde_module_sdk::HostFrame>>);

impl ViewInput {
    pub fn send(&self, message: Value) -> Result<()> {
        if !message.is_object()
            || serde_json::to_vec(&message)
                .map_err(|_| "invalid_frame")?
                .len()
                > 900 * 1024
        {
            return Err("invalid_frame".into());
        }
        self.0
            .upgrade()
            .ok_or("view_closed")?
            .try_send(jde_module_sdk::HostFrame::Input { message })
            .map_err(|_| "view_busy".into())
    }
}

/// Plain text events in the requested display language. Never write these events to logs.
#[derive(Clone, Debug)]
pub enum Event {
    OpenView {
        module: String,
        title: String,
        html: String,
        input: ViewInput,
        reply: std::sync::mpsc::SyncSender<Result<()>>,
    },
    PostMessage {
        message: Value,
        reply: std::sync::mpsc::SyncSender<Result<()>>,
    },
    Progress {
        percent: u8,
        message: String,
    },
    /// Empty items request text. Drop the sender or send None to dismiss the prompt.
    Prompt {
        module: String,
        label: String,
        items: Vec<String>,
        reply: std::sync::mpsc::SyncSender<Option<String>>,
    },
}

/// One manager per user-data profile. Its root never comes from project configuration.
#[derive(Clone)]
pub struct Manager {
    root: PathBuf,
    store: package::Store,
}

type Result<T> = std::result::Result<T, String>;

#[derive(Debug)]
struct FileLock<F: std::borrow::Borrow<File> = File>(F);

impl<F: std::borrow::Borrow<File>> Drop for FileLock<F> {
    fn drop(&mut self) {
        // A concurrent process spawn can inherit this open file description
        // before exec closes its descriptor. Closing our File alone would leave
        // the lock held by that copy after this transaction has finished.
        let _ = self.0.borrow().unlock();
    }
}

impl Manager {
    pub fn new(root: PathBuf, jde_version: String) -> Self {
        Self {
            store: package::Store::new(root.clone(), jde_version),
            root,
        }
    }

    pub fn profile_root(&self) -> &Path {
        &self.root
    }

    pub fn sources(&self) -> Result<Vec<(String, String)>> {
        catalog::sources(&self.root)
    }

    pub fn add_catalog(&self, source: &str, key: &str) -> Result<()> {
        catalog::add_catalog(&self.root, source, key)
    }

    pub fn remove_catalog(&self, source: &str) -> Result<()> {
        catalog::remove_catalog(&self.root, source)
    }

    pub fn catalog(&self, cancel: &AtomicBool) -> Result<Vec<Entry>> {
        let mut entries = catalog::list(&self.root, cancel)?;
        entries.retain(|entry| self.store.supports(&entry.manifest));
        Ok(entries)
    }

    pub fn catalog_with_errors(&self, cancel: &AtomicBool) -> Result<(Vec<Entry>, usize)> {
        let (mut entries, errors) = catalog::list_with_errors(&self.root, cancel)?;
        entries.retain(|entry| self.store.supports(&entry.manifest));
        Ok((entries, errors))
    }

    pub fn installed(&self) -> Result<Vec<Installed>> {
        self.store.list()
    }

    pub fn install(
        &self,
        entry: &Entry,
        approved: &[Permission],
        cancel: &AtomicBool,
    ) -> Result<Installed> {
        if entry.root != self.root {
            return Err("wrong_profile".into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        let bytes = catalog::fetch(entry, cancel)?;
        if self.store.inspect(&bytes, &entry.public_key)? != entry.manifest {
            return Err("catalog_mismatch".into());
        }
        let _guard = self.lease(&entry.manifest.id, false)?;
        self.store
            .install(&bytes, &entry.public_key, approved, cancel)
    }

    pub fn rollback(&self, id: &str, approved: &[Permission]) -> Result<Installed> {
        let _guard = self.lease(id, false)?;
        self.store.rollback(id, approved)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let _guard = self.lease(id, !enabled)?;
        self.store.set_enabled(id, enabled)
    }

    pub fn remove(&self, id: &str, purge: bool) -> Result<()> {
        let _guard = self.lease(id, true)?;
        #[cfg(unix)]
        if purge {
            broker::purge_connections(&self.root, id)?;
            broker::purge_secrets(&self.root, id)?;
        }
        self.store.remove(id, purge)
    }

    fn manifest(&self, id: &str) -> Result<Manifest> {
        self.installed()?
            .into_iter()
            .find(|item| item.manifest.id == id)
            .map(|item| item.manifest)
            .ok_or_else(|| "unknown_module".into())
    }

    pub fn settings(&self, id: &str) -> Result<Value> {
        self.effective_settings(&self.manifest(id)?)
    }

    pub fn set_setting(&self, id: &str, key: &str, value: Value) -> Result<()> {
        let _guard = self.lease(id, false)?;
        let manifest = self.manifest(id)?;
        let Some(setting) = manifest.settings.iter().find(|s| s.id == key) else {
            return Err("unknown_setting".into());
        };
        if !value.is_null() && !valid_value(&setting.default, &value) {
            return Err("invalid_setting".into());
        }
        let dir = self.root.join("settings");
        private_dir(&dir)?;
        let mut stored = self.overrides(id)?;
        if value.is_null() {
            stored.remove(key);
        } else {
            stored.insert(key.to_owned(), value);
        }
        let data = serde_json::to_vec(&stored).map_err(|_| "invalid_settings")?;
        if data.len() > SETTINGS_LIMIT {
            return Err("settings_too_large".into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| "settings_unavailable")?;
        tmp.write_all(&data)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|_| "settings_write_failed")?;
        tmp.persist(dir.join(format!("{id}.json")))
            .map_err(|_| "settings_write_failed")?;
        Ok(())
    }

    fn overrides(&self, id: &str) -> Result<serde_json::Map<String, Value>> {
        let dir = self.root.join("settings");
        let file = dir.join(format!("{id}.json"));
        if dir.is_symlink() || file.is_symlink() {
            return Err("invalid_settings".into());
        }
        match fs::symlink_metadata(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
            Ok(m) if m.is_file() && m.len() <= SETTINGS_LIMIT as u64 => (),
            _ => return Err("invalid_settings".into()),
        }
        let mut data = Vec::new();
        File::open(file)
            .and_then(|f| f.take(SETTINGS_LIMIT as u64 + 1).read_to_end(&mut data))
            .map_err(|_| "settings_unavailable")?;
        serde_json::from_slice(&data).map_err(|_| "invalid_settings".into())
    }

    // Unknown keys survive rollback but are never sent to code that did not declare them.
    fn effective_settings(&self, manifest: &Manifest) -> Result<Value> {
        let mut stored = self.overrides(&manifest.id)?;
        Ok(Value::Object(
            manifest
                .settings
                .iter()
                .map(|setting| {
                    let value = stored
                        .remove(&setting.id)
                        .filter(|v| valid_value(&setting.default, v))
                        .unwrap_or_else(|| setting.default.clone());
                    (setting.id.clone(), value)
                })
                .collect(),
        ))
    }

    /// The caller owns consent and the workspace trust snapshot. Cancel when either changes.
    /// No implicit retry, even when the child exits before returning a result.
    pub fn invoke(
        &self,
        id: &str,
        command: &str,
        args: Value,
        project: Option<&Path>,
        trusted: bool,
        ru: bool,
        cancel: &AtomicBool,
        events: &mut dyn FnMut(Event),
    ) -> Result<Value> {
        runtime::Session::new(self, project, trusted, ru, events).run(id, command, args, cancel)
    }

    fn stop_file(&self, id: &str) -> PathBuf {
        self.root.join("running").join(format!("{id}.stop"))
    }

    // A module has a single owner across windows and CLI processes. Different modules may run
    // concurrently. A process crash releases its OS lock automatically. Never unlink the lock.
    fn lease(&self, id: &str, stop: bool) -> Result<FileLock> {
        if !valid_id(id) {
            return Err("invalid_id".into());
        }
        private_dir(&self.root)?;
        let dir = self.root.join("running");
        private_dir(&dir)?;
        let lock = dir.join(format!("{id}.lock"));
        if lock.is_symlink() {
            return Err("invalid_lock".into());
        }
        let guard = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock)
            .map_err(|_| "lock_failed")?;
        let marker = self.stop_file(id);
        let start = Instant::now();
        loop {
            match guard.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock)
                    if stop && start.elapsed() < Duration::from_secs(5) =>
                {
                    if let Err(e) = File::create_new(&marker)
                        && e.kind() != std::io::ErrorKind::AlreadyExists
                    {
                        return Err("stop_failed".into());
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(std::fs::TryLockError::WouldBlock) => return Err("module_busy".into()),
                Err(_) => return Err("lock_failed".into()),
            }
        }
        let guard = FileLock(guard);
        if let Err(e) = fs::remove_file(marker)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err("invalid_lock".into());
        }
        Ok(guard)
    }
}

const SETTINGS_LIMIT: usize = 64 * 1024;
fn valid_value(default: &Value, v: &Value) -> bool {
    matches!(
        (default, v),
        (Value::Bool(_), Value::Bool(_)) | (Value::Number(_), Value::Number(_))
    ) || (default.is_string()
        && v.as_str()
            .is_some_and(|s| s.len() <= 4096 && !s.contains('\0')))
}
fn private_dir(path: &Path) -> Result<()> {
    if path.is_symlink() {
        return Err("invalid_directory".into());
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(true)
        .create(path)
        .map_err(|_| "invalid_directory".into())
}

#[cfg(test)]
#[test]
fn default_view_input_is_closed_and_carries_no_process_authority() {
    assert_eq!(
        ViewInput::default().send(serde_json::json!({"action":"probe"})),
        Err("view_closed".into())
    );
}
