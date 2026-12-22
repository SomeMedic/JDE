//! Pull-request checkout fetches a host-defined ref and preserves existing local work.

use super::*;

pub(super) fn checkout(
    root: &Path,
    repo: &Path,
    args: &Value,
    auth: Option<&super::super::connections::GitAuth>,
    cancel: &AtomicBool,
) -> Reply<Value> {
    confirmed(args)?;
    let number = args
        .get("number")
        .and_then(Value::as_u64)
        .filter(|number| *number > 0 && *number <= 1_000_000_000)
        .ok_or(INVALID)?;
    let remote = remote(
        args.get("remote")
            .and_then(Value::as_str)
            .unwrap_or("origin"),
    )?;
    let default_branch = format!("pr/{number}");
    let branch = reference(
        args.get("branch")
            .and_then(Value::as_str)
            .unwrap_or(&default_branch),
    )?;
    if inspect::current_operation(repo, cancel)?.is_some() {
        return Err("git_operation_in_progress".into());
    }
    super::mutate::clean(repo, cancel)?;
    let remote_output = git(repo, &["remote", "get-url", remote], b"", cancel)?;
    let url = remote_url_from(text(&remote_output.stdout)?.trim(), root, repo)?;
    if let Some(expected) = args.get("expectedUrl").and_then(Value::as_str)
        && url != remote_url_from(expected, root, repo)?
    {
        return Err("git_remote_changed".into());
    }
    validate_repository(&url, args)?;
    let tracking = format!("refs/remotes/{remote}/pull/{number}/head");
    let refspec = format!("+refs/pull/{number}/head:{tracking}");
    let destination = if auth.is_some() { url.as_str() } else { remote };
    network_mutation(
        repo,
        &["fetch", "--", destination, &refspec],
        &url,
        auth,
        cancel,
    )?;
    let fetched = git(repo, &["rev-parse", "--verify", &tracking], b"", cancel)?;
    let fetched = oid(text(&fetched.stdout)?.trim())?;
    // A long fetch can overlap an external editor write; recheck before switching.
    super::mutate::clean(repo, cancel)?;
    let local = format!("refs/heads/{branch}");
    let existing = run(repo, &["rev-parse", "--verify", &local], b"", cancel)?;
    if existing.status.success() {
        let previous = oid(text(&existing.stdout)?.trim())?;
        if previous != fetched
            && !run(
                repo,
                &["merge-base", "--is-ancestor", previous, fetched],
                b"",
                cancel,
            )?
            .status
            .success()
        {
            return Err("git_pr_branch_has_local_changes".into());
        }
        git(repo, &["switch", "--", branch], b"", cancel)?;
        if previous != fetched {
            git(repo, &["merge", "--ff-only", "--", fetched], b"", cancel)?;
        }
    } else {
        git(
            repo,
            &["switch", "--create", branch, "--", fetched],
            b"",
            cancel,
        )?;
    }
    let actual = git(repo, &["rev-parse", "--verify", "HEAD"], b"", cancel)?;
    if text(&actual.stdout)?.trim() != fetched {
        return Err("git_pr_branch_has_local_changes".into());
    }
    Ok(json!({"ok":true,"branch":branch,"number":number,"oid":fetched}))
}

fn validate_repository(remote: &str, args: &Value) -> Reply<()> {
    let (Some(owner), Some(name)) = (
        args.get("owner").and_then(Value::as_str),
        args.get("name").and_then(Value::as_str),
    ) else {
        return Ok(());
    };
    if owner.is_empty() || name.is_empty() {
        return Ok(());
    }
    if [owner, name].iter().any(|value| {
        value.len() > 200
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    }) {
        return Err(INVALID.into());
    }
    let path = if remote.starts_with("https://") || remote.starts_with("ssh://") {
        url::Url::parse(remote)
            .map_err(|_| INVALID)?
            .path()
            .to_string()
    } else if let Some((host, path)) = remote.split_once(':')
        && host.contains('@')
        && !host.contains('/')
    {
        path.to_string()
    } else {
        return Err("git_pull_request_repository_mismatch".into());
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if !path.eq_ignore_ascii_case(&format!("{owner}/{name}")) {
        return Err("git_pull_request_repository_mismatch".into());
    }
    Ok(())
}
