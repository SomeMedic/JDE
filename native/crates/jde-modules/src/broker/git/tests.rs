use super::*;
use std::fs;
use std::sync::atomic::Ordering;

struct Fixture {
    dir: tempfile::TempDir,
    root: PathBuf,
    cancel: AtomicBool,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let fixture = Self {
            dir,
            root,
            cancel: AtomicBool::new(false),
        };
        fixture.raw(&["init", "--initial-branch=main"]);
        fixture.raw(&["config", "user.name", "Apollo Test"]);
        fixture.raw(&["config", "user.email", "relay@example.invalid"]);
        fixture.raw(&["config", "commit.gpgsign", "false"]);
        fixture.raw(&["config", "tag.gpgsign", "false"]);
        fixture.raw(&["config", "core.autocrlf", "false"]);
        fixture.raw(&["config", "core.fsmonitor", "false"]);
        fixture.raw(&[
            "config",
            "core.hooksPath",
            fixture.root.join(".git/hooks").to_str().unwrap(),
        ]);
        fixture
    }
    fn raw(&self, args: &[&str]) -> String {
        let out = Command::new("/usr/bin/git")
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn invoke(&self, op: &str, args: Value) -> Reply<Value> {
        handle(&self.root, op, &args, &self.cancel)
    }
    fn call(&self, op: &str, args: Value) -> Value {
        self.invoke(op, args)
            .unwrap_or_else(|e| panic!("{op}: {e}"))
    }
    fn write(&self, path: &str, value: &str) {
        fs::write(self.root.join(path), value).unwrap();
    }
    fn seed(&self) {
        self.write("file.txt", "one\ntwo\nthree\n");
        self.raw(&["add", "file.txt"]);
        self.raw(&["commit", "-m", "Initial"]);
    }
    fn oid(&self) -> String {
        self.raw(&["rev-parse", "HEAD"]).trim().to_string()
    }
}

#[test]
fn git_broker_unborn_status_and_commit_preserve_unselected_files() {
    let f = Fixture::new();
    f.write("first.txt", "first");
    f.write("second.txt", "second");
    let status = f.call("status", json!({}));
    assert_eq!(status["repository"]["branch"], "main");
    assert_eq!(status["files"].as_array().unwrap().len(), 2);
    f.call("stage", json!({"paths":["first.txt"]}));
    f.call("commit", json!({"summary":"First"}));
    assert_eq!(f.raw(&["ls-tree", "--name-only", "HEAD"]), "first.txt\n");
    assert_eq!(
        fs::read_to_string(f.root.join("second.txt")).unwrap(),
        "second"
    );
}

#[test]
fn git_broker_unicode_spaces_tabs_and_newline_paths() {
    let f = Fixture::new();
    for name in ["Русский файл.rs", "tab\tfile", "new\nline", "-leading"] {
        f.write(name, "text");
    }
    let status = f.call("status", json!({}));
    let files = status["files"].as_array().unwrap();
    assert_eq!(files.len(), 4);
    assert!(files.iter().any(|v| v["path"] == "new\nline"));
    f.call(
        "stage",
        json!({"paths":["Русский файл.rs","tab\tfile","new\nline","-leading"]}),
    );
    f.call("commit", json!({"summary":"Paths"}));
    assert_eq!(f.call("status", json!({}))["total"], 0);
}

#[test]
fn git_broker_status_rename_retains_original_path() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["mv", "file.txt", "renamed file.txt"]);
    let files = f.call("status", json!({}))["files"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(files[0]["path"], "renamed file.txt");
    assert_eq!(files[0]["oldPath"], "file.txt");
    f.call("unstage", json!({"paths":["renamed file.txt"]}));
    assert!(f.raw(&["diff", "--cached", "--name-only"]).is_empty());
}

#[test]
fn git_broker_mixed_index_stage_and_unstage() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "staged\ntwo\nthree\n");
    f.call("stage", json!({"paths":["file.txt"]}));
    f.write("file.txt", "unstaged\ntwo\nthree\n");
    let status = f.call("status", json!({}));
    assert_eq!(status["files"][0]["indexStatus"], "M");
    assert_eq!(status["files"][0]["worktreeStatus"], "M");
    assert!(
        f.call("diff", json!({"path":"file.txt","staged":true}))["patch"]
            .as_str()
            .unwrap()
            .contains("+staged")
    );
    f.call("unstage", json!({"paths":["file.txt"]}));
    assert_eq!(f.raw(&["show", ":file.txt"]), "one\ntwo\nthree\n");
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "unstaged\ntwo\nthree\n"
    );
}

#[test]
fn git_broker_partial_patch_changes_only_the_index() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "ONE\ntwo\nTHREE\n");
    let patch = "diff --git a/file.txt b/file.txt\n--- a/file.txt\n+++ b/file.txt\n@@ -1,3 +1,3 @@\n-one\n+ONE\n two\n three\n";
    f.call("stage_patch", json!({"path":"file.txt","patch":patch}));
    assert_eq!(f.raw(&["show", ":file.txt"]), "ONE\ntwo\nthree\n");
    f.call("unstage_patch", json!({"path":"file.txt","patch":patch}));
    assert_eq!(f.raw(&["show", ":file.txt"]), "one\ntwo\nthree\n");
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "ONE\ntwo\nTHREE\n"
    );
}

