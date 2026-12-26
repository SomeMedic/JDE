use super::*;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use tempfile::TempDir;

fn fixture() -> (TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("profile");
    let project = tmp.path().join("project");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&project).unwrap();
    (tmp, root, project)
}

fn read(path: &str) -> Request {
    Request::Read { path: path.into() }
}

fn write(path: &str, text: &str, expected: Option<&str>) -> Request {
    Request::Write {
        path: path.into(),
        text: text.into(),
        expected: expected.map(str::to_owned),
    }
}

fn call(root: &Path, project: &Path, request: Request) -> Reply<Value> {
    handle(
        root,
        "orbit",
        &[
            Permission::ReadProject,
            Permission::WriteProject,
            Permission::RunProcess,
        ],
        Some(project),
        true,
        request,
        &AtomicBool::new(false),
    )
}

#[test]
fn rejects_missing_permissions_untrusted_workspaces_and_missing_roots() {
    let (_tmp, root, project) = fixture();
    let http = Request::Http {
        url: "https://example.test/".into(),
        method: "GET".into(),
        connection: Some("demo".into()),
        body: String::new(),
    };
    let cancel = AtomicBool::new(false);
    for request in [
        http.clone(),
        Request::ListFileGrants,
        Request::ReadGrantedFile { key: "tls".into() },
        Request::SecretGet {
            key: "connection.one".into(),
        },
        Request::SecretStore {
            key: "connection.one".into(),
            value: "private-value".into(),
        },
        Request::SecretDelete {
            key: "connection.one".into(),
        },
        read("test"),
        write("test", "example", None),
        Request::Run {
            program: "show".into(),
            args: vec![],
        },
    ] {
        assert_eq!(
            handle(
                &root,
                "orbit",
                &[],
                Some(&project),
                false,
                request.clone(),
                &cancel
            )
            .unwrap_err(),
            "untrusted_project"
        );
        assert_eq!(
            handle(&root, "orbit", &[], None, true, request.clone(), &cancel).unwrap_err(),
            "untrusted_project"
        );
        assert_eq!(
            handle(&root, "orbit", &[], Some(&project), true, request, &cancel).unwrap_err(),
            DENIED
        );
    }
    for p in [Permission::Connections, Permission::Network] {
        assert_eq!(
            handle(
                &root,
                "orbit",
                &[p],
                Some(&project),
                true,
                http.clone(),
                &cancel
            )
            .unwrap_err(),
            DENIED
        );
    }
    assert!(project.read_dir().unwrap().next().is_none());
}

#[test]
fn writes_require_a_matching_digest_or_a_missing_target() {
    let (_tmp, root, project) = fixture();
    fs::create_dir(project.join("src")).unwrap();
    let path = "src/code";
    let target = project.join(path);
    let digest = sha256(b"one");
    assert_eq!(
        call(&root, &project, write(path, "one", None)).unwrap(),
        json!({"sha256":digest})
    );
    assert_eq!(
        call(&root, &project, read(path)).unwrap(),
        json!({"text":"one","sha256":digest})
    );
    assert_eq!(
        call(&root, &project, write(path, "clobber", None)).unwrap_err(),
        "conflict"
    );
    fs::set_permissions(&target, fs::Permissions::from_mode(0o750)).unwrap();
    call(&root, &project, write(path, "two", Some(&digest))).unwrap();
    assert_eq!(target.metadata().unwrap().mode() & 0o777, 0o750);
    fs::write(&target, "newer").unwrap();
    assert_eq!(
        call(&root, &project, write(path, "clobber", Some(&digest))).unwrap_err(),
        "conflict"
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "newer");
    assert_eq!(project.join("src").read_dir().unwrap().count(), 1);
    fs::remove_file(&target).unwrap();
    assert_eq!(
        call(&root, &project, write(path, "unexpected", Some(&digest))).unwrap_err(),
        "conflict"
    );
    assert!(!target.exists());
}

#[test]
fn paths_cannot_follow_links_or_modify_the_profile() {
    let (tmp, root, project) = fixture();
    fs::write(root.join("private"), "original").unwrap();
    symlink(&root, project.join("alias")).unwrap();
    symlink(root.join("private"), project.join("link")).unwrap();
    fs::hard_link(root.join("private"), project.join("hard")).unwrap();
    for path in [
        "../profile/private",
        "alias/private",
        "link",
        "hard",
        "/absolute",
        "./foo",
        "../",
        "sub//file",
        "foo\\bar",
        "foo\0bar",
    ] {
        assert!(call(&root, &project, read(path)).is_err());
        assert!(
            call(
                &root,
                &project,
                write(path, "unexpected", Some(&sha256(b"original")))
            )
            .is_err()
        );
    }
    assert!(
        call(
            &root,
            tmp.path(),
            write("profile/target", "unexpected", None)
        )
        .is_err()
    );
    assert!(call(&root, &root, write("target", "unexpected", None)).is_err());
    assert_eq!(
        fs::read_to_string(root.join("private")).unwrap(),
        "original"
    );
    assert!(!root.join("target").exists());
    fs::write(project.join("large"), vec![b'a'; TEXT_LIMIT + 1]).unwrap();
    assert_eq!(call(&root, &project, read("large")).unwrap_err(), LIMIT);
}

