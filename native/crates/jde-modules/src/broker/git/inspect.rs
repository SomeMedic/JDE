//! Bounded repository snapshots. Paths are NUL-delimited; commit bodies never act as code.

use super::*;
use std::io::Read;

pub(super) fn status(root: &Path, repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let output = git(
        repo,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--branch",
        ],
        b"",
        cancel,
    )?;
    let mut records = text(&output.stdout)?.split('\0');
    let mut files = Vec::new();
    let mut branch = String::new();
    let mut ahead = 0;
    let mut behind = 0;
    let mut total = 0;
    let mut total_all = 0;
    let mut staged_total = 0;
    let mut unstaged_total = 0;
    let mut conflict_total = 0;
    let mut page_bytes = 0;
    let mut page_full = false;
    let offset = args
        .get("offset")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(1_000_000) as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .clamp(1, 500) as usize;
    while let Some(record) = records.next() {
        if record.starts_with("## ") {
            let header = record.trim_start_matches("## ");
            branch = header
                .split("...")
                .next()
                .unwrap_or(header)
                .split(" [")
                .next()
                .unwrap_or(header)
                .to_string();
            if let Some(name) = branch
                .strip_prefix("No commits yet on ")
                .or_else(|| branch.strip_prefix("Initial commit on "))
            {
                branch = name.into();
            }
            for part in header.split(['[', ']', ',']) {
                let part = part.trim();
                if let Some(n) = part.strip_prefix("ahead ") {
                    ahead = n.parse().unwrap_or(0);
                }
                if let Some(n) = part.strip_prefix("behind ") {
                    behind = n.parse().unwrap_or(0);
                }
            }
            continue;
        }
        if record.len() < 4 {
            continue;
        }
        let x = record.as_bytes()[0] as char;
        let y = record.as_bytes()[1] as char;
        let old = if x == 'R' || x == 'C' || y == 'R' || y == 'C' {
            records.next()
        } else {
            None
        };
        total_all += 1;
        let staged = x != ' ' && x != '?';
        let unstaged = y != ' ' && y != '!';
        let conflict = x == 'U' || y == 'U' || matches!((x, y), ('A', 'A') | ('D', 'D'));
        staged_total += usize::from(staged);
        unstaged_total += usize::from(unstaged);
        conflict_total += usize::from(conflict);
        if bool_arg(args, "conflictsOnly") && !conflict {
            continue;
        }
        total += 1;
        if total <= offset || files.len() == limit || page_full {
            continue;
        }
        let value = json!({"path": &record[3..], "oldPath":old,"indexStatus":x.to_string(),"worktreeStatus":y.to_string(),"staged":staged,"unstaged":unstaged,"conflict":conflict});
        let bytes = serde_json::to_vec(&value).map_err(|_| INVALID)?.len();
        if page_bytes + bytes > 96 * 1024 {
            page_full = true;
            continue;
        }
        page_bytes += bytes;
        files.push(value);
    }
    let operation = current_operation(repo, cancel)?;
    let relative = repo
        .strip_prefix(root)
        .map_err(|_| DENIED)?
        .to_string_lossy();
    let path = if relative.is_empty() { "." } else { &relative };
    let has_more = offset + files.len() < total;
    let branch_page = ref_page(repo, "branches", &json!({}), cancel)?;
    Ok(
        json!({"repository":{"path":path,"name":repo.file_name().unwrap_or_default().to_string_lossy(),"branch":branch,"ahead":ahead,"behind":behind,"operation":operation},"files":files,"total":total,"totalAll":total_all,"stagedTotal":staged_total,"unstagedTotal":unstaged_total,"conflictTotal":conflict_total,"offset":offset,"hasMore":has_more,"truncated":has_more,"branches":branch_page["items"],"branchesHasMore":branch_page["hasMore"],"remotes":remotes(repo,cancel)?}),
    )
}