#[test]
fn git_broker_patch_refuses_another_target() {
    let f = Fixture::new();
    f.seed();
    let patch = "diff --git a/other b/other\nnew file mode 100644\n--- /dev/null\n+++ b/other\n@@ -0,0 +1 @@\n+wrong\n";
    assert_eq!(
        f.invoke("stage_patch", json!({"path":"file.txt","patch":patch})),
        Err("git_patch_path_mismatch".into())
    );
    assert_eq!(f.call("status", json!({}))["total"], 0);
}

#[test]
fn git_broker_unstage_in_unborn_repo_keeps_file() {
    let f = Fixture::new();
    f.write("file.txt", "working");
    f.call("stage", json!({"paths":["file.txt"]}));
    f.call("unstage", json!({"paths":["file.txt"]}));
    assert!(f.raw(&["ls-files"]).is_empty());
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "working"
    );
}

#[test]
fn git_broker_commit_description_and_coauthors() {
    let f = Fixture::new();
    f.write("new", "new");
    f.call("stage", json!({"paths":["new"]}));
    f.call("commit",json!({"summary":"Subject","description":"Body","coauthors":["Another <another@example.invalid>"]}));
    let body = f.raw(&["log", "-1", "--format=%B"]);
    assert!(body.contains("Subject\n\nBody"));
    assert!(body.contains("Co-authored-by: Another <another@example.invalid>"));
}

#[test]
fn git_broker_invalid_commit_retains_staged_content() {
    let f = Fixture::new();
    f.write("new", "new");
    f.call("stage", json!({"paths":["new"]}));
    assert!(
        f.invoke("commit", json!({"summary":"bad\nsubject"}))
            .is_err()
    );
    assert!(f.raw(&["ls-files"]).contains("new"));
}

#[test]
fn git_broker_branch_lifecycle_and_dirty_switch_refusal() {
    let f = Fixture::new();
    f.seed();
    f.call("create_branch", json!({"branch":"feature"}));
    f.call("switch_branch", json!({"branch":"feature"}));
    assert_eq!(
        f.call("status", json!({}))["repository"]["branch"],
        "feature"
    );
    f.call(
        "rename_branch",
        json!({"branch":"feature","name":"renamed"}),
    );
    f.call("switch_branch", json!({"branch":"main"}));
    assert!(
        f.invoke("delete_branch", json!({"branch":"renamed"}))
            .is_err()
    );
    f.call(
        "delete_branch",
        json!({"branch":"renamed","confirmed":true}),
    );
    assert_eq!(f.call("branches", json!({})).as_array().unwrap().len(), 1);
}

#[test]
fn git_broker_merge_conflict_continue_and_abort() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["switch", "-c", "feature"]);
    f.write("file.txt", "feature\n");
    f.raw(&["commit", "-am", "Feature"]);
    f.raw(&["switch", "main"]);
    f.write("file.txt", "main\n");
    f.raw(&["commit", "-am", "Main"]);
    assert!(f.invoke("merge", json!({"branch":"feature"})).is_err());
    let status = f.call("status", json!({}));
    assert_eq!(status["repository"]["operation"], "merge");
    assert_eq!(status["files"][0]["conflict"], true);
    f.call("abort", json!({}));
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "main\n"
    );
    assert!(f.invoke("merge", json!({"branch":"feature"})).is_err());
    f.write("file.txt", "resolved\n");
    f.call("stage", json!({"paths":["file.txt"]}));
    f.call("continue", json!({}));
    assert_eq!(
        f.call("status", json!({}))["repository"]["operation"],
        Value::Null
    );
}

#[test]
fn git_broker_rebase_conflict_can_abort() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["switch", "-c", "feature"]);
    f.write("file.txt", "feature\n");
    f.raw(&["commit", "-am", "Feature"]);
    f.raw(&["switch", "main"]);
    f.write("file.txt", "main\n");
    f.raw(&["commit", "-am", "Main"]);
    f.raw(&["switch", "feature"]);
    let head = f.oid();
    assert!(f.invoke("rebase", json!({"branch":"main"})).is_err());
    assert_eq!(
        f.call("status", json!({}))["repository"]["operation"],
        "rebase"
    );
    f.call("abort", json!({}));
    assert_eq!(f.oid(), head);
}

#[test]
fn git_broker_stash_roundtrip_preserves_mixed_index_and_untracked() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "stage\n");
    f.call("stage", json!({"paths":["file.txt"]}));
    f.write("file.txt", "working\n");
    f.write("untracked", "kept");
    f.call("stash_push", json!({"message":"Saved"}));
    assert_eq!(f.call("status", json!({}))["total"], 0);
    assert_eq!(f.call("stashes", json!({})).as_array().unwrap().len(), 1);
    f.call("stash_apply", json!({"index":0}));
    assert_eq!(f.raw(&["show", ":file.txt"]), "stage\n");
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "working\n"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("untracked")).unwrap(),
        "kept"
    );
    assert!(f.invoke("stash_drop", json!({})).is_err());
    f.call("stash_drop", json!({"confirmed":true}));
    assert!(f.call("stashes", json!({})).as_array().unwrap().is_empty());
}

#[test]
fn git_broker_discard_is_scoped_and_recoverable() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "changed\n");
    f.write("other", "untouched");
    assert!(f.invoke("discard", json!({"paths":["file.txt"]})).is_err());
    let result = f.call("discard", json!({"paths":["file.txt"],"confirmed":true}));
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("other")).unwrap(),
        "untouched"
    );
    f.call("recover_discard", json!({"recovery":result["recovery"]}));
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "changed\n"
    );
}

