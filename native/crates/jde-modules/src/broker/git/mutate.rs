//! Fixed Git mutations. Destructive operations retain recovery data before changing state.

use super::*;

pub(super) fn dispatch(
    root: &Path,
    repo: &Path,
    operation: &str,
    args: &Value,
    auth: Option<&super::super::connections::GitAuth>,
    cancel: &AtomicBool,
) -> Reply<Value> {
    match operation {
        "stage" | "unstage" => stage(repo, operation, args, cancel),
        "stage_patch" | "unstage_patch" => patch(repo, operation, args, cancel),
        "commit" | "amend" => commit(repo, args, operation == "amend", cancel),
        "fetch" | "pull" | "push" => sync(root, repo, operation, args, auth, cancel),
        "create_branch" | "switch_branch" | "rename_branch" | "delete_branch" => {
            branch(repo, operation, args, cancel)
        }
        "merge" | "rebase" => {
            clean(repo, cancel)?;
            let target = reference(str_arg(args, "branch")?)?;
            mutation(repo, &[operation, "--", target], b"", cancel)
        }
        "continue" | "abort" => resume(repo, operation, cancel),
        "stash_push" | "stash_apply" | "stash_drop" => stash(repo, operation, args, cancel),
        "create_tag" | "delete_tag" | "push_tag" => tag(root, repo, operation, args, auth, cancel),
        "set_remote" | "remove_remote" => set_remote(root, repo, operation, args, cancel),
        "set_config" => set_config(repo, args, cancel),
        "undo_commit" => undo_commit(repo, args, cancel),
        "revert" | "cherry_pick" => {
            clean(repo, cancel)?;
            let commit = oid(str_arg(args, "commit")?)?;
            let command = if operation == "cherry_pick" {
                "cherry-pick"
            } else {
                "revert"
            };
            mutation(repo, &[command, "--no-edit", commit], b"", cancel)
        }
        "reset" => reset(repo, args, cancel),
        "discard" => discard(repo, args, cancel),
        "recover_discard" | "restore_discard" => recover_discard(repo, args, cancel),
        "squash" => squash(repo, args, cancel),
        "reorder" => reorder(repo, args, cancel),
        "checkout_pull_request" => super::pull_request::checkout(root, repo, args, auth, cancel),
        "submodule_update" => super::submodule::update(root, repo, args, cancel),
        "lfs_install" => {
            confirmed(args)?;
            if !run(repo, &["lfs", "version"], b"", cancel)?
                .status
                .success()
            {
                return Err("git_lfs_unavailable".into());
            }
            // --local configures only this repository and does not overwrite existing hooks.
            // A shared custom hooks directory requires an explicit manual integration.
            let hooks = run(repo, &["config", "--get", "core.hooksPath"], b"", cancel)?;
            if hooks.status.success() {
                let configured = PathBuf::from(text(&hooks.stdout)?.trim());
                let configured = if configured.is_absolute() {
                    configured
                } else {
                    repo.join(configured)
                };
                let common = git(
                    repo,
                    &["rev-parse", "--path-format=absolute", "--git-common-dir"],
                    b"",
                    cancel,
                )?;
                let common = PathBuf::from(text(&common.stdout)?.trim())
                    .canonicalize()
                    .map_err(|_| DENIED)?;
                let mut existing = configured.as_path();
                while !existing.exists() {
                    existing = existing.parent().ok_or(DENIED)?;
                }
                let existing = existing.canonicalize().map_err(|_| DENIED)?;
                if !existing.starts_with(repo) && !existing.starts_with(&common) {
                    return Err("git_lfs_custom_hooks_require_manual_setup".into());
                }
            }
            mutation(repo, &["lfs", "install", "--local"], b"", cancel)
        }
        "lfs_track" | "lfs_untrack" => {
            let pattern = str_arg(args, "pattern")?;
            if pattern.len() > 1024
                || pattern.starts_with('-')
                || pattern.chars().any(char::is_control)
                || Path::new(pattern).is_absolute()
                || pattern
                    .split('/')
                    .any(|p| p == ".." || p.eq_ignore_ascii_case(".git"))
            {
                return Err(INVALID.into());
            }
            mutation(
                repo,
                &[
                    "lfs",
                    if operation == "lfs_track" {
                        "track"
                    } else {
                        "untrack"
                    },
                    pattern,
                ],
                b"",
                cancel,
            )
        }
        "lfs_fetch" | "lfs_pull" => mutation(
            repo,
            &[
                "lfs",
                if operation == "lfs_pull" {
                    "pull"
                } else {
                    "fetch"
                },
            ],
            b"",
            cancel,
        ),
        _ => Err("unknown_git_operation".into()),
    }
}

