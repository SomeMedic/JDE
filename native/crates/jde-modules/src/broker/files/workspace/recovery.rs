//! Host-only recovery. No module request can enumerate or transfer workspaces.
//! A confirmation covers one profile, source revision, destination and publisher.
//! Neither path nor publisher changes ever cause an automatic fallback on load.
use super::super::{CONFLICT, DENIED, FAILED, INVALID_PATH, Reply, read, regular, sha256, write};
use super::{Binding, CheckedJson, Document, INVALID_DATA, MAX_ENVELOPE};
use crate::{FileLock, Installed, Manager};
use rustix::fs::{self, Dir, Mode, OFlags};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[cfg(test)]
mod tests;

const COPY_LIMIT: usize = MAX_ENVELOPE + 1024;
static ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub struct WorkspaceRecovery {
    /// Public key of the currently installed recipient.
    pub publisher: String,
    /// Only populated for one unambiguous match against this canonical project.
    pub same_project: Option<WorkspaceCandidate>,
}

#[derive(Clone, Debug)]
pub struct WorkspaceCandidate {
    pub publisher: String,
    pub revision: u64,
    recipient: String,
    source: String,
    confirmation: String,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceSource {
    pub source: String,
    pub bytes: u64,
    pub modified_unix: u64,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceExport {
    pub path: PathBuf,
    pub project: PathBuf,
    pub publisher: String,
    pub revision: u64,
    pub confirmation: String,
}

/// Link counts reflect enabled recipients, not remote reachability. Recovery
/// never opens links, launches modules, contacts a server or reads credentials.
#[derive(Debug, Serialize)]
pub struct WorkspaceRestored {
    pub revision: u64,
    pub restored_links: usize,
    pub unavailable_links: usize,
}

fn supported(module: &str) -> bool {
    matches!(module, "jde.mission" | "jde.horizon" | "jde.cassini")
}

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

// Remember only public keys in this module's private profile directory. The
// empty marker is a lookup hint, never a trust pin. Old documents and filenames
// are byte-compatible and no project path is written to the index.
pub(super) fn remember_publisher(dir: &File, module: &str, publisher: &str) {
    if supported(module) && digest(publisher) {
        let _ = fs::openat(
            dir,
            format!("publisher-{publisher}.hint"),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        );
    }
}

struct Destination<'a> {
    binding: Binding,
    module: &'a str,
    publisher: String,
    profile: String,
    installed: Vec<Installed>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    profile: String,
    module: String,
    source: String,
    target: String,
    publisher: String,
    document: Document,
}

impl Snapshot {
    fn bytes(&self) -> Reply<Vec<u8>> {
        serde_json::to_vec(self).map_err(|_| FAILED.into())
    }
}

impl<'a> Destination<'a> {
    fn open(manager: &Manager, module: &'a str, project: &Path, trusted: bool) -> Reply<Self> {
        if !trusted || !supported(module) {
            return Err(DENIED.into());
        }
        let installed = manager.installed()?;
        let current = installed
            .iter()
            .find(|m| m.enabled && m.manifest.id == module)
            .ok_or(DENIED)?;
        let publisher = current.public_key.clone();
        let root = manager.profile_root();
        let binding = Binding::open(
            root,
            module,
            &publisher,
            Some(project),
            trusted,
            &current.manifest.permissions,
        )?;
        let profile = sha256(
            root.canonicalize()
                .map_err(|_| INVALID_PATH)?
                .as_os_str()
                .as_encoded_bytes(),
        );
        Ok(Self {
            binding,
            module,
            publisher,
            profile,
            installed,
        })
    }

    fn lock(&self) -> Reply<FileLock<&File>> {
        self.binding.dir.try_lock().map_err(|_| "busy")?;
        Ok(FileLock(&self.binding.dir))
    }

    fn names(&self) -> Reply<Dir> {
        Dir::read_from(&self.binding.dir).map_err(|_| FAILED.into())
    }

