//! Invocation-local streaming of one private, revisioned workspace document.
//! The host chooses every path component. No storage files live in the project.
#[cfg(any(test, target_os = "macos"))]
use super::{CONFLICT, FAILED, LIMIT, check_cancel, replace_locked};
use super::{DENIED, INVALID_PATH, Reply, contents, module_dir, regular, sha256};
#[cfg(any(test, target_os = "macos"))]
use crate::broker::INVALID;
use crate::broker::id;
#[cfg(any(test, target_os = "macos"))]
use jde_module_sdk::WORKSPACE_CHUNK;
use jde_module_sdk::{MAX_WORKSPACE_STATE, Permission};
use serde::{Deserialize, Serialize};
#[cfg(any(test, target_os = "macos"))]
use serde_json::{Value, json};
use std::fs::File;
use std::path::{Path, PathBuf};
#[cfg(any(test, target_os = "macos"))]
use std::sync::atomic::AtomicBool;

pub(crate) mod recovery;

const INVALID_DATA: &str = "invalid_data";
const MAX_ENVELOPE: usize = MAX_WORKSPACE_STATE * 2 + 256;

// Walk nested values with the same JSON reader as the SDK, without materializing
// potentially millions of small array elements in the editor. IgnoredAny would
// skip validation of number ranges, surrogate pairs and the recursion limit.
struct CheckedJson;

impl<'de> Deserialize<'de> for CheckedJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> serde::de::Visitor<'de> for CheckedJson {
    type Value = Self;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<Self, Self>()?.is_some() {}
        Ok(self)
    }
}

// Keep serialized text in the envelope so a fragmented read never parses a
// large untrusted tree in the host or mixes revisions after a concurrent save.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    revision: u64,
    checksum: String,
    text: String,
}

impl Document {
    fn checksum(revision: u64, text: &str) -> String {
        use sha2::{Digest, Sha256};
        let hash = Sha256::new()
            .chain_update(revision.to_le_bytes())
            .chain_update(text.as_bytes())
            .finalize();
        crate::package::hex(&hash)
    }

    #[cfg(any(test, target_os = "macos"))]
    fn read(binding: &Binding) -> Reply<Self> {
        Self::read_at(&binding.dir, &binding.key)
    }

    fn read_at(dir: &File, key: &str) -> Reply<Self> {
        let Some(file) = regular(dir, key)? else {
            return Ok(Self {
                revision: 0,
                checksum: String::new(),
                text: "null".into(),
            });
        };
        let doc: Self =
            serde_json::from_slice(&contents(&file, MAX_ENVELOPE)?).map_err(|_| INVALID_DATA)?;
        if doc.revision == 0
            || doc.text.len() > MAX_WORKSPACE_STATE
            || doc.checksum != Self::checksum(doc.revision, &doc.text)
        {
            return Err(INVALID_DATA.into());
        }
        Ok(doc)
    }
}

struct Binding {
    dir: File,
    key: String,
    project: PathBuf,
}

impl Binding {
    fn key(publisher: &str, project: &Path) -> String {
        let mut identity = publisher.as_bytes().to_vec();
        identity.push(0);
        identity.extend_from_slice(project.as_os_str().as_encoded_bytes());
        format!("workspace-{}.json", sha256(&identity))
    }

    fn open(
        root: &Path,
        module: &str,
        publisher: &str,
        project: Option<&Path>,
        trusted: bool,
        permissions: &[Permission],
    ) -> Reply<Self> {
        if !trusted || project.is_none() {
            return Err("untrusted_project".into());
        }
        if publisher.is_empty()
            || !permissions
                .iter()
                .any(|p| matches!(p, Permission::ReadProject | Permission::ReadDocuments))
        {
            return Err(DENIED.into());
        }
        id(module)?;
        let project = project
            .ok_or(DENIED)?
            .canonicalize()
            .map_err(|_| INVALID_PATH)?;
        let dir = module_dir(root, module)?;
        if !project.is_dir() || project.starts_with(root.canonicalize().map_err(|_| INVALID_PATH)?)
        {
            return Err(INVALID_PATH.into());
        }
        let key = Self::key(publisher, &project);
        Ok(Self { dir, key, project })
    }