pub(super) fn create(
    root: &Path,
    candidate: &Path,
    operation: &str,
    args: &Value,
    auth: Option<&super::super::connections::GitAuth>,
    cancel: &AtomicBool,
) -> Reply<Value> {
    let target = if let Some(path) = args.get("path").and_then(Value::as_str) {
        relative_dir(root, path)?
    } else {
        candidate.to_path_buf()
    };
    if operation == "create_repository" {
        if target.exists()
            && std::fs::read_dir(&target)
                .map_err(|_| "git_destination_unavailable")?
                .next()
                .is_some()
        {
            return Err("git_destination_not_empty".into());
        }
        std::fs::create_dir_all(&target).map_err(|_| "git_destination_unavailable")?;
        let branch = reference(
            args.get("branch")
                .or_else(|| args.get("defaultBranch"))
                .and_then(Value::as_str)
                .unwrap_or("main"),
        )?;
        let flag = format!("--initial-branch={branch}");
        git(&target, &["init", &flag], b"", cancel)?;
    } else {
        if target.exists() {
            return Err("git_destination_exists".into());
        }
        let url = remote_url(str_arg(args, "url")?, root)?;
        let parent = target.parent().ok_or(DENIED)?;
        std::fs::create_dir_all(parent).map_err(|_| "git_destination_unavailable")?;
        let name = target.file_name().and_then(|n| n.to_str()).ok_or(INVALID)?;
        let argv = if auth.is_some() {
            vec!["clone", "--no-checkout", "--", &url, name]
        } else {
            vec!["clone", "--", &url, name]
        };
        let out = network_mutation(parent, &argv, &url, auth, cancel);
        if out.is_err() {
            return out.map(|_| Value::Null);
        }
        if auth.is_some()
            && run(&target, &["rev-parse", "--verify", "HEAD"], b"", cancel)?
                .status
                .success()
        {
            git(&target, &["checkout", "--force", "HEAD"], b"", cancel)?;
        }
    }
    inspect::status(root, &target, &json!({}), cancel)
}

fn stage(repo: &Path, operation: &str, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let mut paths = paths(repo, args)?;
    let status = git(
        repo,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        b"",
        cancel,
    )?;
    let mut records = text(&status.stdout)?.split('\0');
    while let Some(record) = records.next() {
        if record.len() < 4 {
            continue;
        }
        if matches!(record.as_bytes()[0], b'R' | b'C')
            || matches!(record.as_bytes()[1], b'R' | b'C')
        {
            let old = records.next().ok_or(INVALID)?;
            if paths.iter().any(|path| path == &record[3..])
                && !paths.iter().any(|path| path == old)
            {
                paths.push(path_arg(repo, old)?);
            }
        }
    }
    let mut argv = if operation == "stage" {
        vec!["add", "--"]
    } else if run(repo, &["rev-parse", "--verify", "HEAD"], b"", cancel)?
        .status
        .success()
    {
        vec!["reset", "--quiet", "HEAD", "--"]
    } else {
        vec!["rm", "--cached", "--ignore-unmatch", "--"]
    };
    argv.extend(paths.iter().map(String::as_str));
    mutation(repo, &argv, b"", cancel)
}

fn patch(repo: &Path, operation: &str, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let path = path_arg(repo, str_arg(args, "path")?)?;
    let patch = args.get("patch").and_then(Value::as_str).ok_or(INVALID)?;
    if patch.is_empty() || patch.contains('\0') {
        return Err(INVALID.into());
    }
    if patch.len() > MAX_PATCH {
        return Err("limit_exceeded".into());
    }
    let scan = git(
        repo,
        &["apply", "--numstat", "-z", "--recount", "-"],
        patch.as_bytes(),
        cancel,
    )?;
    let mut count = 0;
    for row in text(&scan.stdout)?.split('\0').filter(|s| !s.is_empty()) {
        let name = row.splitn(3, '\t').nth(2).ok_or(INVALID)?;
        if name != path {
            return Err("git_patch_path_mismatch".into());
        }
        count += 1;
    }
    if count != 1 {
        return Err("git_patch_path_mismatch".into());
    }
    let mut check = vec![
        "apply",
        "--cached",
        "--check",
        "--recount",
        "--whitespace=nowarn",
    ];
    if operation == "unstage_patch" {
        check.push("--reverse");
    }
    check.push("-");
    git(repo, &check, patch.as_bytes(), cancel)?;
    check.retain(|a| *a != "--check");
    mutation(repo, &check, patch.as_bytes(), cancel)
}

