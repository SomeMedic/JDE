//! SFTP v3 on a channel of the authenticated SSH session. Never run shell commands for file I/O.
use crate::transport::Client;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use russh_sftp::{
    client::{RawSftpSession, error::Error},
    extensions::{FSYNC, POSIX_RENAME},
    protocol::{FileAttributes, OpenFlags, SftpHandle, StatusCode},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write,
    hash::{BuildHasher, RandomState},
    sync::Arc,
    time::Duration,
};
use tokio::time::timeout;

type Reply<T> = Result<T, String>;
const CHUNK: usize = 64 * 1024;
const PACKET: usize = 32 * 1024;
const EDIT_LIMIT: usize = 192 * 1024;
const MAX_FILE: u64 = 1 << 40;
const MAX_ENTRIES: usize = 2048;

fn failure(err: Error) -> String {
    match err {
        Error::Status(status) => match status.status_code {
            StatusCode::NoSuchFile => "not_found",
            StatusCode::PermissionDenied => "permission_denied",
            StatusCode::OpUnsupported => "sftp_unsupported",
            _ => "sftp_failed",
        },
        Error::Limited(_) => "limit_exceeded",
        Error::Timeout => "sftp_timeout",
        _ => "sftp_failed",
    }
    .into()
}

// SFTP paths are POSIX paths, even on clients using a different path convention.
// Reject the replacement character rather than acting on a lossy filename.
fn safe(s: &str) -> bool {
    s.len() <= 4096 && !s.contains('\u{fffd}') && !s.chars().any(char::is_control)
}

fn leaf(s: &str) -> bool {
    safe(s) && !matches!(s, "" | "." | "..") && !s.contains('/')
}

fn path(s: &str) -> Reply<&str> {
    if safe(s)
        && s.strip_prefix('/')
            .is_some_and(|rest| rest.split('/').all(leaf))
    {
        Ok(s)
    } else {
        Err("invalid_path".into())
    }
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").expect("String writes are infallible");
    }
    hex
}

fn decode_chunk(args: &Value) -> Reply<(Vec<u8>, bool)> {
    let encoded = args["data"].as_str().ok_or("invalid_request")?;
    let last = args["last"].as_bool().ok_or("invalid_request")?;
    if encoded.len() > CHUNK.div_ceil(3) * 4 {
        return Err("limit_exceeded".into());
    }
    let data = STANDARD.decode(encoded).map_err(|_| "invalid_request")?;
    if data.len() > CHUNK {
        return Err("limit_exceeded".into());
    }
    if !last && data.is_empty() {
        return Err("invalid_request".into());
    }
    Ok((data, last))
}

pub struct Files {
    client: Arc<Client>,
    session: Option<Remote>,
}

impl Files {
    pub fn new(client: Arc<Client>) -> Self {
        Self {
            client,
            session: None,
        }
    }

    // Some SSH installations allow a shell but no SFTP. Start the subsystem on demand.
    async fn dispatch(&mut self, op: &str, args: &Value) -> Reply<Value> {
        if self.session.is_none() {
            if op == "cancel" {
                return Ok(Value::Null);
            }
            let channel = self
                .client
                .channel_open_session()
                .await
                .map_err(|_| "sftp_failed")?;
            channel
                .request_subsystem(true, "sftp")
                .await
                .map_err(|_| "sftp_unsupported")?;
            self.session = Some(Remote::start(RawSftpSession::new(channel.into_stream())).await?);
        }
        self.session
            .as_mut()
            .ok_or("sftp_failed")?
            .run(op, args)
            .await
    }

    pub async fn run(&mut self, op: &str, args: &Value) -> Reply<Value> {
        let result = timeout(Duration::from_secs(30), self.dispatch(op, args)).await;
        match result {
            Ok(result) if !result.as_ref().is_err_and(|err| err == "sftp_timeout") => result,
            _ => {
                self.close().await;
                Err("sftp_timeout".into())
            }
        }
    }