pub(super) fn current_operation(repo: &Path, cancel: &AtomicBool) -> Reply<Option<&'static str>> {
    let output = git(repo, &["rev-parse", "--absolute-git-dir"], b"", cancel)?;
    let dir = PathBuf::from(text(&output.stdout)?.trim());
    if dir.join("rebase-merge").exists() || dir.join("rebase-apply").exists() {
        Ok(Some("rebase"))
    } else if dir.join("MERGE_HEAD").exists() {
        Ok(Some("merge"))
    } else if dir.join("CHERRY_PICK_HEAD").exists() {
        Ok(Some("cherry_pick"))
    } else if dir.join("REVERT_HEAD").exists() {
        Ok(Some("revert"))
    } else if let Ok(todo) = std::fs::read_to_string(dir.join("sequencer/todo")) {
        Ok(Some(
            if todo.lines().any(|line| line.starts_with("revert ")) {
                "revert"
            } else {
                "cherry_pick"
            },
        ))
    } else if let Ok(pending) = super::mutate::pending_reorder(repo, cancel) {
        if run(
            repo,
            &["show-ref", "--verify", "--quiet", &pending],
            b"",
            cancel,
        )?
        .status
        .success()
        {
            Ok(Some("reorder"))
        } else {
            Ok(None)
        }
    } else {
        Ok(None)
    }
}