fn commit_message(args: &Value) -> Reply<String> {
    let summary = str_arg(args, "summary")?.trim();
    if summary.is_empty() || summary.len() > 1000 || summary.contains(['\r', '\n']) {
        return Err("git_commit_summary_required".into());
    }
    let description = args
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    if description.len() > 32 * 1024 || description.contains('\0') {
        return Err(INVALID.into());
    }
    let mut message = summary.to_string();
    if !description.trim().is_empty() {
        message.push_str("\n\n");
        message.push_str(description.trim());
    }
    let coauthors = match args.get("coauthors") {
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| value.as_str().ok_or(INVALID))
            .collect::<Result<Vec<_>, _>>()?,
        Some(Value::String(value)) => value
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect(),
        None | Some(Value::Null) => Vec::new(),
        _ => return Err(INVALID.into()),
    };
    {
        if coauthors.len() > 20 {
            return Err(INVALID.into());
        }
        for author in coauthors {
            if author.len() > 300
                || author.chars().any(char::is_control)
                || !author.ends_with('>')
                || !author.contains('<')
                || !author.contains('@')
            {
                return Err("git_invalid_coauthor".into());
            }
            message.push_str("\n\nCo-authored-by: ");
            message.push_str(author);
        }
    }
    message.push('\n');
    Ok(message)
}

fn commit(repo: &Path, args: &Value, amend: bool, cancel: &AtomicBool) -> Reply<Value> {
    let message = commit_message(args)?;
    let mut argv = vec!["commit", "--file=-"];
    if amend || bool_arg(args, "amend") {
        unpublished(repo, args, cancel)?;
        backup_ref(repo, cancel)?;
        argv.push("--amend");
    }
    mutation(repo, &argv, message.as_bytes(), cancel)
}

pub(super) fn clean(repo: &Path, cancel: &AtomicBool) -> Reply<()> {
    let out = git(
        repo,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        b"",
        cancel,
    )?;
    if out.stdout.is_empty() {
        Ok(())
    } else {
        Err("git_worktree_not_clean".into())
    }
}

fn unpublished(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<()> {
    let head = git(repo, &["rev-parse", "--verify", "HEAD"], b"", cancel)?;
    let head = text(&head.stdout)?.trim();
    let out = git(
        repo,
        &[
            "for-each-ref",
            "--contains",
            head,
            "--format=%(refname)",
            "refs/remotes",
        ],
        b"",
        cancel,
    )?;
    if !out.stdout.is_empty() {
        confirmed(args)?;
    }
    Ok(())
}

fn backup_ref(repo: &Path, cancel: &AtomicBool) -> Reply<String> {
    let head = git(repo, &["rev-parse", "--verify", "HEAD"], b"", cancel)?;
    let head = text(&head.stdout)?.trim();
    backup_oid(repo, head, cancel)
}

fn backup_oid(repo: &Path, head: &str, cancel: &AtomicBool) -> Reply<String> {
    oid(head)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| INVALID)?
        .as_nanos();
    let name = format!("refs/jde-relay/recovery/{stamp}");
    git(repo, &["update-ref", &name, head], b"", cancel)?;
    Ok(name)
}

fn undo_commit(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    unpublished(repo, args, cancel)?;
    let parents = git(
        repo,
        &["rev-list", "--parents", "--max-count=1", "HEAD"],
        b"",
        cancel,
    )?;
    let parents = text(&parents.stdout)?
        .split_whitespace()
        .collect::<Vec<_>>();
    let head = oid(parents.first().copied().ok_or(INVALID)?)?;
    let recovery = backup_oid(repo, head, cancel)?;
    let mut result = if let Some(parent) = parents.get(1) {
        mutation(repo, &["reset", "--soft", oid(parent)?], b"", cancel)?
    } else {
        let symbolic = git(repo, &["symbolic-ref", "--quiet", "HEAD"], b"", cancel)?;
        let branch = reference(text(&symbolic.stdout)?.trim())?;
        if !branch.starts_with("refs/heads/") {
            return Err("git_detached_root_undo_not_supported".into());
        }
        // Deleting only the captured symbolic branch makes HEAD unborn. CAS protects
        // a concurrent commit; the existing index and working tree are untouched.
        mutation(repo, &["update-ref", "-d", branch, head], b"", cancel)?
    };
    result["recovery"] = json!(recovery);
    Ok(result)
}