#[test]
fn git_broker_history_paginates_and_searches_literal_text() {
    let f = Fixture::new();
    f.seed();
    for n in 0..4 {
        f.write("file.txt", &format!("{n}\n"));
        f.raw(&["commit", "-am", &format!("Change [{n}]")]);
    }
    let page = f.call("history", json!({"limit":2,"skip":0}));
    assert_eq!(page["commits"].as_array().unwrap().len(), 2);
    assert_eq!(page["hasMore"], true);
    assert_eq!(page["commits"][0]["summary"], "Change [3]");
    assert_eq!(
        f.call("history", json!({"query":"[2]"}))["commits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn git_broker_status_pagination_reports_total() {
    let f = Fixture::new();
    for n in 0..9 {
        f.write(&format!("file-{n}"), "content");
    }
    let page = f.call("status", json!({"offset":3,"limit":2}));
    assert_eq!(page["total"], 9);
    assert_eq!(page["files"].as_array().unwrap().len(), 2);
    assert_eq!(page["hasMore"], true);
    assert_eq!(page["offset"], 3);
}

#[test]
fn git_broker_binary_and_large_diffs_are_explicit() {
    let f = Fixture::new();
    fs::write(f.root.join("binary"), [0, 1, 2, 3]).unwrap();
    assert_eq!(f.call("diff", json!({"path":"binary"}))["binary"], true);
    fs::write(f.root.join("large"), vec![b'a'; MAX_PATCH + 1]).unwrap();
    assert_eq!(f.call("diff", json!({"path":"large"}))["tooLarge"], true);
}

#[test]
fn git_broker_does_not_accept_parent_or_git_metadata_paths() {
    let f = Fixture::new();
    for path in [
        "../escape",
        ".git/config",
        "dir/../../escape",
        "/tmp/file",
        ".",
    ] {
        assert!(
            f.invoke("stage", json!({"paths":[path]})).is_err(),
            "{path}"
        );
    }
    assert!(f.invoke("status", json!({"repo":".."})).is_err());
    assert!(f.invoke("status", json!({"repo":".git"})).is_err());
}

#[test]
fn git_broker_does_not_follow_outside_symlinks() {
    let f = Fixture::new();
    let external = tempfile::tempdir().unwrap();
    fs::write(external.path().join("secret"), "secret").unwrap();
    std::os::unix::fs::symlink(external.path(), f.root.join("outside")).unwrap();
    assert!(
        f.invoke("stage", json!({"paths":["outside/secret"]}))
            .is_err()
    );
    assert!(f.invoke("status", json!({"repo":"outside"})).is_err());
    std::os::unix::fs::symlink(f.root.join(".git"), f.root.join("metadata")).unwrap();
    assert!(f.invoke("diff", json!({"path":"metadata/config"})).is_err());
    assert!(f.invoke("stage", json!({"paths":[".GIT/config"]})).is_err());
}

#[test]
fn git_broker_remote_creation_wont_replace_existing_origin() {
    let f = Fixture::new();
    f.seed();
    f.call(
        "set_remote",
        json!({"name":"origin","url":"https://example.invalid/original","expectedAbsent":true}),
    );
    assert_eq!(f.invoke("set_remote",json!({"name":"origin","url":"https://example.invalid/replacement","expectedAbsent":true})),Err("git_remote_already_exists".into()));
    assert_eq!(
        f.raw(&["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/original"
    );
}

#[test]
fn git_broker_commit_hook_failure_preserves_index() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    f.seed();
    let head = f.oid();
    f.write("file.txt", "staged\n");
    f.call("stage", json!({"paths":["file.txt"]}));
    let hook = f.root.join(".git/hooks/pre-commit");
    fs::write(
        &hook,
        "#!/bin/sh\necho 'Apollo test rejected commit' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let error = f
        .invoke("commit", json!({"summary":"Rejected"}))
        .unwrap_err();
    assert!(error.contains("Apollo test rejected commit"));
    assert_eq!(f.oid(), head);
    assert_eq!(f.raw(&["show", ":file.txt"]), "staged\n");
}

#[test]
fn git_broker_reset_recovers_index_only_content() {
    let f = Fixture::new();
    f.seed();
    let initial = f.oid();
    f.write("second", "second");
    f.raw(&["add", "second"]);
    f.raw(&["commit", "-m", "Second"]);
    f.write("file.txt", "staged-only\n");
    f.call("stage", json!({"paths":["file.txt"]}));
    f.write("file.txt", "working-only\n");
    let response = f.call(
        "reset",
        json!({"commit":initial,"mode":"mixed","confirmed":true}),
    );
    let recovery = response["worktreeRecovery"].as_str().unwrap();
    assert_eq!(
        f.raw(&["show", &format!("{recovery}^2:file.txt")]),
        "staged-only\n"
    );
    assert_eq!(
        f.raw(&["show", &format!("{recovery}:file.txt")]),
        "working-only\n"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "working-only\n"
    );
}

#[test]
fn git_broker_reorder_conflict_abort_restores_original_tip() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "changed-first\n");
    f.raw(&["commit", "-am", "First"]);
    let first = f.oid();
    f.write("file.txt", "changed-second\n");
    f.raw(&["commit", "-am", "Second"]);
    let second = f.oid();
    assert!(
        f.invoke(
            "reorder",
            json!({"commits":[second,first],"confirmed":true})
        )
        .is_err()
    );
    f.call("abort", json!({}));
    assert_eq!(f.oid(), second);
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "changed-second\n"
    );
    assert_eq!(f.call("status", json!({}))["total"], 0);
}

#[test]
fn git_broker_prevents_ref_and_remote_option_injection() {
    let f = Fixture::new();
    f.seed();
    for branch in [
        "--help",
        "-C/tmp",
        "a..b",
        "name@{1}",
        "refs/heads/.hidden",
        "name.lock",
    ] {
        assert!(f.invoke("create_branch", json!({"branch":branch})).is_err());
    }
    for url in [
        "ext::sh -c bad",
        "https://token@example.com/repo",
        "https://user:token@example.com/repo",
        "--upload-pack=bad",
    ] {
        assert!(
            f.invoke("set_remote", json!({"name":"origin","url":url}))
                .is_err()
        );
    }
    assert!(
        f.invoke("set_config", json!({"key":"core.sshCommand","value":"bad"}))
            .is_err()
    );
}

#[test]
fn git_broker_cancelled_operation_does_not_mutate() {
    let f = Fixture::new();
    f.seed();
    let head = f.oid();
    f.cancel.store(true, Ordering::Release);
    assert_eq!(
        f.invoke("create_branch", json!({"branch":"cancelled"})),
        Err("cancelled".into())
    );
    assert_eq!(f.oid(), head);
    assert!(!f.raw(&["branch"]).contains("cancelled"));
}

#[test]
fn git_broker_lock_contention_is_reported_without_removing_lock() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "changed");
    fs::write(f.root.join(".git/index.lock"), "owned elsewhere").unwrap();
    let error = f
        .invoke("stage", json!({"paths":["file.txt"]}))
        .unwrap_err();
    assert!(error.starts_with("git_index_locked"), "{error}");
    assert!(f.root.join(".git/index.lock").exists());
}

