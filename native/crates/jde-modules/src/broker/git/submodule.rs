//! Validate each recursion level before Git may fetch a submodule's contents.
//! Automatic recursive clone is avoided because nested URL metadata is not known yet.

use super::*;
use std::collections::{BTreeMap, HashSet, VecDeque};

pub(super) fn update(root: &Path, repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    confirmed(args)?;
    let selected = args
        .get("path")
        .and_then(Value::as_str)
        .map(|path| path_arg(repo, path))
        .transpose()?;
    let recursive = args
        .get("recursive")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut queue = VecDeque::from([(repo.to_path_buf(), 0usize)]);
    let mut seen = HashSet::new();
    let mut updated = 0;
    while let Some((current, depth)) = queue.pop_front() {
        check_cancel(cancel)?;
        if depth > 16 || seen.len() >= 1000 {
            return Err("git_submodule_limit_exceeded".into());
        }
        if !seen.insert(current.clone()) {
            continue;
        }
        let modules = validated(root, &current, cancel)?;
        if depth == 0
            && selected
                .as_ref()
                .is_some_and(|path| !modules.iter().any(|entry| &entry.0 == path))
        {
            return Err("git_submodule_not_found".into());
        }
        for (path, name, url) in modules {
            if depth == 0 && selected.as_ref().is_some_and(|selected| selected != &path) {
                continue;
            }
            git(
                &current,
                &[
                    "-c",
                    &format!("submodule.{name}.url={url}"),
                    "submodule",
                    "update",
                    "--init",
                    "--",
                    &path,
                ],
                b"",
                cancel,
            )?;
            updated += 1;
            if recursive {
                let child = current.join(path).canonicalize().map_err(|_| DENIED)?;
                if !child.starts_with(root) {
                    return Err(DENIED.into());
                }
                queue.push_back((child, depth + 1));
            }
        }
    }
    Ok(json!({"ok":true,"updated":updated}))
}

fn validated(
    root: &Path,
    repo: &Path,
    cancel: &AtomicBool,
) -> Reply<Vec<(String, String, String)>> {
    if !repo.join(".gitmodules").exists() {
        return Ok(Vec::new());
    }
    path_arg(repo, ".gitmodules")?;
    let out = run(
        repo,
        &[
            "config",
            "--file",
            ".gitmodules",
            "--null",
            "--get-regexp",
            "^submodule\\..*\\.(path|url)$",
        ],
        b"",
        cancel,
    )?;
    if !out.status.success() && out.status.code() != Some(1) {
        return Err("git_invalid_submodules".into());
    }
    let mut entries: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
    for row in text(&out.stdout)?.split('\0').filter(|row| !row.is_empty()) {
        let (key, value) = row.split_once('\n').ok_or("git_invalid_submodules")?;
        let key = key.strip_prefix("submodule.").ok_or(INVALID)?;
        let (name, kind) = key.rsplit_once('.').ok_or(INVALID)?;
        if name.is_empty() || name.len() > 1024 || name.chars().any(char::is_control) {
            return Err(INVALID.into());
        }
        let entry = entries.entry(name.to_string()).or_default();
        match kind {
            "path" => entry.0 = Some(path_arg(repo, value)?),
            "url" => entry.1 = Some(value.to_string()),
            _ => return Err(INVALID.into()),
        }
    }
    let origin = run(repo, &["remote", "get-url", "origin"], b"", cancel)?;
    let origin = if origin.status.success() {
        remote_url_from(text(&origin.stdout)?.trim(), root, repo)?
    } else {
        repo.to_string_lossy().to_string()
    };
    let mut result = Vec::new();
    for (name, (path, url)) in entries {
        let path = path.ok_or("git_invalid_submodules")?;
        let configured = run(
            repo,
            &["config", "--get", &format!("submodule.{name}.url")],
            b"",
            cancel,
        )?;
        let url = if configured.status.success() {
            text(&configured.stdout)?.trim().to_string()
        } else {
            url.ok_or("git_invalid_submodules")?
        };
        let url = resolve_url(&url, &origin, root, repo)?;
        let expanded = git(repo, &["ls-remote", "--get-url", "--", &url], b"", cancel)?;
        let expanded = remote_url_from(text(&expanded.stdout)?.trim(), root, repo)?;
        result.push((path, name, expanded));
    }
    Ok(result)
}

fn resolve_url(value: &str, origin: &str, root: &Path, repo: &Path) -> Reply<String> {
    if !value.starts_with("./") && !value.starts_with("../") {
        return remote_url_from(value, root, repo);
    }
    if origin.starts_with("https://") || origin.starts_with("ssh://") {
        let base =
            url::Url::parse(&format!("{}/", origin.trim_end_matches('/'))).map_err(|_| INVALID)?;
        return remote_url_from(base.join(value).map_err(|_| INVALID)?.as_str(), root, repo);
    }
    if let Some((host, path)) = origin.split_once(':')
        && host.contains('@')
        && !host.contains('/')
    {
        let base = url::Url::parse(&format!(
            "https://relative.invalid/{}/",
            path.trim_matches('/')
        ))
        .map_err(|_| INVALID)?;
        let path = base.join(value).map_err(|_| INVALID)?;
        return remote_url_from(
            &format!("{host}:{}", path.path().trim_start_matches('/')),
            root,
            repo,
        );
    }
    let path = Path::new(origin).join(value);
    remote_url_from(path.to_str().ok_or(INVALID)?, root, repo)
}