fn branch(repo: &Path, operation: &str, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let name = reference(str_arg(args, "branch")?)?;
    match operation {
        "create_branch" => {
            let start = args.get("start").and_then(Value::as_str);
            if let Some(start) = start {
                let start = reference(start)?;
                mutation(repo, &["branch", "--", name, start], b"", cancel)
            } else {
                mutation(repo, &["branch", "--", name], b"", cancel)
            }
        }
        "switch_branch" => {
            if bool_arg(args, "stash")
                || args.get("changes").and_then(Value::as_str) == Some("stash")
            {
                confirmed(args)?;
                git(
                    repo,
                    &[
                        "stash",
                        "push",
                        "--include-untracked",
                        "--message",
                        "JDE Apollo branch switch",
                    ],
                    b"",
                    cancel,
                )?;
            }
            let local = format!("refs/heads/{name}");
            let tracking = format!("refs/remotes/{name}");
            if !run(
                repo,
                &["show-ref", "--verify", "--quiet", &local],
                b"",
                cancel,
            )?
            .status
            .success()
                && run(
                    repo,
                    &["show-ref", "--verify", "--quiet", &tracking],
                    b"",
                    cancel,
                )?
                .status
                .success()
            {
                mutation(repo, &["switch", "--track", "--", name], b"", cancel)
            } else {
                mutation(repo, &["switch", "--", name], b"", cancel)
            }
        }
        "rename_branch" => {
            let new = reference(str_arg(args, "name")?)?;
            mutation(repo, &["branch", "--move", "--", name, new], b"", cancel)
        }
        "delete_branch" => {
            confirmed(args)?;
            mutation(repo, &["branch", "--delete", "--", name], b"", cancel)
        }
        _ => Err(INVALID.into()),
    }
}

fn sync(
    root: &Path,
    repo: &Path,
    operation: &str,
    args: &Value,
    auth: Option<&super::super::connections::GitAuth>,
    cancel: &AtomicBool,
) -> Reply<Value> {
    let name = remote(
        args.get("remote")
            .and_then(Value::as_str)
            .unwrap_or("origin"),
    )?;
    let remote_args = if operation == "push" {
        vec!["remote", "get-url", "--push", "--all", name]
    } else {
        vec!["remote", "get-url", name]
    };
    let out = git(repo, &remote_args, b"", cancel)?;
    if text(&out.stdout)?.trim().lines().count() != 1 {
        return Err("git_multiple_push_urls_not_supported".into());
    }
    let actual_url = remote_url_from(text(&out.stdout)?.trim(), root, repo)?;
    if let Some(expected) = args.get("expectedUrl").and_then(Value::as_str)
        && actual_url != remote_url_from(expected, root, repo)?
    {
        return Err("git_remote_changed".into());
    }
    let pull_mode = if operation == "pull" {
        pull_mode(repo, cancel)?
    } else {
        String::new()
    };
    if let Some(auth) = auth {
        return connected_sync(
            repo,
            name,
            &actual_url,
            operation,
            args,
            &pull_mode,
            auth,
            cancel,
        );
    }
    let mut argv = match operation {
        "fetch" => vec!["fetch", "--prune", "--", name],
        "pull" => vec!["pull", &pull_mode, "--", name],
        _ => vec!["push", "--", name],
    };
    let branch = args.get("branch").and_then(Value::as_str);
    if let Some(branch) = branch {
        argv.push(reference(branch)?);
    }
    if operation == "push" && bool_arg(args, "publish") {
        argv = vec!["push", "--set-upstream", "--", name];
        if let Some(branch) = branch {
            argv.push(reference(branch)?);
        } else {
            argv.push("HEAD");
        }
    }
    if bool_arg(args, "tags") {
        if operation == "push" {
            confirmed(args)?;
            argv = vec!["push", "--tags", "--", name];
        }
        if operation == "pull" || bool_arg(args, "forceWithLease") {
            return Err(INVALID.into());
        }
        if operation == "fetch" {
            argv.insert(1, "--tags");
        }
    }
    if operation == "push" && bool_arg(args, "forceWithLease") {
        confirmed(args)?;
        let current;
        let branch = if let Some(branch) = branch {
            reference(branch)?
        } else {
            current = git(repo, &["symbolic-ref", "--short", "HEAD"], b"", cancel)?;
            reference(text(&current.stdout)?.trim())?
        };
        let tracked = format!("refs/remotes/{name}/{branch}");
        let expected = git(repo, &["rev-parse", "--verify", &tracked], b"", cancel)?;
        let lease = format!(
            "--force-with-lease=refs/heads/{branch}:{}",
            oid(text(&expected.stdout)?.trim())?
        );
        return network_mutation(
            repo,
            &["push", &lease, "--", name, branch],
            &actual_url,
            auth,
            cancel,
        );
    }
    if operation == "pull" {
        clean(repo, cancel)?;
    }
    network_mutation(repo, &argv, &actual_url, auth, cancel)
}