    pub async fn close(&mut self) {
        if let Some(mut remote) = self.session.take() {
            let _ = timeout(Duration::from_secs(2), remote.cancel(None)).await;
        }
    }
}

struct Remote {
    sftp: RawSftpSession,
    can_replace: bool,
    can_sync: bool,
    upload: Option<Upload>,
    download: Option<Download>,
}

struct Upload {
    path: String,
    temp: String,
    handle: Option<SftpHandle>,
    offset: u64,
}

struct Download {
    path: String,
    handle: SftpHandle,
    attrs: FileAttributes,
    offset: u64,
}

impl Remote {
    async fn start(sftp: RawSftpSession) -> Reply<Self> {
        let version = sftp.init().await.map_err(failure)?;
        if version.version != 3 {
            return Err("sftp_unsupported".into());
        }
        let supported = |name: &str| version.extensions.get(name).is_some_and(|v| v == "1");
        Ok(Self {
            sftp,
            can_replace: supported(POSIX_RENAME),
            can_sync: supported(FSYNC),
            upload: None,
            download: None,
        })
    }

    async fn run(&mut self, op: &str, args: &Value) -> Reply<Value> {
        let raw = args["path"].as_str().ok_or("invalid_path")?;
        if op == "list" {
            return self.list(raw).await;
        }
        let name = path(raw)?;
        match op {
            "mkdir" => {
                self.must_be_new(name).await?;
                self.sftp
                    .mkdir(name, FileAttributes::default())
                    .await
                    .map_err(failure)?;
            }
            "rename" => {
                let to = path(args["to"].as_str().ok_or("invalid_path")?)?;
                self.must_be_new(to).await?;
                self.sftp.rename(name, to).await.map_err(failure)?;
            }
            "remove" => {
                let attrs = self.sftp.lstat(name).await.map_err(failure)?.attrs;
                if attrs.is_dir() {
                    self.sftp.rmdir(name).await.map_err(failure)?;
                } else {
                    self.sftp.remove(name).await.map_err(failure)?;
                }
            }
            "read" | "write" | "editor_save" => {
                let result = match op {
                    "read" => self.read(name, args).await,
                    "write" => self.write(name, args).await,
                    _ => self.save(name, args).await,
                };
                if result.as_ref().is_err_and(|err| err != "transfer_busy") {
                    self.cancel(Some(name)).await?;
                }
                return result;
            }
            "cancel" => self.cancel(Some(name)).await?,
            "editor_open" => {
                let (bytes, _) = self.blob(name).await?;
                if bytes.contains(&0) {
                    return Err("not_text".into());
                }
                let text = std::str::from_utf8(&bytes).map_err(|_| "not_text")?;
                if serde_json::to_vec(text).map_err(|_| "not_text")?.len() > 400 * 1024 {
                    return Err("limit_exceeded".into());
                }
                return Ok(json!({"text":text, "digest":digest(&bytes)}));
            }
            _ => return Err("invalid_request".into()),
        }
        Ok(Value::Null)
    }

    async fn must_be_new(&self, name: &str) -> Reply<()> {
        match self.sftp.lstat(name).await {
            Err(Error::Status(status)) if status.status_code == StatusCode::NoSuchFile => Ok(()),
            Ok(_) => Err("conflict".into()),
            Err(err) => Err(failure(err)),
        }
    }

    async fn list(&self, requested: &str) -> Reply<Value> {
        if !safe(requested) {
            return Err("invalid_path".into());
        }
        let dir = if requested.is_empty() { "." } else { requested };
        let mut names = self.sftp.realpath(dir).await.map_err(failure)?.files;
        let canonical = names.pop().ok_or("invalid_path")?.filename;
        if canonical != "/" {
            path(&canonical)?;
        }
        let handle = self.sftp.opendir(&canonical).await.map_err(failure)?.handle;
        let entries = self.entries(&handle).await;
        self.sftp.close(handle).await.map_err(failure)?;
        Ok(json!({"path":canonical,"entries":entries?}))
    }