pub(super) fn diff(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let path = path_arg(repo, str_arg(args, "path")?)?;
    let commit = args.get("commit").and_then(Value::as_str);
    let mut argv = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--unified=3",
    ];
    if let Some(commit) = commit {
        argv = vec![
            "show",
            "--format=",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--diff-merges=first-parent",
            "--unified=3",
        ];
        argv.push(oid(commit)?);
    } else if bool_arg(args, "staged") {
        argv.push("--cached");
    }
    argv.extend(["--", &path]);
    let output = match git(repo, &argv, b"", cancel) {
        Err(e) if e == "limit_exceeded" => {
            return Ok(json!({"patch":"","binary":false,"tooLarge":true,"truncated":true}));
        }
        result => result?,
    };
    let mut patch = text(&output.stdout)?.to_string();
    if patch.is_empty() && commit.is_none() && !bool_arg(args, "staged") {
        let tracked = run(
            repo,
            &["ls-files", "--error-unmatch", "--", &path],
            b"",
            cancel,
        )?;
        if !tracked.status.success()
            && let Ok(metadata) = repo.join(&path).symlink_metadata()
        {
            if metadata.len() > MAX_PATCH as u64 {
                return Ok(json!({"patch":"","binary":false,"tooLarge":true,"truncated":true}));
            }
            if metadata.file_type().is_symlink() {
                return Ok(json!({"patch":"","binary":true,"tooLarge":false,"truncated":false}));
            }
            if !metadata.is_file() {
                return Err("git_file_unavailable".into());
            }
            let bytes = read_untracked(repo, &path)?;
            if bytes.len() > MAX_PATCH {
                return Ok(json!({"patch":"","binary":false,"tooLarge":true,"truncated":true}));
            }
            if bytes.contains(&0) {
                return Ok(json!({"patch":"","binary":true,"tooLarge":false,"truncated":false}));
            }
            let content = text(&bytes)?;
            let lines = content.split_inclusive('\n').collect::<Vec<_>>();
            use std::os::unix::fs::PermissionsExt;
            let mode = if metadata.permissions().mode() & 0o111 != 0 {
                "100755"
            } else {
                "100644"
            };
            let a = quote_patch_path(&format!("a/{path}"));
            let b = quote_patch_path(&format!("b/{path}"));
            patch = format!(
                "diff --git {a} {b}\nnew file mode {mode}\n--- /dev/null\n+++ {b}\n@@ -0,0 +1,{} @@\n",
                lines.len()
            );
            for line in lines {
                patch.push('+');
                patch.push_str(line);
            }
            if !content.is_empty() && !content.ends_with('\n') {
                patch.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    let binary = patch.contains("Binary files ") || patch.contains("GIT binary patch");
    let too_large = patch.len() > MAX_PATCH;
    if too_large {
        patch.clear();
    }
    Ok(json!({"patch":patch,"binary":binary,"tooLarge":too_large,"truncated":too_large}))
}

fn quote_patch_path(path: &str) -> String {
    let mut result = String::from("\"");
    for ch in path.chars() {
        match ch {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\t' => result.push_str("\\t"),
            '\r' => result.push_str("\\r"),
            c if c.is_control() => {
                for byte in c.to_string().as_bytes() {
                    result.push_str(&format!("\\{byte:03o}"));
                }
            }
            c => result.push(c),
        }
    }
    result.push('"');
    result
}

fn read_untracked(repo: &Path, path: &str) -> Reply<Vec<u8>> {
    let file = open_worktree(repo, path)?;
    let mut bytes = Vec::new();
    file.take(MAX_PATCH as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "git_file_unavailable")?;
    Ok(bytes)
}

pub(super) fn open_worktree(repo: &Path, path: &str) -> Reply<std::fs::File> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let mut directory = open(repo, flags | OFlags::DIRECTORY, Mode::empty())
        .map(std::fs::File::from)
        .map_err(|_| "git_file_unavailable")?;
    let mut parts = Path::new(path).components().peekable();
    while let Some(Component::Normal(name)) = parts.next() {
        let last = parts.peek().is_none();
        let file = openat(
            &directory,
            name,
            if last {
                flags
            } else {
                flags | OFlags::DIRECTORY
            },
            Mode::empty(),
        )
        .map(std::fs::File::from)
        .map_err(|_| "git_file_unavailable")?;
        if last {
            if !file
                .metadata()
                .map_err(|_| "git_file_unavailable")?
                .is_file()
            {
                return Err("git_file_unavailable".into());
            }
            return Ok(file);
        }
        directory = file;
    }
    Err("git_file_unavailable".into())
}

pub(super) fn history(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200);
    let skip = args
        .get("skip")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(1_000_000);
    let count = format!("--max-count={}", limit + 1);
    let skip = format!("--skip={skip}");
    let mut argv = vec![
        "log",
        "--date=iso-strict",
        "--format=%H%x00%s%x00%an%x00%aI%x00%P%x00%b%x00",
        &count,
        &skip,
    ];
    let query = args.get("query").and_then(Value::as_str).unwrap_or("");
    let grep;
    if !query.is_empty() {
        if query.len() > 500 || query.contains('\0') {
            return Err(INVALID.into());
        }
        grep = format!("--grep={query}");
        argv.extend(["--fixed-strings", "--regexp-ignore-case", &grep]);
    }
    let range;
    match (
        args.get("from").and_then(Value::as_str),
        args.get("to").and_then(Value::as_str),
    ) {
        (Some(from), Some(to)) => {
            reference(from)?;
            reference(to)?;
            range = format!("{from}..{to}");
            argv.push(&range);
        }
        (None, None) => {}
        _ => return Err(INVALID.into()),
    }
    let path;
    if let Some(value) = args.get("path").and_then(Value::as_str) {
        path = path_arg(repo, value)?;
        argv.extend(["--", &path]);
    }
    let output = run(repo, &argv, b"", cancel)?;
    if !output.status.success() {
        if !run(repo, &["rev-parse", "--verify", "HEAD"], b"", cancel)?
            .status
            .success()
        {
            return Ok(json!({"commits":[],"hasMore":false}));
        }
        return Err("git_history_unavailable".into());
    }
    let parts = text(&output.stdout)?.split('\0').collect::<Vec<_>>();
    let mut commits = Vec::new();
    let mut bytes = 0;
    let mut more = false;
    for fields in parts.chunks_exact(6) {
        let hash = fields[0].trim_start_matches('\n');
        if hash.is_empty() {
            continue;
        }
        if commits.len() == limit as usize {
            more = true;
            break;
        }
        let (summary, summary_truncated) = bounded_text(fields[1], 4096);
        let (author, author_truncated) = bounded_text(fields[2], 1024);
        let (body, body_truncated) = bounded_text(fields[5], 8192);
        let parents = fields[4].split_whitespace().take(64).collect::<Vec<_>>();
        let value = json!({"oid":hash,"summary":summary,"author":author,"date":fields[3],"parents":parents,"body":body,"truncated":summary_truncated||author_truncated||body_truncated||fields[4].split_whitespace().count()>64});
        let size = serde_json::to_vec(&value).map_err(|_| INVALID)?.len();
        if bytes + size > 96 * 1024 {
            more = true;
            break;
        }
        bytes += size;
        commits.push(value);
    }
    Ok(json!({"commits":commits,"hasMore":more}))
}