fn connected_sync(
    repo: &Path,
    name: &str,
    url: &str,
    operation: &str,
    args: &Value,
    pull_mode: &str,
    auth: &super::super::connections::GitAuth,
    cancel: &AtomicBool,
) -> Reply<Value> {
    let branch_output;
    let branch = if let Some(branch) = args.get("branch").and_then(Value::as_str) {
        reference(branch)?
    } else if operation == "fetch" || (operation == "push" && bool_arg(args, "tags")) {
        ""
    } else {
        branch_output = git(repo, &["symbolic-ref", "--short", "HEAD"], b"", cancel)?;
        reference(text(&branch_output.stdout)?.trim())?
    };
    let upstream_output;
    let branch = if operation == "pull" && args.get("branch").is_none() {
        upstream_output = run(
            repo,
            &["config", "--get", &format!("branch.{branch}.merge")],
            b"",
            cancel,
        )?;
        if upstream_output.status.success() {
            reference(
                text(&upstream_output.stdout)?
                    .trim()
                    .strip_prefix("refs/heads/")
                    .ok_or(INVALID)?,
            )?
        } else {
            branch
        }
    } else {
        branch
    };
    if operation == "fetch" || operation == "pull" {
        if operation == "pull" {
            clean(repo, cancel)?;
        }
        let refspec = if operation == "fetch" && args.get("branch").is_none() {
            format!("+refs/heads/*:refs/remotes/{name}/*")
        } else {
            format!("+refs/heads/{branch}:refs/remotes/{name}/{branch}")
        };
        let mut argv = vec!["fetch", "--prune"];
        if bool_arg(args, "tags") {
            argv.push("--tags");
        }
        argv.extend(["--", url, &refspec]);
        let fetched = network_mutation(repo, &argv, url, Some(auth), cancel)?;
        if operation == "fetch" {
            return Ok(fetched);
        }
        let tracking = format!("refs/remotes/{name}/{branch}");
        return match pull_mode {
            "--rebase" => mutation(repo, &["rebase", "--", &tracking], b"", cancel),
            "--rebase=merges" => mutation(
                repo,
                &["rebase", "--rebase-merges", "--", &tracking],
                b"",
                cancel,
            ),
            flag => mutation(repo, &["merge", flag, "--", &tracking], b"", cancel),
        };
    }
    if bool_arg(args, "tags") {
        confirmed(args)?;
        if bool_arg(args, "forceWithLease") {
            return Err(INVALID.into());
        }
        return network_mutation(
            repo,
            &["push", "--tags", "--", url],
            url,
            Some(auth),
            cancel,
        );
    }
    let pushed = git(
        repo,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")],
        b"",
        cancel,
    )?;
    let pushed = oid(text(&pushed.stdout)?.trim())?;
    let tracking_ref = format!("refs/remotes/{name}/{branch}");
    let old_tracking = run(repo, &["rev-parse", "--verify", &tracking_ref], b"", cancel)?;
    let expected_tracking = if old_tracking.status.success() {
        oid(text(&old_tracking.stdout)?.trim())?.to_string()
    } else {
        "0".repeat(pushed.len())
    };
    let refspec = format!("{pushed}:refs/heads/{branch}");
    let lease;
    let mut argv = vec!["push"];
    if bool_arg(args, "forceWithLease") {
        confirmed(args)?;
        if !old_tracking.status.success() {
            return Err("git_remote_tracking_required".into());
        }
        lease = format!(
            "--force-with-lease=refs/heads/{branch}:{}",
            expected_tracking
        );
        argv.push(&lease);
    }
    argv.extend(["--", url, &refspec]);
    let mut result = network_mutation(repo, &argv, url, Some(auth), cancel)?;
    if let Err(error) = git(
        repo,
        &["update-ref", &tracking_ref, pushed, &expected_tracking],
        b"",
        cancel,
    ) {
        result["warnings"] = json!(format!("git_push_succeeded_tracking_failed: {error}"));
    }
    if bool_arg(args, "publish") {
        let local = git(
            repo,
            &[
                "config",
                "--local",
                &format!("branch.{branch}.remote"),
                name,
            ],
            b"",
            cancel,
        )
        .and_then(|_| {
            git(
                repo,
                &[
                    "config",
                    "--local",
                    &format!("branch.{branch}.merge"),
                    &format!("refs/heads/{branch}"),
                ],
                b"",
                cancel,
            )
        });
        if let Err(error) = local {
            result["warnings"] = json!(format!("git_push_succeeded_tracking_failed: {error}"));
        }
    }
    Ok(result)
}

fn pull_mode(repo: &Path, cancel: &AtomicBool) -> Reply<String> {
    let branch = run(repo, &["symbolic-ref", "--short", "HEAD"], b"", cancel)?;
    let branch = text(&branch.stdout)?.trim();
    let branch_key = format!("branch.{branch}.rebase");
    let configured = run(repo, &["config", "--get", &branch_key], b"", cancel)?;
    let configured = if configured.status.success() {
        configured
    } else {
        run(repo, &["config", "--get", "pull.rebase"], b"", cancel)?
    };
    match text(&configured.stdout)?.trim() {
        "true" => return Ok("--rebase".into()),
        "merges" => return Ok("--rebase=merges".into()),
        "interactive" => return Err("git_interactive_pull_not_supported".into()),
        "false" | "" => {}
        _ => return Err("git_invalid_pull_preference".into()),
    }
    let ff = run(repo, &["config", "--get", "pull.ff"], b"", cancel)?;
    Ok(match text(&ff.stdout)?.trim() {
        "false" => "--no-ff",
        "true" => "--ff",
        _ => "--ff-only",
    }
    .into())
}

