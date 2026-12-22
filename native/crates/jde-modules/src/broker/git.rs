//! Git is a host capability, not a module-provided command line. Every operation below has
//! a fixed argument grammar and runs only inside the trusted workspace. The user's Git
//! hooks, filters, credential helpers and signing configuration are part of this grant.

use super::{Reply, check_cancel, process};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex, OnceLock, Weak, atomic::AtomicBool};
use std::time::Duration;

mod image;
mod inspect;
mod mutate;
mod pull_request;
mod submodule;
#[cfg(test)]
mod tests;

const INVALID: &str = "invalid_git_request";
const DENIED: &str = "git_path_outside_project";
const MAX_PATHS: usize = 1000;
const MAX_PATCH: usize = 96 * 1024;
type RepoLocks = Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>;
static LOCKS: OnceLock<RepoLocks> = OnceLock::new();

pub(super) fn handle(
    project: &Path,
    operation: &str,
    args: &Value,
    cancel: &AtomicBool,
) -> Reply<Value> {
    handle_with_auth(project, operation, args, None, cancel)
}

pub(super) fn handle_connected(
    project: &Path,
    operation: &str,
    args: &Value,
    auth: &super::connections::GitAuth,
    cancel: &AtomicBool,
) -> Reply<Value> {
    if !matches!(
        operation,
        "clone_repository" | "fetch" | "pull" | "push" | "push_tag" | "checkout_pull_request"
    ) {
        return Err("git_connected_operation_denied".into());
    }
    handle_with_auth(project, operation, args, Some(auth), cancel)
}

fn handle_with_auth(
    project: &Path,
    operation: &str,
    args: &Value,
    auth: Option<&super::connections::GitAuth>,
    cancel: &AtomicBool,
) -> Reply<Value> {
    check_cancel(cancel)?;
    if !args.is_object() {
        return Err(INVALID.into());
    }
    let root = project.canonicalize().map_err(|_| DENIED)?;
    let candidate = relative_dir(
        &root,
        args.get("repo").and_then(Value::as_str).unwrap_or("."),
    )?;
    let creating = matches!(operation, "create_repository" | "clone_repository");
    let resolved = if creating {
        candidate.clone()
    } else {
        repository(&root, &candidate, cancel)?
    };
    let locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let lock = {
        let mut locks = locks.lock().map_err(|_| "git_lock_unavailable")?;
        locks.retain(|_, v| v.strong_count() > 0);
        if let Some(lock) = locks.get(&resolved).and_then(Weak::upgrade) {
            lock
        } else {
            let lock = Arc::new(Mutex::new(()));
            locks.insert(resolved.clone(), Arc::downgrade(&lock));
            lock
        }
    };
    let _guard = loop {
        check_cancel(cancel)?;
        match lock.try_lock() {
            Ok(guard) => break guard,
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(_) => return Err("git_lock_unavailable".into()),
        }
    };
    if creating {
        return mutate::create(&root, &candidate, operation, args, auth, cancel);
    }
    let repo = resolved;
    match operation {
        "status" => inspect::status(&root, &repo, args, cancel),
        "diff" => inspect::diff(&repo, args, cancel),
        "image_blob" | "image_diff" => image::blob(&repo, args, cancel),
        "history" | "compare" => inspect::history(&repo, args, cancel),
        "branches" => inspect::branches(&repo, args, cancel),
        "branches_page" => inspect::ref_page(&repo, "branches", args, cancel),
        "remotes" => inspect::remotes(&repo, cancel),
        "tags" => inspect::tags(&repo, args, cancel),
        "tags_page" => inspect::ref_page(&repo, "tags", args, cancel),
        "stashes" => inspect::stashes(&repo, args, cancel),
        "stashes_page" => inspect::ref_page(&repo, "stashes", args, cancel),
        "get_config" | "config" => inspect::config(&repo, args, cancel),
        "commit_files" => inspect::commit_files(&repo, args, cancel),
        "file_history" => inspect::history(&repo, args, cancel),
        "submodules" => inspect::submodules(&repo, cancel),
        "lfs_status" => inspect::lfs_status(&repo, cancel),
        _ => mutate::dispatch(&root, &repo, operation, args, auth, cancel),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Reply<&'a str> {
    args.get(key)
        .or_else(|| {
            if key == "branch" {
                args.get("name")
            } else {
                None
            }
        })
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 8192 && !s.contains('\0'))
        .ok_or_else(|| INVALID.into())
}