    // Read one batch at a time. A large or malformed directory must not exhaust the IPC frame.
    async fn entries(&self, handle: &SftpHandle) -> Reply<Vec<Value>> {
        let mut entries = Vec::new();
        let mut names = 0;
        for _ in 0..=MAX_ENTRIES + 2 {
            let batch = match self.sftp.readdir(handle).await {
                Ok(batch) => batch,
                Err(Error::Status(status)) if status.status_code == StatusCode::Eof => {
                    entries.sort_by(|a: &Value, b: &Value| {
                        b["dir"]
                            .as_bool()
                            .cmp(&a["dir"].as_bool())
                            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
                    });
                    return Ok(entries);
                }
                Err(err) => return Err(failure(err)),
            };
            if batch.files.is_empty() {
                return Err("sftp_failed".into());
            }
            for file in batch.files {
                if !leaf(&file.filename) {
                    continue;
                }
                names += file.filename.len();
                if entries.len() == MAX_ENTRIES || names > 96 * 1024 {
                    return Err("limit_exceeded".into());
                }
                let meta = file.attrs;
                entries.push(
                    json!({"name":file.filename,"dir":meta.is_dir(),"link":meta.is_symlink(),
                    "size":meta.len(),"mtime":meta.mtime.unwrap_or(0)}),
                );
            }
        }
        Err("limit_exceeded".into())
    }

    async fn open_read(&self, name: &str, limit: u64) -> Reply<Download> {
        let attrs = self.sftp.lstat(name).await.map_err(failure)?.attrs;
        if !attrs.is_regular() || attrs.size.is_none() {
            return Err("not_a_file".into());
        }
        if attrs.len() > limit {
            return Err("limit_exceeded".into());
        }
        let handle = self
            .sftp
            .open(name, OpenFlags::READ, FileAttributes::default())
            .await
            .map_err(failure)?
            .handle;
        Ok(Download {
            path: name.into(),
            handle,
            attrs,
            offset: 0,
        })
    }

    async fn read(&mut self, name: &str, args: &Value) -> Reply<Value> {
        let offset = args["offset"].as_u64().ok_or("invalid_offset")?;
        if self.download.is_none() && offset == 0 {
            self.download = Some(self.open_read(name, MAX_FILE).await?);
        }
        let file = self.download.as_mut().ok_or("invalid_offset")?;
        if file.path != name {
            return Err("transfer_busy".into());
        }
        if file.offset != offset {
            return Err("invalid_offset".into());
        }
        let data = file.next(&self.sftp, CHUNK).await?;
        let size = file.attrs.len();
        let eof = file.offset == size;
        if eof {
            file.verify(&self.sftp).await?;
            let file = self.download.take().ok_or("invalid_offset")?;
            self.sftp.close(file.handle).await.map_err(failure)?;
        }
        Ok(json!({"size":size,"data":STANDARD.encode(data),"eof":eof}))
    }

    async fn blob(&self, name: &str) -> Reply<(Vec<u8>, FileAttributes)> {
        let mut file = self.open_read(name, EDIT_LIMIT as u64).await?;
        let result: Reply<Vec<u8>> = async {
            let bytes = file.next(&self.sftp, EDIT_LIMIT).await?;
            file.verify(&self.sftp).await?;
            Ok(bytes)
        }
        .await;
        self.sftp.close(file.handle).await.map_err(failure)?;
        Ok((result?, file.attrs))
    }

    async fn cancel(&mut self, path: Option<&str>) -> Reply<()> {
        if self
            .download
            .as_ref()
            .is_some_and(|download| path.is_none_or(|p| p == download.path))
            && let Some(download) = self.download.take()
        {
            let _ = self.sftp.close(download.handle).await;
        }
        if self
            .upload
            .as_ref()
            .is_some_and(|upload| path.is_none_or(|p| p == upload.path))
            && let Some(upload) = self.upload.take()
        {
            if let Some(handle) = upload.handle {
                let _ = self.sftp.close(handle).await;
            }
            self.sftp.remove(upload.temp).await.map_err(failure)?;
        }
        Ok(())
    }