#[test]
fn git_broker_tags_and_local_settings_roundtrip() {
    let f = Fixture::new();
    f.seed();
    f.call("create_tag", json!({"name":"v1.0.0","message":"Release"}));
    assert_eq!(f.call("tags", json!({}))[0]["name"], "v1.0.0");
    f.call("delete_tag", json!({"name":"v1.0.0","confirmed":true}));
    f.call("set_config", json!({"key":"user.name","value":"Changed"}));
    assert_eq!(
        f.call("get_config", json!({"key":"user.name"}))["user.name"],
        "Changed"
    );
}

#[test]
fn git_broker_amend_and_undo_preserve_working_contents() {
    let f = Fixture::new();
    f.seed();
    let initial = f.oid();
    f.write("new", "new");
    f.call("stage", json!({"paths":["new"]}));
    f.call("commit", json!({"summary":"Second"}));
    f.call("amend", json!({"summary":"Amended"}));
    assert_eq!(f.raw(&["log", "-1", "--format=%s"]).trim(), "Amended");
    f.call("undo_commit", json!({}));
    assert_eq!(f.oid(), initial);
    assert_eq!(fs::read_to_string(f.root.join("new")).unwrap(), "new");
    assert!(f.raw(&["diff", "--cached", "--name-only"]).contains("new"));
}

#[test]
fn git_broker_initial_commit_undo_preserves_index_worktree_and_recovery() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "unsaved working changes\n");
    f.write("staged.txt", "staged new file");
    f.call("stage", json!({"paths":["staged.txt"]}));
    f.write("draft.txt", "untracked draft");
    let result = f.call("undo_commit", json!({}));
    assert_eq!(f.call("status", json!({}))["repository"]["branch"], "main");
    assert_eq!(f.raw(&["show", ":file.txt"]), "one\ntwo\nthree\n");
    assert_eq!(f.raw(&["show", ":staged.txt"]), "staged new file");
    assert_eq!(
        fs::read_to_string(f.root.join("file.txt")).unwrap(),
        "unsaved working changes\n"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("draft.txt")).unwrap(),
        "untracked draft"
    );
    assert_eq!(
        f.raw(&[
            "show",
            &format!("{}:file.txt", result["recovery"].as_str().unwrap())
        ]),
        "one\ntwo\nthree\n"
    );
    f.call("commit", json!({"summary":"New initial"}));
    assert_eq!(f.raw(&["rev-list", "--count", "HEAD"]).trim(), "1");
}

#[test]
fn git_broker_local_clone_fetch_push_and_remote_tracking() {
    let f = Fixture::new();
    f.seed();
    let bare = f.root.join("remote.git");
    let out = Command::new("/usr/bin/git")
        .args(["init", "--bare"])
        .arg(&bare)
        .output()
        .unwrap();
    assert!(out.status.success());
    f.raw(&[
        "--git-dir",
        bare.to_str().unwrap(),
        "symbolic-ref",
        "HEAD",
        "refs/heads/main",
    ]);
    f.call(
        "set_remote",
        json!({"name":"origin","url":bare.to_str().unwrap()}),
    );
    f.call("push", json!({"publish":true,"branch":"main"}));
    f.call("fetch", json!({}));
    let cloned = f.call(
        "clone_repository",
        json!({"path":"clone","url":bare.to_str().unwrap()}),
    );
    assert_eq!(cloned["repository"]["path"], "clone");
    assert_eq!(f.call("remotes", json!({}))[0]["name"], "origin");
}

#[test]
fn git_broker_revert_and_cherry_pick_real_commits() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["switch", "-c", "feature"]);
    f.write("new", "feature");
    f.raw(&["add", "new"]);
    f.raw(&["commit", "-m", "Feature"]);
    let commit = f.oid();
    f.raw(&["switch", "main"]);
    f.call("cherry_pick", json!({"commit":commit}));
    assert_eq!(fs::read_to_string(f.root.join("new")).unwrap(), "feature");
    let picked = f.oid();
    f.call("revert", json!({"commit":picked}));
    assert!(!f.root.join("new").exists());
}

