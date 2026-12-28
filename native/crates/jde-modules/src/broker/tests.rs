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
fn storage_unlocks_after_each_update_even_with_an_inherited_descriptor() {
    let (_tmp, root, _) = fixture();
    let other = files::module_dir(&root, "orbit").unwrap();
    let cancel = AtomicBool::new(false);
    for outcome in [Ok(()), Err(LIMIT.to_owned())] {
        let dir = files::module_dir(&root, "orbit").unwrap();
        // Keep the open file description alive as a child can between fork and exec.
        let inherited = dir.try_clone().unwrap();
        let result = files::update_values::<Value>(&dir, "storage.json", &cancel, |_| {
            assert!(matches!(
                other.try_lock(),
                Err(fs::TryLockError::WouldBlock)
            ));
            outcome.clone()
        });
        assert_eq!(result, outcome);
        drop(dir);
        other.try_lock().unwrap();
        other.unlock().unwrap();
        drop(inherited);
    }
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

#[test]
fn project_io_checks_each_grant_and_never_exposes_the_profile() {
    use Permission::{ProjectDownload, ProjectUpload};
    let (tmp, root, project) = fixture();
    let cancel = AtomicBool::new(false);
    let entries = json!({"path":""});
    let mut legacy = ProjectIo::new(
        &root,
        Some(&project),
        true,
        &[Permission::ReadProject, Permission::WriteProject],
    );
    for op in ["list", "read", "write", "mkdir"] {
        assert_eq!(
            legacy.handle(op, entries.clone(), &cancel).unwrap_err(),
            DENIED
        );
    }
    for (scope, trust) in [(None, true), (Some(project.as_path()), false)] {
        let mut io = ProjectIo::new(&root, scope, trust, &[ProjectUpload, ProjectDownload]);
        assert_eq!(
            io.handle("list", entries.clone(), &cancel).unwrap_err(),
            "untrusted_project"
        );
    }
    for (permission, op) in [
        (ProjectDownload, "list"),
        (ProjectDownload, "read"),
        (ProjectUpload, "mkdir"),
        (ProjectUpload, "write"),
        (ProjectUpload, "cancel"),
    ] {
        let mut io = ProjectIo::new(&root, Some(&project), true, &[permission]);
        assert_eq!(io.handle(op, entries.clone(), &cancel).unwrap_err(), DENIED);
    }
    let mut io = ProjectIo::new(
        &root,
        Some(tmp.path()),
        true,
        &[ProjectUpload, ProjectDownload],
    );
    let result = io.handle("list", entries, &cancel).unwrap();
    assert_eq!(result.as_array().unwrap().len(), 1);
    assert_eq!(result[0]["name"], "project");
    assert_eq!(result[0]["dir"], true);
    assert_eq!(
        io.handle("list", json!({"path":"profile"}), &cancel)
            .unwrap_err(),
        DENIED
    );
    assert_eq!(
        io.handle("mkdir", json!({"path":"profile/new"}), &cancel)
            .unwrap_err(),
        DENIED
    );
}

#[test]
fn project_io_rejects_links_secrets_and_untrusted_paths() {
    let (_tmp, root, project) = fixture();
    let mut io = ProjectIo::new(
        &root,
        Some(&project),
        true,
        &[Permission::ProjectUpload, Permission::ProjectDownload],
    );
    let cancel = AtomicBool::new(false);
    fs::write(root.join("private"), "secret").unwrap();
    symlink(&root, project.join("alias")).unwrap();
    symlink(root.join("private"), project.join("link")).unwrap();
    fs::hard_link(root.join("private"), project.join("hard")).unwrap();
    fs::create_dir(project.join(".git")).unwrap();
    fs::write(project.join(".env.local"), "secret").unwrap();
    assert_eq!(
        io.handle("list", json!({"path":""}), &cancel).unwrap(),
        json!([])
    );
    for path in [
        "alias/private",
        "link",
        "hard",
        "../profile/private",
        "/absolute",
        "a//b",
        ".",
        ".git/config",
        ".GiT/HEAD",
        ".env.local",
        ".ssh/id_rsa",
        "secret.pem",
        "a\\b",
        "a\0b",
        ".jde-module-stage",
    ] {
        assert!(
            io.handle("read", json!({"path":path, "offset":0}), &cancel)
                .is_err()
        );
        assert!(
            io.handle(
                "write",
                json!({"path":path, "offset":0, "last":true,"data":"YQ=="}),
                &cancel
            )
            .is_err()
        );
    }
    assert_eq!(fs::read(root.join("private")).unwrap(), b"secret");
}

#[test]
fn project_io_publishes_binary_files_only_at_the_final_offset() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (_tmp, root, project) = fixture();
    let mut io = ProjectIo::new(
        &root,
        Some(&project),
        true,
        &[Permission::ProjectUpload, Permission::ProjectDownload],
    );
    let cancel = AtomicBool::new(false);
    let path = "dir/data";
    let target = project.join(path);
    let bytes = vec![255; 65536];
    let data = STANDARD.encode(&bytes);
    io.handle("mkdir", json!({"path":"dir"}), &cancel).unwrap();
    io.handle(
        "write",
        json!({"path":path, "offset":0, "data":data, "last":false}),
        &cancel,
    )
    .unwrap();
    assert!(!target.exists());
    assert_eq!(
        io.handle("list", json!({"path":"dir"}), &cancel).unwrap(),
        json!([])
    );
    io.handle(
        "write",
        json!({"path":path, "offset":65536, "data":"AA==", "last":true}),
        &cancel,
    )
    .unwrap();
    assert_eq!(
        fs::read(&target).unwrap(),
        [bytes.as_slice(), &[0]].concat()
    );
    assert_eq!(
        io.handle("read", json!({"path":path, "offset":0}), &cancel)
            .unwrap(),
        json!({"size":65537, "data":data, "eof":false})
    );
    assert_eq!(
        io.handle("read", json!({"path":path, "offset":65536}), &cancel)
            .unwrap(),
        json!({"size":65537, "data":"AA==", "eof":true})
    );
    assert!(
        io.handle(
            "write",
            json!({"path":"large", "offset":0, "data":STANDARD.encode(vec![1;65537]), "last":true}),
            &cancel
        )
        .is_err()
    );
    assert_eq!(
        io.handle(
            "write",
            json!({"path":path,"offset":0, "data":"", "last":true}),
            &cancel
        )
        .unwrap_err(),
        "conflict"
    );
    assert_eq!(target.metadata().unwrap().len(), 65537);
}