    async fn stage(&mut self, name: &str) -> Reply<()> {
        if self.upload.is_some() {
            return Err("transfer_busy".into());
        }
        let (dir, _) = name.rsplit_once('/').ok_or("invalid_path")?;
        let temp = format!(
            "{dir}/.pioneer-{:016x}.part",
            RandomState::new().hash_one(name)
        );
        let flags = OpenFlags::CREATE | OpenFlags::WRITE | OpenFlags::EXCLUDE;
        let attrs = FileAttributes {
            permissions: Some(0o600),
            ..Default::default()
        };
        let handle = self
            .sftp
            .open(&temp, flags, attrs)
            .await
            .map_err(failure)?
            .handle;
        self.upload = Some(Upload {
            path: name.into(),
            temp,
            handle: Some(handle),
            offset: 0,
        });
        Ok(())
    }

    async fn append(&mut self, name: &str, offset: u64, data: &[u8]) -> Reply<()> {
        let upload = self.upload.as_mut().ok_or("invalid_offset")?;
        if upload.path != name {
            return Err("transfer_busy".into());
        }
        if offset != upload.offset || offset.saturating_add(data.len() as u64) > MAX_FILE {
            return Err("invalid_offset".into());
        }
        let handle = upload.handle.as_ref().ok_or("invalid_offset")?;
        for chunk in data.chunks(PACKET) {
            self.sftp
                .write(handle, upload.offset, chunk.to_vec())
                .await
                .map_err(failure)?;
            upload.offset += chunk.len() as u64;
        }
        Ok(())
    }

    async fn finish(&mut self, mode: Option<u32>) -> Reply<String> {
        let upload = self.upload.as_mut().ok_or("invalid_offset")?;
        let handle = upload.handle.as_ref().ok_or("invalid_offset")?;
        if let Some(mode) = mode {
            let attrs = FileAttributes {
                permissions: Some(mode & 0o777),
                ..Default::default()
            };
            self.sftp.fsetstat(handle, attrs).await.map_err(failure)?;
        }
        if self.can_sync {
            self.sftp.fsync(handle).await.map_err(failure)?;
        }
        let handle = upload.handle.take().ok_or("invalid_offset")?;
        self.sftp.close(handle).await.map_err(failure)?;
        Ok(upload.temp.clone())
    }

    async fn write(&mut self, name: &str, args: &Value) -> Reply<Value> {
        let offset = args["offset"].as_u64().ok_or("invalid_offset")?;
        let (data, last) = decode_chunk(args)?;
        if offset == 0 {
            self.must_be_new(name).await?;
            self.stage(name).await?;
        }
        self.append(name, offset, &data).await?;
        if last {
            let temp = self.finish(None).await?;
            self.must_be_new(name).await?;
            // SSH_FXP_RENAME must fail if the destination already exists.
            self.sftp.rename(temp, name).await.map_err(failure)?;
            self.upload = None;
        }
        Ok(Value::Null)
    }

    async fn save(&mut self, name: &str, args: &Value) -> Reply<Value> {
        let text = args["text"].as_str().ok_or("invalid_request")?;
        let expected = args["digest"].as_str().ok_or("invalid_request")?;
        if text.len() > EDIT_LIMIT {
            return Err("limit_exceeded".into());
        }
        if text.contains('\0') {
            return Err("not_text".into());
        }
        let original = self.checked_version(name, expected).await?;
        if !self.can_replace {
            return Err("sftp_unsupported".into());
        }
        self.stage(name).await?;
        self.append(name, 0, text.as_bytes()).await?;
        let temp = self.finish(original.permissions).await?;
        // SFTP has no conditional replace. Recheck after staging and immediately
        // before the atomic publish. Do not fall back to remove-then-rename.
        let current = self.checked_version(name, expected).await?;
        if current.permissions != original.permissions
            || current.uid != original.uid
            || current.gid != original.gid
        {
            return Err("conflict".into());
        }
        self.sftp.posix_rename(temp, name).await.map_err(failure)?;
        self.upload = None;
        Ok(json!({"digest":digest(text.as_bytes())}))
    }