#[test]
fn git_broker_squash_and_reset_keep_recovery_refs() {
    let f = Fixture::new();
    f.seed();
    let initial = f.oid();
    for n in 0..2 {
        f.write(&format!("new{n}"), "new");
        f.raw(&["add", "."]);
        f.raw(&["commit", "-m", &format!("Change{n}")]);
    }
    let result = f.call(
        "squash",
        json!({"count":2,"summary":"Squashed","confirmed":true}),
    );
    assert!(
        result["recovery"]
            .as_str()
            .unwrap()
            .starts_with("refs/jde-relay/recovery/")
    );
    assert_eq!(f.raw(&["rev-list", "--count", "HEAD"]).trim(), "2");
    f.call(
        "reset",
        json!({"commit":initial,"mode":"mixed","confirmed":true}),
    );
    assert!(f.root.join("new0").exists());
    assert!(f.root.join("new1").exists());
    assert!(
        f.invoke(
            "reset",
            json!({"commit":f.oid(),"mode":"hard","confirmed":true})
        )
        .is_err()
    );
}

#[test]
fn git_broker_reorder_requires_exact_linear_tip() {
    let f = Fixture::new();
    f.seed();
    let mut commits = Vec::new();
    for n in 0..2 {
        f.write(&format!("new{n}"), "new");
        f.raw(&["add", "."]);
        f.raw(&["commit", "-m", &format!("Change{n}")]);
        commits.push(f.oid());
    }
    commits.reverse();
    f.call("reorder", json!({"commits":commits,"confirmed":true}));
    assert_eq!(f.raw(&["log", "-2", "--format=%s"]), "Change0\nChange1\n");
    assert!(f.root.join("new0").exists());
    assert!(f.root.join("new1").exists());
}