fn resume(repo: &Path, action: &str, cancel: &AtomicBool) -> Reply<Value> {
    let operation =
        inspect::current_operation(repo, cancel)?.ok_or("git_no_operation_in_progress")?;
    if operation == "reorder" {
        if action != "abort" {
            return Err("git_reorder_recovery_required".into());
        }
        let pending = pending_reorder(repo, cancel)?;
        let mut result = mutation(repo, &["reset", "--keep", &pending], b"", cancel)?;
        git(repo, &["update-ref", "-d", &pending], b"", cancel)?;
        result["restoredHistory"] = json!(true);
        return Ok(result);
    }
    let command = match operation {
        "cherry_pick" => "cherry-pick",
        other => other,
    };
    let flag = if action == "abort" {
        "--abort"
    } else {
        "--continue"
    };
    let pending = if command == "cherry-pick" {
        pending_reorder(repo, cancel).ok()
    } else {
        None
    };
    let mut result = mutation(repo, &[command, flag], b"", cancel)?;
    if let Some(pending) = pending {
        let recovery = run(repo, &["rev-parse", "--verify", &pending], b"", cancel)?;
        if recovery.status.success() {
            let recovery = text(&recovery.stdout)?.trim();
            if action == "abort" {
                git(repo, &["reset", "--keep", recovery], b"", cancel)?;
                result["restoredHistory"] = json!(true);
            }
            if action == "abort"
                || matches!(
                    inspect::current_operation(repo, cancel)?,
                    None | Some("reorder")
                )
            {
                git(repo, &["update-ref", "-d", &pending], b"", cancel)?;
            }
        }
    }
    Ok(result)
}

pub(super) fn pending_reorder(repo: &Path, cancel: &AtomicBool) -> Reply<String> {
    let out = git(repo, &["symbolic-ref", "--quiet", "HEAD"], b"", cancel)?;
    let branch = text(&out.stdout)?
        .trim()
        .strip_prefix("refs/heads/")
        .ok_or("git_detached_head")?;
    Ok(format!("refs/jde-relay/pending-reorder/{branch}"))
}

fn stash(repo: &Path, operation: &str, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    if operation == "stash_push" {
        let message = args
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("JDE Apollo stash");
        if message.len() > 1000 || message.contains('\0') {
            return Err(INVALID.into());
        }
        let mut argv = vec!["stash", "push", "--message", message];
        if args
            .get("includeUntracked")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            argv.push("--include-untracked");
        }
        return mutation(repo, &argv, b"", cancel);
    }
    let index = args.get("index").and_then(Value::as_u64).unwrap_or(0);
    if index > 10000 {
        return Err(INVALID.into());
    }
    let target = format!("stash@{{{index}}}");
    if operation == "stash_drop" {
        confirmed(args)?;
        let head = git(repo, &["rev-parse", "--verify", &target], b"", cancel)?;
        let head = text(&head.stdout)?.trim();
        let backup = format!("refs/jde-relay/stashes/{head}");
        git(repo, &["update-ref", &backup, head], b"", cancel)?;
        mutation(repo, &["stash", "drop", &target], b"", cancel)
    } else {
        mutation(repo, &["stash", "apply", "--index", &target], b"", cancel)
    }
}

fn tag(
    root: &Path,
    repo: &Path,
    operation: &str,
    args: &Value,
    auth: Option<&super::super::connections::GitAuth>,
    cancel: &AtomicBool,
) -> Reply<Value> {
    let name = reference(str_arg(args, "name")?)?;
    if operation == "delete_tag" {
        confirmed(args)?;
        return mutation(repo, &["tag", "--delete", "--", name], b"", cancel);
    }
    if operation == "push_tag" {
        let remote = remote(
            args.get("remote")
                .and_then(Value::as_str)
                .unwrap_or("origin"),
        )?;
        let out = git(
            repo,
            &["remote", "get-url", "--push", "--all", remote],
            b"",
            cancel,
        )?;
        if text(&out.stdout)?.trim().lines().count() != 1 {
            return Err("git_multiple_push_urls_not_supported".into());
        }
        let url = remote_url_from(text(&out.stdout)?.trim(), root, repo)?;
        if let Some(expected) = args.get("expectedUrl").and_then(Value::as_str)
            && url != remote_url_from(expected, root, repo)?
        {
            return Err("git_remote_changed".into());
        }
        let name = format!("refs/tags/{name}");
        let destination = if auth.is_some() { url.as_str() } else { remote };
        return network_mutation(
            repo,
            &["push", "--", destination, &name],
            &url,
            auth,
            cancel,
        );
    }
    let target = args
        .get("commit")
        .or_else(|| args.get("target"))
        .and_then(Value::as_str)
        .unwrap_or("HEAD");
    if target != "HEAD" {
        oid(target)?;
    }
    let message = args.get("message").and_then(Value::as_str).unwrap_or("");
    if message.is_empty() {
        mutation(repo, &["tag", "--", name, target], b"", cancel)
    } else {
        if message.len() > 8192 || message.contains('\0') {
            return Err(INVALID.into());
        }
        mutation(
            repo,
            &["tag", "--annotate", "--file=-", "--", name, target],
            message.as_bytes(),
            cancel,
        )
    }
}