pub(super) fn ref_page(repo: &Path, kind: &str, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    if offset > 10_000 {
        return Err("git_ref_page_limit_exceeded".into());
    }
    let offset = offset as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .clamp(1, 500) as usize;
    let count = format!("--count={}", offset + limit + 1);
    let stash_count = format!("--max-count={}", offset + limit + 1);
    let argv = match kind {
        "branches" => vec![
            "for-each-ref",
            "--sort=-committerdate",
            &count,
            "--format=%(refname)%00%(HEAD)%00%(upstream:short)%00%(objectname)%00",
            "refs/heads",
            "refs/remotes",
        ],
        "tags" => vec![
            "for-each-ref",
            "--sort=-creatordate",
            &count,
            "--format=%(refname:short)%00%(objectname)%00%(contents:subject)%00",
            "refs/tags",
        ],
        "stashes" => vec![
            "stash",
            "list",
            &stash_count,
            "--format=%gd%x00%H%x00%gs%x00%aI%x00",
        ],
        _ => return Err(INVALID.into()),
    };
    let output = git(repo, &argv, b"", cancel)?;
    let mut result = Vec::new();
    let mut bytes = 0;
    let mut has_more = false;
    for row in text(&output.stdout)?.lines().skip(offset) {
        if result.len() == limit {
            has_more = true;
            break;
        }
        let parts = row.split('\0').collect::<Vec<_>>();
        if parts.len() < if kind == "tags" { 3 } else { 4 } {
            continue;
        }
        let value = if kind == "branches" {
            let remote = parts[0].starts_with("refs/remotes/");
            let name = parts[0]
                .strip_prefix("refs/heads/")
                .or_else(|| parts[0].strip_prefix("refs/remotes/"))
                .unwrap_or(parts[0]);
            json!({"name":name,"current":parts[1]=="*","upstream":parts[2],"oid":parts[3],"remote":remote})
        } else if kind == "tags" {
            let (message, truncated) = bounded_text(parts[2], 4096);
            json!({"name":parts[0],"oid":parts[1],"message":message,"truncated":truncated})
        } else {
            let (summary, truncated) = bounded_text(parts[2], 4096);
            json!({"ref":parts[0],"oid":parts[1],"summary":summary,"date":parts[3],"truncated":truncated})
        };
        let size = serde_json::to_vec(&value).map_err(|_| INVALID)?.len();
        if bytes + size > 96 * 1024 {
            has_more = true;
            break;
        }
        bytes += size;
        result.push(value);
    }
    Ok(json!({"items":result,"offset":offset,"hasMore":has_more}))
}

pub(super) fn branches(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    Ok(ref_page(repo, "branches", args, cancel)?["items"].take())
}