#[test]
fn git_broker_remote_preconditions_preserve_existing_origin() {
    let f = Fixture::new();
    f.seed();
    f.call(
        "set_remote",
        json!({"name":"origin","url":"https://example.invalid/original.git","expectedAbsent":true}),
    );
    assert_eq!(
        f.invoke(
            "set_remote",
            json!({"name":"origin","url":"https://example.invalid/other.git","expectedAbsent":true})
        ),
        Err("git_remote_already_exists".into())
    );
    assert_eq!(
        f.raw(&["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/original.git"
    );
    assert_eq!(
        f.invoke(
            "push",
            json!({"expectedUrl":"https://example.invalid/other.git"})
        ),
        Err("git_remote_changed".into())
    );
}

#[test]
fn git_broker_pending_reorder_can_be_aborted_after_restart() {
    let f = Fixture::new();
    f.seed();
    let base = f.oid();
    f.write("new", "new");
    f.raw(&["add", "new"]);
    f.raw(&["commit", "-m", "New"]);
    let tip = f.oid();
    f.raw(&["update-ref", "refs/jde-relay/pending-reorder/main", &tip]);
    f.raw(&["reset", "--keep", &base]);
    assert_eq!(
        f.call("status", json!({}))["repository"]["operation"],
        "reorder"
    );
    assert_eq!(f.call("abort", json!({}))["restoredHistory"], true);
    assert_eq!(f.oid(), tip);
    assert_eq!(fs::read_to_string(f.root.join("new")).unwrap(), "new");
}

#[test]
fn git_broker_compare_and_ref_pages_have_explicit_boundaries() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["branch", "base"]);
    f.write("new", "new");
    f.raw(&["add", "new"]);
    f.raw(&["commit", "-m", "New"]);
    assert_eq!(
        f.call("compare", json!({"from":"base","to":"main"}))["commits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let first = f.call("branches_page", json!({"limit":1}));
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    assert_eq!(first["hasMore"], true);
    let next = f.call("branches_page", json!({"offset":1,"limit":1}));
    assert_ne!(first["items"][0]["name"], next["items"][0]["name"]);
}

#[test]
fn git_broker_new_file_partial_patch_and_nonregular_diff() {
    let f = Fixture::new();
    f.seed();
    f.write("new.txt", "one\ntwo\n");
    let patch = "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+one\n";
    f.call("stage_patch", json!({"path":"new.txt","patch":patch}));
    assert_eq!(f.raw(&["show", ":new.txt"]), "one\n");
    assert_eq!(
        fs::read_to_string(f.root.join("new.txt")).unwrap(),
        "one\ntwo\n"
    );
    assert!(
        Command::new("/usr/bin/mkfifo")
            .arg(f.root.join("pipe"))
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        f.invoke("diff", json!({"path":"pipe"})),
        Err("git_file_unavailable".into())
    );
}

#[test]
fn git_broker_squash_refuses_a_stale_commit_selection() {
    let f = Fixture::new();
    f.seed();
    let first = f.oid();
    for n in 0..3 {
        f.write(&format!("new{n}"), "new");
        f.raw(&["add", "."]);
        f.raw(&["commit", "-m", &format!("New{n}")]);
    }
    let tip = f.oid();
    assert_eq!(
        f.invoke(
            "squash",
            json!({"count":2,"summary":"Wrong","commits":[first,tip],"confirmed":true})
        ),
        Err("git_squash_requires_exact_linear_tip".into())
    );
    assert_eq!(f.oid(), tip);
}

#[test]
fn git_broker_reorder_refuses_merge_resolution_loss() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["branch", "feature"]);
    f.write("main", "main");
    f.raw(&["add", "main"]);
    f.raw(&["commit", "-m", "Main"]);
    let main = f.oid();
    f.raw(&["switch", "feature"]);
    f.write("feature", "feature");
    f.raw(&["add", "feature"]);
    f.raw(&["commit", "-m", "Feature"]);
    let feature = f.oid();
    f.raw(&["switch", "main"]);
    f.raw(&["merge", "--no-ff", "--no-commit", "feature"]);
    f.write("merge-only", "resolution");
    f.raw(&["add", "merge-only"]);
    f.raw(&["commit", "-m", "Merge"]);
    let tip = f.oid();
    assert_eq!(
        f.invoke(
            "reorder",
            json!({"commits":[feature,main],"confirmed":true})
        ),
        Err("git_linear_history_required".into())
    );
    assert_eq!(f.oid(), tip);
    assert_eq!(
        fs::read_to_string(f.root.join("merge-only")).unwrap(),
        "resolution"
    );
    let files = f.call("commit_files", json!({"commit":tip}));
    assert!(
        files["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file["path"] == "merge-only")
    );
}

#[test]
fn git_broker_reorder_continue_clears_pending_recovery_state() {
    let f = Fixture::new();
    f.seed();
    f.write("file.txt", "first\n");
    f.raw(&["commit", "-am", "First"]);
    let first = f.oid();
    f.write("file.txt", "second\n");
    f.raw(&["commit", "-am", "Second"]);
    let second = f.oid();
    assert!(
        f.invoke(
            "reorder",
            json!({"commits":[second,first],"confirmed":true})
        )
        .is_err()
    );
    f.write("file.txt", "second\n");
    f.call("stage", json!({"paths":["file.txt"]}));
    let _ = f.invoke("continue", json!({}));
    if f.call("status", json!({}))["repository"]["operation"] == "cherry_pick" {
        f.write("file.txt", "first\n");
        f.call("stage", json!({"paths":["file.txt"]}));
        f.call("continue", json!({}));
    }
    assert!(f.call("status", json!({}))["repository"]["operation"].is_null());
    assert!(f.invoke("abort", json!({})).is_err());
}

#[test]
fn git_broker_image_chunks_are_magic_checked_and_identity_bound() {
    let f = Fixture::new();
    f.seed();
    let mut image = vec![42u8; 100_000];
    image[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    fs::write(f.root.join("image.png"), &image).unwrap();
    let first = f.call(
        "image_blob",
        json!({"path":"image.png","source":"worktree"}),
    );
    assert_eq!(first["mime"], "image/png");
    assert_eq!(first["bytes"].as_array().unwrap().len(), 48 * 1024);
    assert_eq!(first["hasMore"], true);
    let identity = first["identity"].as_str().unwrap();
    let second = f.call(
        "image_blob",
        json!({"path":"image.png","source":"worktree","offset":48*1024,"identity":identity}),
    );
    assert_eq!(second["offset"], 48 * 1024);
    fs::write(f.root.join("image.png"), b"changed").unwrap();
    assert_eq!(
        f.invoke(
            "image_blob",
            json!({"path":"image.png","offset":48*1024,"identity":identity})
        ),
        Err("git_image_changed".into())
    );
    f.write("script.svg", "<svg><script>alert(1)</script></svg>");
    assert_eq!(
        f.call("image_blob", json!({"path":"script.svg"}))["unsupported"],
        true
    );
}

#[test]
fn git_broker_image_git_blobs_support_large_bounded_sources() {
    let f = Fixture::new();
    f.seed();
    let mut image = vec![13u8; 3 * 1024 * 1024];
    image[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    fs::write(f.root.join("image.png"), &image).unwrap();
    f.raw(&["add", "image.png"]);
    f.raw(&["commit", "-m", "Image"]);
    let tip = f.oid();
    for source in ["index", "head", "commit"] {
        let value = f.call(
            "image_blob",
            json!({"path":"image.png","source":source,"commit":tip}),
        );
        assert_eq!(value["total"], 3 * 1024 * 1024);
        assert_eq!(value["bytes"].as_array().unwrap().len(), 48 * 1024);
    }
    assert_eq!(
        f.call(
            "image_blob",
            json!({"path":"image.png","source":"commit_parent","commit":tip})
        )["missing"],
        true
    );
    fs::write(f.root.join("image.png"), vec![0; 8 * 1024 * 1024 + 1]).unwrap();
    assert_eq!(
        f.call("image_blob", json!({"path":"image.png"}))["tooLarge"],
        true
    );
}

#[test]
fn git_broker_untracked_patch_quotes_unusual_filenames() {
    let f = Fixture::new();
    f.seed();
    let name = "quote\"tab\tnewline\nfile.txt";
    f.write(name, "one\ntwo\n");
    let patch = f.call("diff", json!({"path":name}))["patch"]
        .as_str()
        .unwrap()
        .to_string();
    f.call("stage_patch", json!({"path":name,"patch":patch}));
    assert_eq!(f.raw(&["show", &format!(":{name}")]), "one\ntwo\n");
}

#[test]
fn git_broker_relative_local_remote_is_relative_to_repository() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["init", "--bare", "remote.git"]);
    f.raw(&["init", "--initial-branch=main", "nested"]);
    f.raw(&["-C", "nested", "remote", "add", "origin", "../remote.git"]);
    f.call("fetch", json!({"repo":"nested"}));
    f.raw(&[
        "-C",
        "nested",
        "remote",
        "set-url",
        "--push",
        "origin",
        "https://example.invalid/push.git",
    ]);
    let remotes = f.call("remotes", json!({"repo":"nested"}));
    assert_eq!(remotes[0]["url"], "../remote.git");
    assert_eq!(remotes[0]["pushUrl"], "https://example.invalid/push.git");
    assert_eq!(
        f.invoke(
            "push",
            json!({"repo":"nested","expectedUrl":"../remote.git"})
        ),
        Err("git_remote_changed".into())
    );
}

#[test]
fn git_broker_pull_honors_rebase_preference() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["init", "--bare", "remote.git"]);
    f.raw(&[
        "--git-dir",
        "remote.git",
        "symbolic-ref",
        "HEAD",
        "refs/heads/main",
    ]);
    let url = f.root.join("remote.git");
    f.call(
        "set_remote",
        json!({"name":"origin","url":url.to_str().unwrap()}),
    );
    f.call("push", json!({"publish":true,"branch":"main"}));
    f.call(
        "clone_repository",
        json!({"path":"clone","url":url.to_str().unwrap()}),
    );
    for (key, value) in [
        ("user.name", "Apollo"),
        ("user.email", "relay@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.fsmonitor", "false"),
        ("pull.rebase", "true"),
    ] {
        f.raw(&["-C", "clone", "config", key, value]);
    }
    f.raw(&[
        "-C",
        "clone",
        "config",
        "core.hooksPath",
        f.root.join("clone/.git/hooks").to_str().unwrap(),
    ]);
    f.write("clone/local.txt", "local");
    f.raw(&["-C", "clone", "add", "local.txt"]);
    f.raw(&["-C", "clone", "commit", "-m", "Local"]);
    f.write("remote.txt", "remote");
    f.raw(&["add", "remote.txt"]);
    f.raw(&["commit", "-m", "Remote"]);
    let remote = f.oid();
    f.call("push", json!({"branch":"main"}));
    f.call("pull", json!({"repo":"clone"}));
    f.raw(&[
        "-C",
        "clone",
        "merge-base",
        "--is-ancestor",
        &remote,
        "HEAD",
    ]);
    assert_eq!(
        f.raw(&["-C", "clone", "rev-list", "--count", "HEAD"])
            .trim(),
        "3"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("clone/local.txt")).unwrap(),
        "local"
    );
}