#[test]
fn project_io_does_not_mix_revisions_in_a_multi_chunk_upload() {
    let (_tmp, root, project) = fixture();
    let mut io = ProjectIo::new(&root, Some(&project), true, &[Permission::ProjectUpload]);
    let cancel = AtomicBool::new(false);
    let target = project.join("source");
    fs::write(&target, vec![1; 65537]).unwrap();
    let first = json!({"path":"source","offset":0});
    let next = json!({"path":"source","offset":65536});
    assert!(
        !io.handle("read", first.clone(), &cancel).unwrap()["eof"]
            .as_bool()
            .unwrap()
    );
    fs::write(project.join("replacement"), vec![2; 65537]).unwrap();
    fs::rename(project.join("replacement"), &target).unwrap();
    assert_eq!(
        io.handle("read", next.clone(), &cancel).unwrap_err(),
        "conflict"
    );
    io.handle("read", first, &cancel).unwrap();
    assert_eq!(io.handle("read", next, &cancel).unwrap()["data"], "Ag==");
}

#[test]
fn project_io_discards_abandoned_conflicting_and_cancelled_stages() {
    let (_tmp, root, project) = fixture();
    let mut io = ProjectIo::new(&root, Some(&project), true, &[Permission::ProjectDownload]);
    let cancel = AtomicBool::new(false);
    let start = json!({"path":"dst","offset":0, "data":"AQ==","last":false});
    let finish = json!({"path":"dst","offset":1, "data":"Ag==","last":true});
    io.handle("write", start.clone(), &cancel).unwrap();
    io.handle("cancel", json!({"path":"dst"}), &cancel).unwrap();
    assert_eq!(project.read_dir().unwrap().count(), 0);
    io.handle("write", start.clone(), &cancel).unwrap();
    assert_eq!(
        io.handle("write", start.clone(), &cancel).unwrap_err(),
        "conflict"
    );
    assert_eq!(project.read_dir().unwrap().count(), 0);
    io.handle("write", start.clone(), &cancel).unwrap();
    fs::write(project.join("dst"), b"concurrent").unwrap();
    assert_eq!(io.handle("write", finish, &cancel).unwrap_err(), "conflict");
    assert_eq!(fs::read(project.join("dst")).unwrap(), b"concurrent");
    assert_eq!(project.read_dir().unwrap().count(), 1);
    io.handle(
        "write",
        json!({"path":"other", "offset":0, "data":"AQ==","last":false}),
        &cancel,
    )
    .unwrap();
    drop(io);
    assert_eq!(project.read_dir().unwrap().count(), 1);
}