    fn source<'b>(&self, name: &'b str) -> Option<&'b str> {
        let hash = name.strip_prefix("workspace-")?.strip_suffix(".json")?;
        (name != self.binding.key && digest(hash)).then_some(hash)
    }

    fn snapshot(&self, source: &str) -> Reply<Snapshot> {
        if !digest(source) {
            return Err(INVALID_PATH.into());
        }
        let name = format!("workspace-{source}.json");
        if name == self.binding.key {
            return Err(CONFLICT.into());
        }
        let document = Document::read_at(&self.binding.dir, &name)?;
        if document.revision == 0
            || document.revision == u64::MAX
            || document.text.bytes().any(|b| b < 0x20)
        {
            return Err(INVALID_DATA.into());
        }
        serde_json::from_str::<CheckedJson>(&document.text).map_err(|_| INVALID_DATA)?;
        Ok(Snapshot {
            version: 1,
            profile: self.profile.clone(),
            module: self.module.into(),
            source: source.into(),
            target: self.binding.key.clone(),
            publisher: self.publisher.clone(),
            document,
        })
    }

    // Rebuild the exported bytes from this profile under the same lock as
    // normal saves. A modified copy, stale revision, moved target, or new
    // recipient needs a fresh review. Never accept arbitrary imported JSON.
    fn apply(&self, source: &str, confirmation: &str) -> Reply<WorkspaceRestored> {
        let snapshot = self.snapshot(source)?;
        if sha256(&snapshot.bytes()?) != confirmation {
            return Err(CONFLICT.into());
        }
        let doc = snapshot.document;
        let result = link_summary(self.module, &doc, &self.installed)?;
        let bytes = serde_json::to_vec(&doc).map_err(|_| FAILED)?;
        // write(..., None) uses a staged, synced, mode-0600 file and
        // RENAME_NOREPLACE. A competing writer cannot be displaced.
        write(&self.binding.dir, &self.binding.key, &bytes, None, &ACTIVE)?;
        remember_publisher(&self.binding.dir, self.module, &self.publisher);
        Ok(result)
    }
}

impl Manager {
    fn recovery_lease(&self, module: &str, trusted: bool) -> Reply<FileLock> {
        if !trusted || !supported(module) {
            return Err(DENIED.into());
        }
        self.lease(module, false)
    }

    /// Check only on a host worker. Ignore unrelated projects' contents and
    /// return no candidate when the previous publisher cannot be identified.
    pub fn workspace_recovery(
        &self,
        module: &str,
        project: &Path,
        trusted: bool,
    ) -> Reply<Option<WorkspaceRecovery>> {
        if !trusted || !supported(module) || !self.root.join("data").join(module).is_dir() {
            return Ok(None);
        }
        let dest = Destination::open(self, module, project, trusted)?;
        let binding = &dest.binding;
        if regular(&binding.dir, &binding.key)?.is_some() {
            return Ok(None);
        }
        let mut other = false;
        let mut publishers = BTreeSet::new();
        for entry in dest.names()? {
            let item = entry.map_err(|_| FAILED)?;
            let Ok(name) = item.file_name().to_str() else {
                continue;
            };
            if !other && dest.source(name).is_some() && regular(&binding.dir, name)?.is_some() {
                other = true;
            }
            if let Some(key) = name
                .strip_prefix("publisher-")
                .and_then(|n| n.strip_suffix(".hint"))
                && digest(key)
            {
                publishers.insert(key.to_owned());
            }
        }
        if !other {
            return Ok(None);
        }
        // Profiles predating the hints may still have the key in another
        // installed package or a catalog. There is no network lookup.
        publishers.extend(dest.installed.iter().map(|m| m.public_key.clone()));
        publishers.extend(self.sources()?.into_iter().map(|(_, key)| key));
        publishers.remove(&dest.publisher);
        let mut same_project = None;
        for publisher in publishers {
            let name = Binding::key(&publisher, &binding.project);
            if regular(&binding.dir, &name)?.is_none() {
                continue;
            }
            if same_project.is_some() {
                same_project = None;
                break;
            }
            let source = dest.source(&name).ok_or(INVALID_DATA)?;
            let snapshot = dest.snapshot(source)?;
            same_project = Some(WorkspaceCandidate {
                publisher,
                revision: snapshot.document.revision,
                recipient: dest.publisher.clone(),
                source: source.into(),
                confirmation: sha256(&snapshot.bytes()?),
            });
        }
        Ok(Some(WorkspaceRecovery {
            publisher: dest.publisher,
            same_project,
        }))
    }

    /// Call only after the user explicitly approves the displayed source
    /// revision and recipient. Never expose the candidate to a module.
    pub fn restore_workspace(
        &self,
        module: &str,
        project: &Path,
        trusted: bool,
        candidate: &WorkspaceCandidate,
    ) -> Reply<WorkspaceRestored> {
        let _lease = self.recovery_lease(module, trusted)?;
        let dest = Destination::open(self, module, project, trusted)?;
        // The confirmation may have been open while the package changed.
        // Re-check the recipient under the install lease, before reading data.
        if dest.publisher != candidate.recipient {
            return Err(CONFLICT.into());
        }
        let _lock = dest.lock()?;
        let name = Binding::key(&candidate.publisher, &dest.binding.project);
        if dest.source(&name) != Some(candidate.source.as_str()) {
            return Err(CONFLICT.into());
        }
        dest.apply(&candidate.source, &candidate.confirmation)
    }

