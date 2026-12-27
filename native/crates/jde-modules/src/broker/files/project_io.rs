//! Invocation-scoped, descriptor-relative binary transfers for trusted projects.
//! Only the worker holds file handles. Never trust a module-supplied staging path.
use super::{
    CONFLICT, DENIED, FAILED, INVALID_PATH, LIMIT, Reply, check_cancel, parent, regular, same_file,
    subdir, temporary,
};
use crate::broker::INVALID;
use base64::{Engine, engine::general_purpose::STANDARD};
use jde_module_sdk::Permission;
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, RenameFlags};
use rustix::io::Errno;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const CHUNK: usize = 64 * 1024;
const MAX_STAGES: usize = 8;
const MAX_ENTRIES: usize = 4096;

struct Root {
    dir: File,
    private: File,
}

impl Root {
    fn open(root: &Path, project: &Path) -> Reply<Self> {
        // Pin both identities before the child can request a path. A later project
        // rename must never redirect a transfer to the replacement directory.
        let (dir, _) = parent(root, project, "leaf")?;
        let private = super::directory(root)?;
        Ok(Self { dir, private })
    }

    fn dir(&self, path: &str) -> Reply<File> {
        let mut dir = subdir(&self.dir, ".")?;
        if !path.is_empty() {
            for part in path.split('/') {
                dir = subdir(&dir, part)?;
                if same_file(&dir, ".", &self.private) {
                    return Err(DENIED.into());
                }
            }
        }
        Ok(dir)
    }

    fn list(&self, path: &str, cancel: &AtomicBool) -> Reply<Value> {
        let dir = self.dir(path)?;
        let mut rows = Vec::new();
        for item in Dir::read_from(&dir).map_err(|_| FAILED)? {
            check_cancel(cancel)?;
            let item = item.map_err(|_| FAILED)?;
            let Ok(name) = item.file_name().to_str() else {
                continue;
            };
            if !allowed(name) {
                continue;
            }
            let stat = match fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(Errno::NOENT) => continue,
                Err(_) => return Err(FAILED.into()),
            };
            let is_dir = match FileType::from_raw_mode(stat.st_mode as _) {
                FileType::Directory if !same_file(&dir, name, &self.private) => true,
                FileType::RegularFile if stat.st_nlink == 1 => false,
                _ => continue,
            };
            if rows.len() >= MAX_ENTRIES {
                return Err(LIMIT.into());
            }
            rows.push(json!({
                "name": name, "dir": is_dir, "size": if is_dir { 0 } else { stat.st_size },
                "mtime": stat.st_mtime
            }));
        }
        Ok(Value::Array(rows))
    }
}

fn allowed(name: &str) -> bool {
    if name.len() > 255 || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "" | "."
            | ".."
            | ".git"
            | ".ssh"
            | ".gnupg"
            | ".aws"
            | ".kube"
            | ".netrc"
            | ".npmrc"
            | ".pypirc"
            | ".env"
            | "id_rsa"
            | "id_dsa"
            | "id_ecdsa"
            | "id_ed25519"
    ) && !lower.starts_with(".env.")
        && !lower.starts_with(".jde-module-")
        && !lower.ends_with(".pem")
        && !lower.ends_with(".key")
}

struct Stage {
    dir: File,
    temp: String,
    file: File,
    offset: u64,
}

impl Drop for Stage {
    fn drop(&mut self) {
        if same_file(&self.dir, &self.temp, &self.file) {
            let _ = fs::unlinkat(&self.dir, self.temp.as_str(), AtFlags::empty());
        }
    }
}

impl Stage {
    fn new(dir: File, name: &str) -> Reply<Self> {
        if !matches!(
            fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW),
            Err(Errno::NOENT)
        ) {
            return Err(CONFLICT.into());
        }
        let (temp, file) = temporary(&dir)?;
        Ok(Self {
            dir,
            temp,
            file,
            offset: 0,
        })
    }

    fn check(&self) -> Reply<()> {
        let meta = self.file.metadata().map_err(|_| FAILED)?;
        if meta.nlink() != 1
            || meta.len() != self.offset
            || !same_file(&self.dir, &self.temp, &self.file)
        {
            return Err(CONFLICT.into());
        }
        Ok(())
    }

    fn commit(self, name: &str, cancel: &AtomicBool) -> Reply<()> {
        self.file.sync_all().map_err(|_| FAILED)?;
        self.check()?;
        check_cancel(cancel)?;
        fs::renameat_with(
            &self.dir,
            self.temp.as_str(),
            &self.dir,
            name,
            RenameFlags::NOREPLACE,
        )
        .map_err(|e| if e == Errno::EXIST { CONFLICT } else { FAILED })?;
        Ok(())
    }
}