#[test]
fn project_io_does_not_follow_replaced_project_or_staging_directories() {
    let (tmp, root, project) = fixture();
    let mut io = ProjectIo::new(
        &root,
        Some(&project),
        true,
        &[Permission::ProjectUpload, Permission::ProjectDownload],
    );
    let cancel = AtomicBool::new(false);
    fs::create_dir(project.join("dir")).unwrap();
    io.handle(
        "write",
        json!({"path":"dir/target","offset":0,"data":"AQ==","last":false}),
        &cancel,
    )
    .unwrap();
    let moved = project.join("moved");
    fs::rename(project.join("dir"), &moved).unwrap();
    fs::create_dir(project.join("dir")).unwrap();
    assert_eq!(
        io.handle(
            "write",
            json!({"path":"dir/target","offset":1,"data":"Ag==","last":true}),
            &cancel
        )
        .unwrap_err(),
        "conflict"
    );
    assert_eq!(moved.read_dir().unwrap().count(), 0);
    assert_eq!(project.join("dir").read_dir().unwrap().count(), 0);
    fs::rename(&project, tmp.path().join("original")).unwrap();
    symlink(&root, &project).unwrap();
    fs::write(root.join("outside"), "private").unwrap();
    assert!(
        io.handle("read", json!({"path":"outside","offset":0}), &cancel)
            .is_err()
    );
    io.handle("mkdir", json!({"path":"inside"}), &cancel)
        .unwrap();
    assert!(tmp.path().join("original/inside").is_dir());
    assert!(!root.join("inside").exists());
}

#[test]
fn document_reader_only_sees_folders_and_document_files() {
    let (_tmp, root, project) = fixture();
    let cancel = AtomicBool::new(false);
    let permissions = &[Permission::ReadDocuments];
    fs::create_dir(project.join("docs")).unwrap();
    fs::write(project.join("src.rs"), "private").unwrap();
    fs::write(project.join("plan.PdF"), "%PDF-").unwrap();
    fs::write(project.join("plan.pdf.bak"), "private").unwrap();
    symlink(project.join("src.rs"), project.join("fake.pdf")).unwrap();
    let mut io = ProjectIo::new(&root, Some(&project), true, permissions);
    let rows = io.handle("list", json!({"path":""}), &cancel).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    for name in ["plan.PdF", "docs"] {
        assert!(rows.as_array().unwrap().iter().any(|r| r["name"] == name));
    }
    let read = |path: &str| json!({"path":path,"offset":0});
    assert_eq!(
        io.handle("read", read("plan.PdF"), &cancel).unwrap()["size"],
        5
    );
    for path in ["src.rs", "fake.pdf", "plan.pdf.bak", "../plan.PdF"] {
        assert!(io.handle("read", read(path), &cancel).is_err());
    }
    for op in ["write", "mkdir", "cancel"] {
        assert_eq!(
            io.handle(op, read("plan.PdF"), &cancel).unwrap_err(),
            DENIED
        );
    }
    fs::File::create(project.join("large.doc"))
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    assert!(io.handle("read", read("large.doc"), &cancel).is_err());
    let mut blocked = ProjectIo::new(&root, Some(&project), false, permissions);
    assert!(blocked.handle("read", read("plan.PdF"), &cancel).is_err());
}