fn set_remote(
    root: &Path,
    repo: &Path,
    operation: &str,
    args: &Value,
    cancel: &AtomicBool,
) -> Reply<Value> {
    let name = remote(str_arg(args, "name")?)?;
    if operation == "remove_remote" {
        confirmed(args)?;
        return mutation(repo, &["remote", "remove", name], b"", cancel);
    }
    let url = remote_url_from(str_arg(args, "url")?, root, repo)?;
    let existing = run(repo, &["remote", "get-url", name], b"", cancel)?
        .status
        .success();
    if existing && bool_arg(args, "expectedAbsent") {
        return Err("git_remote_already_exists".into());
    }
    mutation(
        repo,
        &[
            "remote",
            if existing { "set-url" } else { "add" },
            "--",
            name,
            &url,
        ],
        b"",
        cancel,
    )
}

fn set_config(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let key = str_arg(args, "key")?;
    if !inspect::CONFIG_KEYS.contains(&key) {
        return Err(INVALID.into());
    }
    if args.get("value").is_some_and(Value::is_null) {
        let out = run(
            repo,
            &["config", "--local", "--unset-all", key],
            b"",
            cancel,
        )?;
        return if out.status.success() || out.status.code() == Some(5) {
            Ok(json!({"ok":true}))
        } else {
            Err("git_config_unavailable".into())
        };
    }
    let value = str_arg(args, "value")?;
    if value.len() > 1000 || value.chars().any(char::is_control) {
        return Err(INVALID.into());
    }
    mutation(repo, &["config", "--local", key, value], b"", cancel)
}

fn reset(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    confirmed(args)?;
    unpublished(repo, args, cancel)?;
    let target = oid(str_arg(args, "commit")?)?;
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("mixed");
    let flag = match mode {
        "soft" => "--soft",
        "mixed" => "--mixed",
        _ => return Err("git_hard_reset_not_supported".into()),
    };
    let recovery = backup_ref(repo, cancel)?;
    let snapshot = if mode == "mixed" {
        snapshot_worktree(repo, cancel)?
    } else {
        None
    };
    let mut value = mutation(repo, &["reset", flag, target], b"", cancel)?;
    value["recovery"] = json!(recovery);
    value["worktreeRecovery"] = json!(snapshot);
    Ok(value)
}

fn snapshot_worktree(repo: &Path, cancel: &AtomicBool) -> Reply<Option<String>> {
    let out = git(
        repo,
        &["stash", "create", "JDE Apollo reset recovery"],
        b"",
        cancel,
    )?;
    let object = text(&out.stdout)?.trim();
    if object.is_empty() {
        return Ok(None);
    }
    oid(object)?;
    let reference = format!("refs/jde-relay/worktrees/{object}");
    git(repo, &["update-ref", &reference, object], b"", cancel)?;
    Ok(Some(object.to_string()))
}

fn discard(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    confirmed(args)?;
    let selected = paths(repo, args)?;
    let mut status = vec![
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--",
    ];
    status.extend(selected.iter().map(String::as_str));
    if git(repo, &status, b"", cancel)?.stdout.is_empty() {
        return Err("git_no_changes_to_discard".into());
    }
    // A selected-path stash is durable and preserves both the index and untracked content.
    // It is retained until the user explicitly applies/drops it; external changes are not reset.
    let mut argv = vec![
        "stash",
        "push",
        "--include-untracked",
        "--message",
        "JDE Apollo discard recovery",
        "--",
    ];
    argv.extend(selected.iter().map(String::as_str));
    git(repo, &argv, b"", cancel)?;
    let stash = git(repo, &["rev-parse", "--verify", "refs/stash"], b"", cancel)?;
    Ok(
        json!({"ok":true,"recovery":text(&stash.stdout)?.trim(),"message":"git_discard_saved_in_stash"}),
    )
}

fn recover_discard(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    let target = oid(str_arg(args, "recovery")?)?;
    mutation(repo, &["stash", "apply", "--index", target], b"", cancel)
}