    /// Explicit owner operation for relocated projects and unknown old keys.
    /// List file identities and metadata only, never raw project contents.
    pub fn workspace_list(
        &self,
        module: &str,
        project: &Path,
        trusted: bool,
    ) -> Reply<Vec<WorkspaceSource>> {
        let dest = Destination::open(self, module, project, trusted)?;
        let mut list = Vec::new();
        for entry in dest.names()? {
            let item = entry.map_err(|_| FAILED)?;
            let Ok(name) = item.file_name().to_str() else {
                continue;
            };
            let Some(source) = dest.source(name) else {
                continue;
            };
            let Some(file) = regular(&dest.binding.dir, name)? else {
                continue;
            };
            let meta = file.metadata().map_err(|_| FAILED)?;
            let modified_unix = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .unwrap_or_default()
                .as_secs();
            list.push(WorkspaceSource {
                source: source.into(),
                bytes: meta.len(),
                modified_unix,
            });
        }
        list.sort_unstable_by(|a, b| {
            b.modified_unix
                .cmp(&a.modified_unix)
                .then(a.source.cmp(&b.source))
        });
        Ok(list)
    }

    /// Leave a reviewable, private copy inside this module's own profile.
    /// The caller cannot select a path in a project or another profile.
    pub fn workspace_export(
        &self,
        module: &str,
        project: &Path,
        trusted: bool,
        source: &str,
    ) -> Reply<WorkspaceExport> {
        let _lease = self.recovery_lease(module, trusted)?;
        let dest = Destination::open(self, module, project, trusted)?;
        let _lock = dest.lock()?;
        let copy = dest.snapshot(source)?;
        let bytes = copy.bytes()?;
        let confirmation = sha256(&bytes);
        let name = format!("recovery-{confirmation}.json");
        let dir = &dest.binding.dir;
        if regular(dir, &name)?.is_none() {
            write(dir, &name, &bytes, None, &ACTIVE)?;
        }
        if read(dir, &name, COPY_LIMIT)? != bytes {
            return Err(INVALID_DATA.into());
        }
        Ok(WorkspaceExport {
            path: self.root.join("data").join(module).join(name),
            project: dest.binding.project.clone(),
            publisher: copy.publisher,
            revision: copy.document.revision,
            confirmation,
        })
    }

    /// Import exactly the reviewed snapshot. Source and export stay untouched.
    pub fn workspace_import(
        &self,
        module: &str,
        project: &Path,
        trusted: bool,
        confirmation: &str,
    ) -> Reply<WorkspaceRestored> {
        if !digest(confirmation) {
            return Err("confirmation_required".into());
        }
        let _lease = self.recovery_lease(module, trusted)?;
        let dest = Destination::open(self, module, project, trusted)?;
        let _lock = dest.lock()?;
        let bytes = read(
            &dest.binding.dir,
            &format!("recovery-{confirmation}.json"),
            COPY_LIMIT,
        )?;
        if sha256(&bytes) != confirmation {
            return Err(INVALID_DATA.into());
        }
        let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(|_| INVALID_DATA)?;
        dest.apply(&snapshot.source, confirmation)
    }
}

fn link_summary(module: &str, doc: &Document, installed: &[Installed]) -> Reply<WorkspaceRestored> {
    let mut result = WorkspaceRestored {
        revision: doc.revision,
        restored_links: 0,
        unavailable_links: 0,
    };
    if module != "jde.mission" {
        let input = doc.text.trim_start();
        let expected = if module == "jde.cassini" { '[' } else { '{' };
        if !input.starts_with(expected) {
            return Err(INVALID_DATA.into());
        }
        return Ok(result);
    }

    // Deserialize only the links. The module remains the owner of the full
    // board schema and its validators. All original document bytes survive.
    #[derive(Deserialize)]
    struct Board {
        schema: u64,
        tasks: Vec<Task>,
    }
    #[derive(Deserialize)]
    struct Task {
        #[serde(default)]
        resources: Vec<Resource>,
        branch: String,
        commits: Vec<serde::de::IgnoredAny>,
    }
    #[derive(Deserialize)]
    struct Resource {
        source: String,
    }

    let board: Board = serde_json::from_str(&doc.text).map_err(|_| INVALID_DATA)?;
    if board.schema != 1 || board.tasks.len() > 10_000 {
        return Err(INVALID_DATA.into());
    }
    let mut count = |id: &str, n: usize| {
        if installed.iter().any(|m| m.enabled && m.manifest.id == id) {
            result.restored_links += n;
        } else {
            result.unavailable_links += n;
        }
    };
    for task in board.tasks {
        count(
            "jde.relay",
            task.commits.len() + usize::from(!task.branch.is_empty()),
        );
        for link in task.resources {
            let id = match link.source.as_str() {
                "voyager" => "jde.orbit",
                "apollo" => "jde.relay",
                "kepler" => "jde.strata",
                "hubble" => "jde.nexus",
                "pioneer" => "jde.pioneer",
                "buran" => "jde.buran",
                "horizon" => "jde.horizon",
                "cassini" => "jde.cassini",
                _ => "",
            };
            count(id, 1);
        }
    }
    Ok(result)
}