fn bool_arg(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn confirmed(args: &Value) -> Reply<()> {
    bool_arg(args, "confirmed")
        .then_some(())
        .ok_or_else(|| "git_confirmation_required".into())
}

fn relative_dir(root: &Path, relative: &str) -> Reply<PathBuf> {
    if relative.is_empty()
        || relative.len() > 8192
        || relative.contains('\0')
        || Path::new(relative).is_absolute()
    {
        return Err(DENIED.into());
    }
    for component in Path::new(relative).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(name) if !name.to_string_lossy().eq_ignore_ascii_case(".git") => {}
            _ => return Err(DENIED.into()),
        }
    }
    let joined = root.join(relative);
    let mut existing = joined.as_path();
    while !existing.exists() {
        existing = existing.parent().ok_or(DENIED)?;
    }
    if !existing
        .canonicalize()
        .map_err(|_| DENIED)?
        .starts_with(root)
    {
        return Err(DENIED.into());
    }
    Ok(joined)
}

fn repository(root: &Path, candidate: &Path, cancel: &AtomicBool) -> Reply<PathBuf> {
    let candidate = candidate
        .canonicalize()
        .map_err(|_| "git_repository_not_found")?;
    if !candidate.starts_with(root) || !candidate.is_dir() {
        return Err(DENIED.into());
    }
    let top = git(&candidate, &["rev-parse", "--show-toplevel"], b"", cancel)?;
    let top = PathBuf::from(text(&top.stdout)?.trim_end_matches(['\r', '\n']))
        .canonicalize()
        .map_err(|_| DENIED)?;
    if !top.starts_with(root) {
        return Err(DENIED.into());
    }
    Ok(top)
}

fn path_arg(repo: &Path, value: &str) -> Reply<String> {
    if value.is_empty()
        || value.len() > 8192
        || value.contains('\0')
        || Path::new(value).is_absolute()
    {
        return Err(INVALID.into());
    }
    for part in Path::new(value).components() {
        if !matches!(part, Component::Normal(name) if !name.to_string_lossy().eq_ignore_ascii_case(".git"))
        {
            return Err(DENIED.into());
        }
    }
    let joined = repo.join(value);
    let mut parent = joined.as_path();
    while !parent.exists() {
        parent = parent.parent().ok_or(DENIED)?;
    }
    let resolved = parent.canonicalize().map_err(|_| DENIED)?;
    if !resolved.starts_with(repo) || resolved.strip_prefix(repo).map_err(|_|DENIED)?.components().any(|c|matches!(c,Component::Normal(name) if name.to_string_lossy().eq_ignore_ascii_case(".git"))) {
        return Err(DENIED.into());
    }
    Ok(value.to_string())
}

fn paths(repo: &Path, args: &Value) -> Reply<Vec<String>> {
    let items = args.get("paths").and_then(Value::as_array).ok_or(INVALID)?;
    if items.is_empty() || items.len() > MAX_PATHS {
        return Err(INVALID.into());
    }
    items
        .iter()
        .map(|v| path_arg(repo, v.as_str().ok_or(INVALID)?))
        .collect()
}

fn reference(value: &str) -> Reply<&str> {
    if value.is_empty()
        || value.len() > 1024
        || value.starts_with(['-', '/'])
        || value.ends_with(['/', '.'])
        || value.contains("..")
        || value.contains("@{")
        || value.contains("//")
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
        || value
            .split('/')
            .any(|p| p.starts_with('.') || p.ends_with(".lock"))
    {
        Err(INVALID.into())
    } else {
        Ok(value)
    }
}

fn oid(value: &str) -> Reply<&str> {
    if (7..=64).contains(&value.len()) && value.bytes().all(|c| c.is_ascii_hexdigit()) {
        Ok(value)
    } else {
        Err(INVALID.into())
    }
}

fn remote(value: &str) -> Reply<&str> {
    if value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && !value.starts_with(['-', '.'])
        && !value.is_empty()
        && value.len() <= 80
    {
        Ok(value)
    } else {
        Err(INVALID.into())
    }
}

fn remote_url(value: &str, root: &Path) -> Reply<String> {
    remote_url_from(value, root, root)
}

fn remote_url_from(value: &str, root: &Path, base: &Path) -> Reply<String> {
    if value.len() > 8192
        || value.chars().any(|c| c.is_control())
        || value.starts_with('-')
        || value.contains("::")
    {
        return Err(INVALID.into());
    }
    if value.starts_with("https://") || value.starts_with("ssh://") {
        let url = url::Url::parse(value).map_err(|_| INVALID)?;
        if url.host_str().is_none()
            || url.password().is_some()
            || (url.scheme() == "https" && !url.username().is_empty())
        {
            return Err("git_credentials_in_url".into());
        }
        return Ok(value.into());
    }
    if let Some((host, path)) = value.split_once(':')
        && host.contains('@')
        && !host.contains('/')
        && !path.is_empty()
        && !host.starts_with('-')
        && !path.starts_with('-')
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"@._-".contains(&c))
    {
        return Ok(value.into());
    }
    let local = if value.starts_with("file://") {
        url::Url::parse(value)
            .map_err(|_| INVALID)?
            .to_file_path()
            .map_err(|_| INVALID)?
    } else {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            path
        } else {
            base.join(path)
        }
    };
    let local = local.canonicalize().map_err(|_| "git_remote_not_found")?;
    if !local.starts_with(root) {
        return Err(DENIED.into());
    }
    Ok(local.to_string_lossy().into_owned())
}