fn squash(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    confirmed(args)?;
    clean(repo, cancel)?;
    unpublished(repo, args, cancel)?;
    commit_message(args)?;
    let count = args
        .get("count")
        .and_then(Value::as_u64)
        .filter(|n| (2..=100).contains(n))
        .ok_or(INVALID)?;
    let expression = format!("HEAD~{count}");
    let base = git(repo, &["rev-parse", "--verify", &expression], b"", cancel)?;
    let base = text(&base.stdout)?.trim();
    if let Some(selected) = args.get("commits") {
        let selected = selected
            .as_array()
            .filter(|v| v.len() == count as usize)
            .ok_or(INVALID)?;
        let mut selected = selected
            .iter()
            .map(|value| oid(value.as_str().ok_or(INVALID)?).map(str::to_string))
            .collect::<Reply<Vec<_>>>()?;
        let actual = git(repo, &["rev-list", &format!("{base}..HEAD")], b"", cancel)?;
        let mut actual = text(&actual.stdout)?
            .lines()
            .map(str::to_string)
            .collect::<Vec<_>>();
        selected.sort();
        actual.sort();
        if selected != actual {
            return Err("git_squash_requires_exact_linear_tip".into());
        }
    }
    let merges = git(
        repo,
        &["rev-list", "--merges", &format!("{base}..HEAD")],
        b"",
        cancel,
    )?;
    if !merges.stdout.is_empty() {
        return Err("git_linear_history_required".into());
    }
    // Reset remains recoverable through the durable recovery ref even when a hook rejects commit.
    let recovery = backup_ref(repo, cancel)?;
    let committed = git(repo, &["reset", "--soft", base], b"", cancel)
        .and_then(|_| commit(repo, args, false, cancel));
    match committed {
        Ok(mut value) => {
            value["recovery"] = json!(recovery);
            Ok(value)
        }
        Err(error) => {
            let cleanup = AtomicBool::new(false);
            let _ = git(repo, &["reset", "--soft", &recovery], b"", &cleanup);
            Err(format!("{error}; recovery={recovery}"))
        }
    }
}

fn reorder(repo: &Path, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    confirmed(args)?;
    clean(repo, cancel)?;
    unpublished(repo, args, cancel)?;
    let commits = args
        .get("commits")
        .and_then(Value::as_array)
        .filter(|v| (2..=50).contains(&v.len()))
        .ok_or(INVALID)?;
    let desired = commits
        .iter()
        .map(|v| oid(v.as_str().ok_or(INVALID)?).map(str::to_string))
        .collect::<Reply<Vec<_>>>()?;
    let base_expr = format!("HEAD~{}", desired.len());
    let out = git(repo, &["rev-parse", "--verify", &base_expr], b"", cancel)?;
    let base = text(&out.stdout)?.trim();
    let merges = git(
        repo,
        &["rev-list", "--merges", &format!("{base}..HEAD")],
        b"",
        cancel,
    )?;
    if !merges.stdout.is_empty() {
        return Err("git_linear_history_required".into());
    }
    let out = git(
        repo,
        &[
            "rev-list",
            "--reverse",
            "--no-merges",
            &format!("{base}..HEAD"),
        ],
        b"",
        cancel,
    )?;
    let actual = text(&out.stdout)?
        .lines()
        .map(str::to_string)
        .collect::<Vec<_>>();
    let mut a = actual.clone();
    let mut b = desired.clone();
    a.sort();
    b.sort();
    if a != b || a.len() != desired.len() {
        return Err("git_reorder_requires_exact_linear_tip".into());
    }
    let recovery = backup_ref(repo, cancel)?;
    let pending = pending_reorder(repo, cancel)?;
    let original = git(repo, &["rev-parse", "--verify", "HEAD"], b"", cancel)?;
    git(
        repo,
        &["update-ref", &pending, text(&original.stdout)?.trim()],
        b"",
        cancel,
    )?;
    let mut argv = vec!["cherry-pick"];
    argv.extend(desired.iter().map(String::as_str));
    let applied = git(repo, &["reset", "--keep", base], b"", cancel)
        .and_then(|_| mutation(repo, &argv, b"", cancel));
    match applied {
        Ok(mut value) => {
            git(repo, &["update-ref", "-d", &pending], b"", cancel)?;
            value["recovery"] = json!(recovery);
            Ok(value)
        }
        Err(error) => {
            let cleanup = AtomicBool::new(false);
            if inspect::current_operation(repo, &cleanup).ok().flatten() == Some("reorder")
                && git(repo, &["reset", "--keep", &recovery], b"", &cleanup).is_ok()
            {
                let _ = git(repo, &["update-ref", "-d", &pending], b"", &cleanup);
            }
            Err(format!("{error}; recovery={recovery}"))
        }
    }
}