#[test]
fn git_broker_submodule_update_rejects_external_file_and_path_escapes() {
    let f = Fixture::new();
    f.seed();
    let outside = tempfile::tempdir().unwrap();
    f.write(
        ".gitmodules",
        &format!(
            "[submodule \"dep\"]\npath = dep\nurl = {}\n",
            outside.path().display()
        ),
    );
    assert_eq!(
        f.invoke("submodule_update", json!({"confirmed":true})),
        Err(DENIED.into())
    );
    assert!(!f.root.join("dep").exists());
    f.write(
        ".gitmodules",
        "[submodule \"dep\"]\npath = ../escape\nurl = https://example.invalid/dep.git\n",
    );
    assert_eq!(
        f.invoke("submodule_update", json!({"confirmed":true})),
        Err(DENIED.into())
    );
}

#[test]
fn git_broker_submodule_update_initializes_validated_local_dependency() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["init", "--initial-branch=main", "dep-source"]);
    for (key, value) in [
        ("user.name", "Apollo"),
        ("user.email", "relay@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.fsmonitor", "false"),
    ] {
        f.raw(&["-C", "dep-source", "config", key, value]);
    }
    f.raw(&[
        "-C",
        "dep-source",
        "config",
        "core.hooksPath",
        f.root.join("dep-source/.git/hooks").to_str().unwrap(),
    ]);
    f.write("dep-source/readme.txt", "dependency");
    f.raw(&["-C", "dep-source", "add", "readme.txt"]);
    f.raw(&["-C", "dep-source", "commit", "-m", "Dependency"]);
    let oid = f.raw(&["-C", "dep-source", "rev-parse", "HEAD"]);
    let source = f.root.join("dep-source");
    f.write(
        ".gitmodules",
        &format!(
            "[submodule \"dep\"]\npath = dep\nurl = {}\n",
            source.display()
        ),
    );
    f.raw(&["add", ".gitmodules"]);
    f.raw(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{},dep", oid.trim()),
    ]);
    f.raw(&["commit", "-m", "Submodule"]);
    assert_eq!(
        f.call("submodule_update", json!({"path":"dep","confirmed":true}))["updated"],
        1
    );
    assert_eq!(
        fs::read_to_string(f.root.join("dep/readme.txt")).unwrap(),
        "dependency"
    );
}

#[test]
fn git_broker_conflict_pages_keep_global_aggregates() {
    let f = Fixture::new();
    f.seed();
    f.raw(&["switch", "-c", "feature"]);
    f.write("file.txt", "feature\n");
    f.raw(&["commit", "-am", "Feature"]);
    f.raw(&["switch", "main"]);
    f.write("file.txt", "main\n");
    f.raw(&["commit", "-am", "Main"]);
    assert!(f.invoke("merge", json!({"branch":"feature"})).is_err());
    f.write("other.txt", "other");
    let page = f.call("status", json!({"conflictsOnly":true,"limit":1}));
    assert_eq!(page["totalAll"], 2);
    assert_eq!(page["total"], 1);
    assert_eq!(page["conflictTotal"], 1);
    assert_eq!(page["files"][0]["conflict"], true);
    f.call("abort", json!({}));
    assert_eq!(
        fs::read_to_string(f.root.join("other.txt")).unwrap(),
        "other"
    );
}