pub(super) fn remotes(repo: &Path, cancel: &AtomicBool) -> Reply<Value> {
    let output = git(repo, &["remote", "-v"], b"", cancel)?;
    let mut result = Vec::new();
    for row in text(&output.stdout)?.lines() {
        let Some((name, rest)) = row.split_once('\t') else {
            continue;
        };
        let Some(url) = rest.strip_suffix(" (fetch)") else {
            continue;
        };
        remote(name)?;
        let push = git(
            repo,
            &["remote", "get-url", "--push", "--all", name],
            b"",
            cancel,
        )?;
        let push_urls = text(&push.stdout)?.lines().map(redact).collect::<Vec<_>>();
        let push_url = if push_urls.len() == 1 {
            Some(push_urls[0].as_str())
        } else {
            None
        };
        result.push(json!({"name":name,"url":redact(url),"pushUrls":push_urls,"pushUrl":push_url}));
        if serde_json::to_vec(&result).map_err(|_| INVALID)?.len() > 96 * 1024 {
            return Err("git_remote_list_too_large".into());
        }
    }
    Ok(json!(result))
}

pub(super) fn tags(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    Ok(ref_page(repo, "tags", args, cancel)?["items"].take())
}

pub(super) fn stashes(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    Ok(ref_page(repo, "stashes", args, cancel)?["items"].take())
}

pub(super) const CONFIG_KEYS: &[&str] = &[
    "user.name",
    "user.email",
    "user.signingkey",
    "commit.gpgsign",
    "tag.gpgsign",
    "gpg.format",
    "core.autocrlf",
    "core.filemode",
    "core.ignorecase",
    "pull.rebase",
    "pull.ff",
    "push.default",
    "fetch.prune",
    "init.defaultbranch",
];

pub(super) fn config(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let mut result = serde_json::Map::new();
    let keys = if let Some(key) = args.get("key").and_then(Value::as_str) {
        if !CONFIG_KEYS.contains(&key) {
            return Err(INVALID.into());
        }
        vec![key]
    } else {
        CONFIG_KEYS.to_vec()
    };
    for key in keys {
        let out = run(repo, &["config", "--get", key], b"", cancel)?;
        if out.status.success() {
            result.insert(key.into(), json!(text(&out.stdout)?.trim_end_matches('\n')));
        }
    }
    Ok(Value::Object(result))
}

pub(super) fn commit_files(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let commit = oid(str_arg(args, "commit")?)?;
    let out = git(
        repo,
        &[
            "diff-tree",
            "--root",
            "--no-commit-id",
            "--name-status",
            "--no-renames",
            "-m",
            "--first-parent",
            "-r",
            "-z",
            commit,
        ],
        b"",
        cancel,
    )?;
    let mut fields = text(&out.stdout)?.split('\0');
    let mut result = Vec::new();
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .clamp(1, 500) as usize;
    let mut total = 0;
    let mut bytes = 0;
    let mut full = false;
    while let Some(status) = fields.next() {
        if status.is_empty() {
            continue;
        }
        let Some(path) = fields.next() else {
            break;
        };
        total += 1;
        if total <= offset || result.len() == limit || full {
            continue;
        }
        let value = json!({"path":path,"status":status});
        let size = serde_json::to_vec(&value).map_err(|_| INVALID)?.len();
        if bytes + size > 96 * 1024 {
            full = true;
            continue;
        }
        bytes += size;
        result.push(value);
    }
    Ok(json!({"hasMore":offset+result.len()<total,"files":result,"offset":offset,"total":total}))
}

pub(super) fn submodules(repo: &Path, cancel: &AtomicBool) -> Reply<Value> {
    let out = git(repo, &["submodule", "status"], b"", cancel)?;
    let (output, truncated) = bounded_text(text(&out.stdout)?, 96 * 1024);
    Ok(json!({"output":output,"truncated":truncated}))
}

pub(super) fn lfs_status(repo: &Path, cancel: &AtomicBool) -> Reply<Value> {
    let out = run(repo, &["lfs", "status", "--porcelain"], b"", cancel)?;
    let (output, truncated) = bounded_text(
        if out.status.success() {
            text(&out.stdout)?
        } else {
            ""
        },
        96 * 1024,
    );
    Ok(json!({"available":out.status.success(),"output":output,"truncated":truncated}))
}