#[derive(PartialEq, Eq)]
struct Revision {
    file: (u64, u64),
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Revision {
    fn read(file: &File) -> Reply<Self> {
        let m = file.metadata().map_err(|_| FAILED)?;
        Ok(Self {
            file: (m.dev(), m.ino()),
            len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }
}

pub(crate) struct ProjectIo {
    root: Reply<Root>,
    read: bool,
    write: bool,
    source: Option<(String, u64, Revision)>,
    pending: BTreeMap<String, Stage>,
}

impl ProjectIo {
    pub(crate) fn new(
        root: &Path,
        project: Option<&Path>,
        trusted: bool,
        permissions: &[Permission],
    ) -> Self {
        let read = permissions.contains(&Permission::ProjectUpload);
        let write = permissions.contains(&Permission::ProjectDownload);
        let root = match project {
            Some(project) if trusted && (read || write) => Root::open(root, project),
            Some(_) if trusted => Err(DENIED.into()),
            _ => Err("untrusted_project".into()),
        };
        Self {
            root,
            read,
            write,
            source: None,
            pending: BTreeMap::new(),
        }
    }

    pub(crate) fn handle(&mut self, op: &str, args: Value, cancel: &AtomicBool) -> Reply<Value> {
        check_cancel(cancel)?;
        let root = self.root.as_ref().map_err(Clone::clone)?;
        match op {
            "list" | "read" if !self.read => return Err(DENIED.into()),
            "mkdir" | "write" | "cancel" if !self.write => return Err(DENIED.into()),
            "list" | "read" | "mkdir" | "write" | "cancel" => {}
            _ => return Err(INVALID.into()),
        }
        let path = args["path"].as_str().ok_or(INVALID)?;
        if path.len() > 4096
            || (!(op == "list" && path.is_empty()) && !path.split('/').all(allowed))
        {
            return Err(INVALID_PATH.into());
        }
        if op == "list" {
            return root.list(path, cancel);
        }
        if op == "cancel" {
            self.pending.remove(path);
            return Ok(Value::Null);
        }
        let (relative, name) = path.rsplit_once('/').unwrap_or(("", path));
        let dir = root.dir(relative)?;
        if op == "mkdir" {
            fs::mkdirat(&dir, name, Mode::RWXU)
                .map_err(|e| if e == Errno::EXIST { CONFLICT } else { FAILED })?;
            return Ok(Value::Null);
        }
        let offset = args["offset"].as_u64().ok_or(INVALID)?;
        if op == "read" {
            // Each upload starts at zero. Reopen relative to the pinned directory
            // and recheck both the file identity and version between chunks.
            let source = self.source.take();
            let mut file = regular(&dir, name)?.ok_or("not_found")?;
            let revision = Revision::read(&file)?;
            let size = revision.len;
            if offset != 0
                && !source.is_some_and(|(p, next, version)| {
                    p == path && next == offset && version == revision
                })
            {
                return Err(CONFLICT.into());
            }
            file.seek(SeekFrom::Start(offset)).map_err(|_| FAILED)?;
            let mut chunk = vec![0; (size - offset).min(CHUNK as u64) as usize];
            file.read_exact(&mut chunk).map_err(|_| CONFLICT)?;
            if Revision::read(&file)? != revision || !same_file(&dir, name, &file) {
                return Err(CONFLICT.into());
            }
            let next = offset + chunk.len() as u64;
            if next < size {
                self.source = Some((path.to_owned(), next, revision));
            }
            return Ok(json!({
                "data": STANDARD.encode(&chunk), "size": size, "eof": next == size
            }));
        }
        let last = args["last"].as_bool().ok_or(INVALID)?;
        let data = args["data"].as_str().ok_or(INVALID)?;
        if data.len() > CHUNK.div_ceil(3) * 4 {
            return Err(LIMIT.into());
        }
        let bytes = STANDARD.decode(data).map_err(|_| INVALID)?;
        if bytes.len() > CHUNK || (bytes.is_empty() && !last) {
            return Err(INVALID.into());
        }
        let mut stage = if let Some(stage) = self.pending.remove(path) {
            if stage.offset != offset || !same_file(&dir, ".", &stage.dir) {
                return Err(CONFLICT.into());
            }
            stage
        } else {
            if offset != 0 {
                return Err(CONFLICT.into());
            }
            if self.pending.len() >= MAX_STAGES {
                return Err(LIMIT.into());
            }
            Stage::new(dir, name)?
        };
        stage.check()?;
        stage.file.write_all(&bytes).map_err(|_| FAILED)?;
        stage.offset += bytes.len() as u64;
        check_cancel(cancel)?;
        if last {
            stage.commit(name, cancel)?;
        } else {
            self.pending.insert(path.to_owned(), stage);
        }
        Ok(Value::Null)
    }
}