#[test]
fn git_broker_pull_request_checkout_fetches_fixed_ref_and_preserves_local_work() {
    let f = Fixture::new();
    f.seed();
    let base = f.oid();
    f.raw(&["switch", "-c", "feature"]);
    f.write("feature.txt", "feature");
    f.raw(&["add", "feature.txt"]);
    f.raw(&["commit", "-m", "Pull request"]);
    let first = f.oid();
    f.raw(&["init", "--bare", "remote.git"]);
    f.raw(&[
        "--git-dir",
        "remote.git",
        "symbolic-ref",
        "HEAD",
        "refs/heads/main",
    ]);
    let url = f.root.join("remote.git");
    let url = url.to_str().unwrap();
    f.raw(&[
        "push",
        url,
        "refs/heads/main:refs/heads/main",
        "HEAD:refs/pull/42/head",
    ]);
    f.call("clone_repository", json!({"path":"project","url":url}));
    for (key, value) in [
        ("user.name", "Apollo"),
        ("user.email", "relay@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.fsmonitor", "false"),
    ] {
        f.raw(&["-C", "project", "config", key, value]);
    }
    f.raw(&[
        "-C",
        "project",
        "config",
        "core.hooksPath",
        f.root.join("project/.git/hooks").to_str().unwrap(),
    ]);
    let args = json!({"repo":"project","number":42,"confirmed":true,"expectedUrl":url});
    let result = f.call("checkout_pull_request", args.clone());
    assert_eq!(result["branch"], "pr/42");
    assert_eq!(result["oid"], first);
    assert_eq!(
        fs::read_to_string(f.root.join("project/feature.txt")).unwrap(),
        "feature"
    );
    assert_eq!(f.raw(&["-C", "project", "rev-parse", "main"]).trim(), base);
    assert_eq!(
        f.raw(&[
            "-C",
            "project",
            "rev-parse",
            "refs/remotes/origin/pull/42/head"
        ])
        .trim(),
        first
    );
    f.write("updated.txt", "updated");
    f.raw(&["add", "updated.txt"]);
    f.raw(&["commit", "-m", "PR update"]);
    let updated = f.oid();
    f.raw(&["push", url, "HEAD:refs/pull/42/head"]);
    assert_eq!(
        f.call("checkout_pull_request", args.clone())["oid"],
        updated
    );
    f.write("project/draft.txt", "keep draft");
    assert_eq!(
        f.invoke("checkout_pull_request", args.clone()),
        Err("git_worktree_not_clean".into())
    );
    assert_eq!(
        fs::read_to_string(f.root.join("project/draft.txt")).unwrap(),
        "keep draft"
    );
    f.raw(&["-C", "project", "add", "draft.txt"]);
    f.raw(&["-C", "project", "commit", "-m", "Local PR work"]);
    let local = f.raw(&["-C", "project", "rev-parse", "HEAD"]);
    assert_eq!(
        f.invoke("checkout_pull_request", args),
        Err("git_pr_branch_has_local_changes".into())
    );
    assert_eq!(f.raw(&["-C", "project", "rev-parse", "HEAD"]), local);
}

#[test]
fn git_broker_pull_request_checkout_validates_number_and_confirmation() {
    let f = Fixture::new();
    f.seed();
    assert_eq!(
        f.invoke("checkout_pull_request", json!({"number":1})),
        Err("git_confirmation_required".into())
    );
    for number in [0u64, 1_000_000_001, u64::MAX] {
        assert_eq!(
            f.invoke(
                "checkout_pull_request",
                json!({"number":number,"confirmed":true})
            ),
            Err(INVALID.into())
        );
    }
}

#[test]
fn git_broker_lfs_install_track_and_status_are_repository_local() {
    let f = Fixture::new();
    f.seed();
    assert_eq!(
        f.invoke("lfs_install", json!({})),
        Err("git_confirmation_required".into())
    );
    if !run(&f.root, &["lfs", "version"], b"", &f.cancel)
        .unwrap()
        .status
        .success()
    {
        assert_eq!(
            f.invoke("lfs_install", json!({"confirmed":true})),
            Err("git_lfs_unavailable".into())
        );
        return;
    }
    f.call("lfs_install", json!({"confirmed":true}));
    assert_eq!(
        f.raw(&["config", "--local", "--get", "filter.lfs.required"])
            .trim(),
        "true"
    );
    assert!(
        fs::read_to_string(f.root.join(".git/hooks/pre-push"))
            .unwrap()
            .contains("git lfs pre-push")
    );
    f.call("lfs_track", json!({"pattern":"*.bin"}));
    assert!(
        fs::read_to_string(f.root.join(".gitattributes"))
            .unwrap()
            .contains("*.bin filter=lfs")
    );
    fs::write(f.root.join("asset.bin"), [0u8, 1, 2, 3, 4, 5]).unwrap();
    f.call("stage", json!({"paths":[".gitattributes","asset.bin"]}));
    assert!(
        f.raw(&["show", ":asset.bin"])
            .starts_with("version https://git-lfs.github.com/spec/v1\n")
    );
    let status = f.call("lfs_status", json!({}));
    assert_eq!(status["available"], true);
    assert!(status["output"].as_str().unwrap().contains("asset.bin"));
}