#[test]
fn storage_is_isolated_and_updated_atomically_in_restricted_mode() {
    let (tmp, root, project) = fixture();
    let load = || Request::Load {
        key: "sample".into(),
    };
    let save = |value| Request::Store {
        key: "sample".into(),
        value,
    };
    let op = |dir: &Path, module: &str, req| {
        handle(dir, module, &[], None, false, req, &AtomicBool::new(false))
    };
    op(&root, "orbit", save(json!(42))).unwrap();
    assert_eq!(op(&root, "orbit", load()).unwrap(), 42);
    assert_eq!(op(&root, "other", load()).unwrap(), Value::Null);
    assert_eq!(
        op(&tmp.path().join("other"), "orbit", load()).unwrap(),
        Value::Null
    );
    assert_eq!(
        op(&root, "orbit", save(json!("a".repeat(600000)))).unwrap_err(),
        LIMIT
    );
    assert_eq!(op(&root, "orbit", load()).unwrap(), 42);
    assert!(op(&root, "../other", load()).is_err());
    assert!(
        op(
            &root,
            "orbit",
            Request::Load {
                key: "../tools".into()
            }
        )
        .is_err()
    );
    symlink(&project, root.join("data/link")).unwrap();
    assert!(op(&root, "link", save(json!(true))).is_err());
    assert!(project.read_dir().unwrap().next().is_none());
}

#[test]
fn only_an_exact_user_approved_tool_and_argument_tuple_can_run() {
    let (_tmp, root, project) = fixture();
    let arg = "safe; literal";
    let req = |s: &str| Request::Run {
        program: "echo".into(),
        args: vec![s.into()],
    };
    assert_eq!(call(&root, &project, req(arg)).unwrap_err(), DENIED);
    allow_tool(
        &root,
        "orbit",
        "echo",
        Path::new("/bin/echo"),
        &[arg.into()],
    )
    .unwrap();
    assert_eq!(call(&root, &project, req("changed")).unwrap_err(), DENIED);
    assert_eq!(
        call(&root, &project, req(arg)).unwrap(),
        json!({"code":0,"stdout":format!("{arg}\n"),"stderr":""})
    );
    revoke_tool(&root, "orbit", "echo").unwrap();
    assert_eq!(call(&root, &project, req(arg)).unwrap_err(), DENIED);
}

#[test]
fn changing_an_approved_executable_invalidates_the_grant() {
    let (tmp, root, project) = fixture();
    let path = tmp.path().join("tool");
    fs::write(&path, "version one").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    allow_tool(&root, "orbit", "example", &path, &[]).unwrap();
    fs::write(path, "version two").unwrap();
    let req = Request::Run {
        program: "example".into(),
        args: vec![],
    };
    assert_eq!(call(&root, &project, req).unwrap_err(), DENIED);
}

#[test]
fn cancelled_or_unbounded_operations_do_not_hang_or_leave_files() {
    let (_tmp, root, project) = fixture();
    let cancel = AtomicBool::new(true);
    let req = write("test", "no", None);
    assert_eq!(
        handle(
            &root,
            "orbit",
            &[Permission::WriteProject],
            Some(&project),
            true,
            req,
            &cancel
        )
        .unwrap_err(),
        "cancelled"
    );
    assert!(!project.join("test").exists());
    cancel.store(false, Ordering::Release);
    let mut cmd = Command::new("/bin/sleep");
    cmd.arg("3");
    assert_eq!(
        process::run(cmd, &[], &cancel, Duration::from_millis(40)).unwrap_err(),
        "timeout"
    );
    let cmd = Command::new("/usr/bin/yes");
    assert_eq!(
        process::run(cmd, &[], &cancel, Duration::from_secs(3)).unwrap_err(),
        LIMIT
    );
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(20));
            cancel.store(true, Ordering::Release);
        });
        let mut cmd = Command::new("/bin/sleep");
        cmd.arg("3");
        assert_eq!(
            process::run(cmd, &[], &cancel, Duration::from_secs(1)).unwrap_err(),
            "cancelled"
        );
    });
}

#[test]
fn keychain_inputs_are_rejected_before_accessing_the_system() {
    let (_tmp, root, _project) = fixture();
    for (url, secret) in [
        ("http://server", "token"),
        ("https://server/path", "token"),
        ("https://server", ""),
        ("https://server", "bad\nheader"),
        ("https://server?token=secret", "token"),
    ] {
        assert_eq!(
            set_connection(&root, "orbit", "sample", url, secret).unwrap_err(),
            INVALID
        );
    }
}