fn command(repo: &Path) -> Command {
    let mut cmd = Command::new("/usr/bin/git");
    cmd.current_dir(repo).args([
        "--no-pager",
        "--literal-pathspecs",
        "-c",
        "color.ui=false",
        "-c",
        "core.quotepath=false",
    ]);
    cmd
}

fn run(repo: &Path, args: &[&str], input: &[u8], cancel: &AtomicBool) -> Reply<Output> {
    let mut cmd = command(repo);
    if args.first() == Some(&"stash") {
        // Git stash invokes clean with its own magic pathspecs. Literal mode breaks
        // untracked cleanup; explicitly selected user paths still receive literal prefixes.
        cmd.arg("--no-literal-pathspecs");
        let mut selected = false;
        for arg in args {
            if selected {
                cmd.arg(format!(":(literal){arg}"));
            } else {
                cmd.arg(arg);
            }
            if *arg == "--" {
                selected = true;
            }
        }
    } else {
        cmd.args(args);
    }
    process::run_git(cmd, input, cancel, Duration::from_secs(120))
}

fn git(repo: &Path, args: &[&str], input: &[u8], cancel: &AtomicBool) -> Reply<Output> {
    let output = run(repo, args, input, cancel)?;
    checked_output(output)
}

fn checked_output(output: Output) -> Reply<Output> {
    if output.status.success() {
        Ok(output)
    } else {
        let stderr = redact(&String::from_utf8_lossy(&output.stderr));
        let code = if stderr.contains("index.lock") {
            "git_index_locked"
        } else if stderr.contains("Authentication failed")
            || stderr.contains("could not read Username")
            || stderr.contains("Permission denied (publickey)")
        {
            "git_authentication_required"
        } else if stderr.contains("not a git repository") {
            "git_repository_not_found"
        } else if stderr.contains("CONFLICT")
            || stderr.contains("conflict")
            || String::from_utf8_lossy(&output.stdout).contains("CONFLICT")
        {
            "git_conflict"
        } else {
            "git_failed"
        };
        Err(format!(
            "{code}: {}",
            stderr.chars().take(4000).collect::<String>()
        ))
    }
}

fn text(bytes: &[u8]) -> Reply<&str> {
    std::str::from_utf8(bytes).map_err(|_| "git_non_utf8_path".into())
}

fn redact(value: &str) -> String {
    value
        .split_inclusive(char::is_whitespace)
        .map(|part| {
            if let Some(start) = part.find("://")
                && let Some(at) = part[start + 3..].find('@')
            {
                format!(
                    "{}[redacted]@{}",
                    &part[..start + 3],
                    &part[start + 4 + at..]
                )
            } else {
                part.to_string()
            }
        })
        .collect()
}

fn mutation(repo: &Path, argv: &[&str], input: &[u8], cancel: &AtomicBool) -> Reply<Value> {
    let out = git(repo, argv, input, cancel)?;
    mutation_output(out)
}

fn mutation_output(out: Output) -> Reply<Value> {
    let output = redact(&String::from_utf8_lossy(&out.stdout));
    let warnings = redact(&String::from_utf8_lossy(&out.stderr));
    let (output, output_truncated) = bounded_text(&output, 8192);
    let (warnings, warnings_truncated) = bounded_text(&warnings, 8192);
    Ok(
        json!({"ok":true,"output":output,"warnings":warnings,"truncated":output_truncated||warnings_truncated}),
    )
}

fn network_mutation(
    repo: &Path,
    argv: &[&str],
    remote: &str,
    auth: Option<&super::connections::GitAuth>,
    cancel: &AtomicBool,
) -> Reply<Value> {
    if let Some(auth) = auth {
        let mut cmd = command(repo);
        cmd.args(argv);
        mutation_output(checked_output(auth.run(
            cmd,
            b"",
            remote,
            cancel,
            Duration::from_secs(120),
        )?)?)
    } else {
        mutation(repo, argv, b"", cancel)
    }
}

fn bounded_text(value: &str, max: usize) -> (&str, bool) {
    if value.len() <= max {
        return (value, false);
    }
    let mut end = max;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    (&value[..end], true)
}