    async fn checked_version(&self, name: &str, expected: &str) -> Reply<FileAttributes> {
        match self.blob(name).await {
            Ok((bytes, attrs)) if digest(&bytes) == expected => Ok(attrs),
            Err(err) if !matches!(err.as_str(), "not_found" | "not_a_file" | "limit_exceeded") => {
                Err(err)
            }
            _ => Err("conflict".into()),
        }
    }
}

impl Download {
    async fn next(&mut self, sftp: &RawSftpSession, limit: usize) -> Reply<Vec<u8>> {
        let length = (self.attrs.len() - self.offset).min(limit as u64) as usize;
        let mut data = Vec::with_capacity(length);
        while data.len() < length {
            let want = (length - data.len()).min(PACKET);
            let received = sftp
                .read(&self.handle, self.offset, want as u32)
                .await
                .map_err(failure)?
                .data;
            if received.is_empty() || received.len() > want {
                return Err("conflict".into());
            }
            self.offset += received.len() as u64;
            data.extend_from_slice(&received);
        }
        Ok(data)
    }

    async fn verify(&self, sftp: &RawSftpSession) -> Reply<()> {
        let current = sftp.lstat(&self.path).await.map_err(failure)?.attrs;
        if !current.is_regular()
            || current.size != self.attrs.size
            || current.mtime != self.attrs.mtime
        {
            return Err("conflict".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh_sftp::{
        protocol::{Attrs, Data, Handle, Status, Version},
        server,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn mutations_require_a_single_absolute_remote_name() {
        for candidate in [
            "",
            ".",
            "..",
            "/",
            "./file",
            "//a",
            "/x/",
            "/a/../b",
            "/a/./b",
            "/a\0b",
            "/a\nb",
            "/\u{fffd}",
        ] {
            assert!(path(candidate).is_err(), "{candidate:?}");
        }
        assert!(path("/home/тест/Foo's files/.config").is_ok());
    }

    #[test]
    fn bounded_binary_frames_allow_finish_without_data() {
        let data = vec![0xff; CHUNK];
        let frame = json!({"data":STANDARD.encode(&data),"last":false});
        assert_eq!(decode_chunk(&frame).unwrap(), (data, false));
        assert!(decode_chunk(&json!({"data":"","last":true})).is_ok());
        assert!(decode_chunk(&json!({"data":"","last":false})).is_err());
        assert!(decode_chunk(&json!({"data":"@","last":true})).is_err());
        for len in [CHUNK + 1, CHUNK + 3] {
            assert_eq!(
                decode_chunk(&json!({"data":STANDARD.encode(vec![1;len]),"last":true}))
                    .unwrap_err(),
                "limit_exceeded"
            );
        }
    }

    // The original changes independently after staging starts. Size and mtime
    // deliberately remain identical so a metadata-only check would lose data.
    struct ConcurrentWriter {
        staged: Arc<AtomicBool>,
        changed: bool,
    }

    impl server::Handler for ConcurrentWriter {
        type Error = StatusCode;
        fn unimplemented(&self) -> Self::Error {
            StatusCode::OpUnsupported
        }
        async fn init(
            &mut self,
            _: u32,
            _: std::collections::HashMap<String, String>,
        ) -> Result<Version, Self::Error> {
            let mut version = Version::new();
            version.extensions.insert(POSIX_RENAME.into(), "1".into());
            Ok(version)
        }
        async fn lstat(&mut self, id: u32, name: String) -> Result<Attrs, Self::Error> {
            if name != "/source" {
                return Err(StatusCode::NoSuchFile);
            }
            let attrs = FileAttributes {
                size: Some(3),
                permissions: Some(0o100644),
                mtime: Some(1),
                ..Default::default()
            };
            Ok(Attrs { id, attrs })
        }
        async fn open(
            &mut self,
            id: u32,
            name: String,
            flags: OpenFlags,
            attrs: FileAttributes,
        ) -> Result<Handle, Self::Error> {
            if name != "/source" {
                assert!(name.starts_with("/.pioneer-"));
                assert!(flags.contains(OpenFlags::CREATE | OpenFlags::EXCLUDE));
                assert_eq!(attrs.permissions, Some(0o600));
                self.staged.store(true, Ordering::SeqCst);
            }
            Ok(Handle {
                id,
                handle: name.into(),
            })
        }
        async fn read(
            &mut self,
            id: u32,
            _: SftpHandle,
            offset: u64,
            _: u32,
        ) -> Result<Data, Self::Error> {
            let source = if self.changed { b"new" } else { b"old" };
            // Exercise short SFTP reads too.
            Ok(Data {
                id,
                data: vec![source[offset as usize]],
            })
        }
        async fn write(
            &mut self,
            _: u32,
            _: SftpHandle,
            _: u64,
            _: Vec<u8>,
        ) -> Result<Status, Self::Error> {
            self.changed = true;
            Err(StatusCode::Ok)
        }
        async fn close(&mut self, _: u32, _: SftpHandle) -> Result<Status, Self::Error> {
            Err(StatusCode::Ok)
        }
        async fn fsetstat(
            &mut self,
            _: u32,
            _: SftpHandle,
            attrs: FileAttributes,
        ) -> Result<Status, Self::Error> {
            assert_eq!(attrs.permissions, Some(0o644));
            Err(StatusCode::Ok)
        }
        async fn remove(&mut self, _: u32, name: String) -> Result<Status, Self::Error> {
            assert!(name.starts_with("/.pioneer-"));
            self.staged.store(false, Ordering::SeqCst);
            Err(StatusCode::Ok)
        }
    }

    async fn fixture() -> (Remote, Arc<AtomicBool>) {
        let (client, peer) = tokio::io::duplex(8192);
        let staged = Arc::new(AtomicBool::new(false));
        server::run(
            peer,
            ConcurrentWriter {
                staged: staged.clone(),
                changed: false,
            },
        )
        .await;
        let remote = Remote::start(RawSftpSession::new(client)).await.unwrap();
        (remote, staged)
    }

    #[tokio::test]
    async fn save_rechecks_after_staging_and_cleans_up_on_conflict() {
        let (mut remote, staged) = fixture().await;
        let file = json!({"path":"/source"});
        let opened = remote.run("editor_open", &file).await.unwrap();
        assert_eq!(opened["text"], "old");
        let result = remote
            .run(
                "editor_save",
                &json!({"path":"/source","text":"edited","digest":opened["digest"]}),
            )
            .await;
        assert_eq!(result.unwrap_err(), "conflict");
        assert!(!staged.load(Ordering::SeqCst));
        assert_eq!(
            remote.run("editor_open", &file).await.unwrap()["text"],
            "new"
        );
    }

    #[tokio::test]
    async fn upload_refuses_existing_targets_and_cleans_aborted_chunks() {
        let (mut remote, staged) = fixture().await;
        let mut frame = json!({"path":"/source","offset":0,"data":"AQ==","last":false});
        assert_eq!(remote.run("write", &frame).await.unwrap_err(), "conflict");
        frame["path"] = json!("/copy");
        remote.run("write", &frame).await.unwrap();
        assert!(staged.load(Ordering::SeqCst));
        remote.run("cancel", &frame).await.unwrap();
        assert!(!staged.load(Ordering::SeqCst));
        remote.run("write", &frame).await.unwrap();
        frame["offset"] = json!(3);
        assert_eq!(
            remote.run("write", &frame).await.unwrap_err(),
            "invalid_offset"
        );
        assert!(!staged.load(Ordering::SeqCst));
    }
}
