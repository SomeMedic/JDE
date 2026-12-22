//! Opaque, magic-checked image bytes. Decoding belongs to the host's background image loader.

use super::*;
use std::io::Read;
use std::os::unix::fs::MetadataExt;

const MAX_IMAGE: usize = 8 * 1024 * 1024;
const CHUNK: usize = 48 * 1024;
struct CachedImage {
    key: String,
    identity: String,
    bytes: Vec<u8>,
}
static CACHE: OnceLock<Mutex<Option<CachedImage>>> = OnceLock::new();

pub(super) fn blob(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let path = path_arg(repo, str_arg(args, "path")?)?;
    let source = args
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("worktree");
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    if offset > MAX_IMAGE as u64 {
        return Err(INVALID.into());
    }
    let expected = args.get("identity").and_then(Value::as_str);
    if offset > 0 && expected.is_none() {
        return Err("git_image_identity_required".into());
    }
    let (identity, total, worktree) = if source == "worktree" {
        if !repo.join(&path).exists() {
            return Ok(json!({"missing":true}));
        }
        let file = inspect::open_worktree(repo, &path)?;
        let meta = file.metadata().map_err(|_| "git_file_unavailable")?;
        (
            format!(
                "worktree:{}:{}:{}:{}:{}",
                meta.dev(),
                meta.ino(),
                meta.len(),
                meta.mtime(),
                meta.mtime_nsec()
            ),
            meta.len(),
            Some(file),
        )
    } else {
        let object = if source == "index" {
            let out = git(
                repo,
                &["ls-files", "--stage", "-z", "--", &path],
                b"",
                cancel,
            )?;
            let mut selected = None;
            for record in text(&out.stdout)?.split('\0').filter(|s| !s.is_empty()) {
                let (header, name) = record.split_once('\t').ok_or(INVALID)?;
                if name != path {
                    continue;
                }
                let fields = header.split_whitespace().collect::<Vec<_>>();
                if fields.len() != 3 || fields[2] != "0" {
                    return Err("git_image_unmerged".into());
                }
                selected = Some(oid(fields[1])?.to_string());
            }
            selected
        } else if matches!(source, "head" | "commit" | "commit_parent") {
            let parent;
            let commit = if source == "head" {
                "HEAD"
            } else if source == "commit_parent" {
                let selected = oid(str_arg(args, "commit")?)?;
                let expression = format!("{selected}^1");
                let out = run(repo, &["rev-parse", "--verify", &expression], b"", cancel)?;
                if !out.status.success() {
                    return Ok(json!({"missing":true}));
                }
                parent = text(&out.stdout)?.trim().to_string();
                oid(&parent)?
            } else {
                oid(str_arg(args, "commit")?)?
            };
            let out = run(repo, &["ls-tree", "-z", commit, "--", &path], b"", cancel)?;
            if !out.status.success() && source == "head" {
                return Ok(json!({"missing":true}));
            }
            if !out.status.success() {
                return Err("git_image_unavailable".into());
            }
            let mut selected = None;
            for record in text(&out.stdout)?.split('\0').filter(|s| !s.is_empty()) {
                let (header, name) = record.split_once('\t').ok_or(INVALID)?;
                if name != path {
                    continue;
                }
                let fields = header.split_whitespace().collect::<Vec<_>>();
                if fields.len() != 3 || fields[1] != "blob" {
                    return Err("git_image_unavailable".into());
                }
                selected = Some(oid(fields[2])?.to_string());
            }
            selected
        } else {
            return Err(INVALID.into());
        };
        let Some(object) = object else {
            return Ok(json!({"missing":true}));
        };
        let out = git(repo, &["cat-file", "-s", &object], b"", cancel)?;
        let size = text(&out.stdout)?
            .trim()
            .parse::<u64>()
            .map_err(|_| INVALID)?;
        (object, size, None)
    };
    if expected.is_some_and(|expected| expected != identity) {
        return Err("git_image_changed".into());
    }
    if total > MAX_IMAGE as u64 {
        return Ok(json!({"tooLarge":true,"total":total,"identity":identity}));
    }
    let key = format!("{}\0{}\0{}", repo.display(), source, path);
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| "git_lock_unavailable")?;
    if !cache
        .as_ref()
        .is_some_and(|image| image.key == key && image.identity == identity)
    {
        check_cancel(cancel)?;
        let bytes = if let Some(file) = worktree {
            let mut bytes = Vec::new();
            (&file)
                .take(MAX_IMAGE as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "git_file_unavailable")?;
            let meta = file.metadata().map_err(|_| "git_file_unavailable")?;
            let now = format!(
                "worktree:{}:{}:{}:{}:{}",
                meta.dev(),
                meta.ino(),
                meta.len(),
                meta.mtime(),
                meta.mtime_nsec()
            );
            if now != identity {
                return Err("git_image_changed".into());
            }
            bytes
        } else {
            // The fixed host Git runner bounds this capture independently of RPC frame size.
            let mut cmd = command(repo);
            cmd.args(["cat-file", "blob", &identity]);
            let out = process::run_git_blob(cmd, b"", cancel, Duration::from_secs(120))?;
            if !out.status.success() {
                return Err("git_image_unavailable".into());
            }
            out.stdout
        };
        check_cancel(cancel)?;
        if bytes.len() > MAX_IMAGE || bytes.len() as u64 != total {
            return Err("git_image_changed".into());
        }
        *cache = Some(CachedImage {
            key,
            identity: identity.clone(),
            bytes,
        });
    }
    let image = cache.as_ref().ok_or("git_image_unavailable")?;
    let Some(mime) = mime(&image.bytes) else {
        return Ok(json!({"unsupported":true,"total":total,"identity":identity}));
    };
    let start = offset as usize;
    if start > image.bytes.len() {
        return Err(INVALID.into());
    }
    let end = (start + CHUNK).min(image.bytes.len());
    Ok(
        json!({"bytes":&image.bytes[start..end],"mime":mime,"identity":identity,"offset":start,"total":total,"hasMore":end<image.bytes.len(),"tooLarge":false}),
    )
}

fn mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()) {
        Some("image/webp")
    } else {
        None
    }
}