    #[cfg(any(test, target_os = "macos"))]
    fn name(&self) -> &str {
        self.project
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.chars().any(char::is_control))
            .unwrap_or("Project")
    }
}

#[cfg(any(test, target_os = "macos"))]
enum Transfer {
    Read { document: Document, cursor: usize },
    Write { revision: u64, text: String },
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) struct WorkspaceStore {
    binding: Reply<Binding>,
    transfer: Option<Transfer>,
}

#[cfg(any(test, target_os = "macos"))]
impl WorkspaceStore {
    pub(crate) fn new(
        root: &Path,
        module: &str,
        publisher: &str,
        project: Option<&Path>,
        trusted: bool,
        permissions: &[Permission],
    ) -> Self {
        let binding = Binding::open(root, module, publisher, project, trusted, permissions);
        if let Ok(binding) = &binding {
            recovery::remember_publisher(&binding.dir, module, publisher);
        }
        Self {
            binding,
            transfer: None,
        }
    }

    pub(crate) fn load(&mut self, offset: usize, cancel: &AtomicBool) -> Reply<Value> {
        let pending = self.transfer.take();
        check_cancel(cancel)?;
        let binding = self.binding.as_ref().map_err(Clone::clone)?;
        let document = match (offset, pending) {
            (0, _) => Document::read(binding)?,
            (_, Some(Transfer::Read { document, cursor })) if offset == cursor => document,
            _ => return Err(CONFLICT.into()),
        };
        let end = document.text.floor_char_boundary(offset + WORKSPACE_CHUNK);
        let last = end == document.text.len();
        let reply = json!({"name":binding.name(), "revision":document.revision,
            "chunk": &document.text[offset..end], "last":last});
        if !last {
            self.transfer = Some(Transfer::Read {
                document,
                cursor: end,
            });
        }
        Ok(reply)
    }

    pub(crate) fn save(
        &mut self,
        revision: u64,
        offset: usize,
        chunk: String,
        last: bool,
        cancel: &AtomicBool,
    ) -> Reply<Value> {
        let pending = self.transfer.take();
        check_cancel(cancel)?;
        let binding = self.binding.as_ref().map_err(Clone::clone)?;
        if chunk.len() > WORKSPACE_CHUNK || offset > MAX_WORKSPACE_STATE - chunk.len() {
            return Err(LIMIT.into());
        }
        if chunk.is_empty() || chunk.bytes().any(|b| b < 0x20) {
            return Err(INVALID.into());
        }
        let text = match (offset, pending) {
            (0, _) => chunk,
            (
                _,
                Some(Transfer::Write {
                    revision: start,
                    mut text,
                }),
            ) if start == revision && offset == text.len() => {
                text.push_str(&chunk);
                text
            }
            _ => return Err(CONFLICT.into()),
        };
        if !last {
            self.transfer = Some(Transfer::Write { revision, text });
            return Ok(Value::Null);
        }
        serde_json::from_str::<CheckedJson>(&text).map_err(|_| INVALID_DATA)?;
        binding.dir.try_lock().map_err(|_| "busy")?;
        let _lock = crate::FileLock(&binding.dir);
        if Document::read(binding)?.revision != revision {
            return Err(CONFLICT.into());
        }
        let revision = revision.checked_add(1).ok_or(LIMIT)?;
        let document = Document {
            revision,
            checksum: Document::checksum(revision, &text),
            text,
        };
        let bytes = serde_json::to_vec(&document).map_err(|_| FAILED)?;
        replace_locked(&binding.dir, &binding.key, &bytes, cancel)?;
        Ok(Value::from(revision))
    }
}

#[cfg(test)]
mod tests;
