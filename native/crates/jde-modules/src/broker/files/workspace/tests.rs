use super::*;
use std::fs;
use std::os::unix::fs::symlink;

const MODULE: &str = "test.workspace";
const PUBLISHER: &str = "first-publisher";
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn store(profile: &Path, project: &Path) -> WorkspaceStore {
    WorkspaceStore::new(
        profile,
        MODULE,
        PUBLISHER,
        Some(project),
        true,
        &[Permission::ReadProject],
    )
}

fn save(s: &mut WorkspaceStore, revision: u64, text: &str) -> Reply<Value> {
    s.save(revision, 0, text.into(), true, &ACTIVE)
}

#[test]
fn private_by_profile_publisher_module_and_canonical_project() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    let project = root.path().join("left/Atlas");
    let other = root.path().join("right/Atlas");
    let alias = root.path().join("alias");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&other).unwrap();
    symlink(&project, &alias).unwrap();
    let mut s = store(&profile, &project);
    assert_eq!(
        s.load(0, &ACTIVE).unwrap(),
        json!({"name":"Atlas","revision":0,"chunk":"null","last":true})
    );
    assert_eq!(save(&mut s, 0, "[1]").unwrap(), 1);
    assert_eq!(
        store(&profile, &alias).load(0, &ACTIVE).unwrap()["chunk"],
        "[1]"
    );
    let scope = |module, publisher| {
        WorkspaceStore::new(
            &profile,
            module,
            publisher,
            Some(&project),
            true,
            &[Permission::ReadProject],
        )
    };
    for mut unrelated in [
        store(&profile, &other),
        store(&root.path().join("other"), &project),
        scope("test.another", PUBLISHER),
        scope(MODULE, "another-publisher"),
    ] {
        assert_eq!(unrelated.load(0, &ACTIVE).unwrap()["revision"], 0);
    }
    assert_eq!(fs::read_dir(project).unwrap().count(), 0);
}

#[test]
fn untrusted_or_ungranted_workspaces_cannot_read_or_write() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    for (trusted, project, permissions, error) in [
        (
            false,
            Some(root.path()),
            vec![Permission::ReadProject],
            "untrusted_project",
        ),
        (
            true,
            None,
            vec![Permission::ReadProject],
            "untrusted_project",
        ),
        (
            true,
            Some(root.path()),
            vec![Permission::WriteProject],
            DENIED,
        ),
    ] {
        let mut s =
            WorkspaceStore::new(&profile, MODULE, PUBLISHER, project, trusted, &permissions);
        assert_eq!(s.load(0, &ACTIVE).unwrap_err(), error);
        assert_eq!(save(&mut s, 0, "1").unwrap_err(), error);
    }
    assert!(!profile.exists());
}

#[test]
fn revisions_and_incomplete_transfers_are_invocation_scoped() {
    let project = tempfile::tempdir().unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut a = store(profile.path(), project.path());
    let mut b = store(profile.path(), project.path());
    a.save(0, 0, "[".into(), false, &ACTIVE).unwrap();
    assert_eq!(
        b.save(0, 1, "1]".into(), true, &ACTIVE).unwrap_err(),
        CONFLICT
    );
    assert_eq!(save(&mut b, 0, "42").unwrap(), 1);
    assert_eq!(
        a.save(0, 1, "1]".into(), true, &ACTIVE).unwrap_err(),
        CONFLICT
    );
    assert_eq!(save(&mut a, 0, "0").unwrap_err(), CONFLICT);
    for malformed in ["[", r#"{"title":"\ud800"}"#, r#"{"size":1e9999}"#] {
        assert_eq!(save(&mut a, 1, malformed).unwrap_err(), INVALID_DATA);
    }
    a.save(1, 0, "[".into(), false, &ACTIVE).unwrap();
    assert_eq!(
        a.save(1, 1, "3]".into(), true, &AtomicBool::new(true))
            .unwrap_err(),
        "cancelled"
    );
    assert_eq!(
        a.save(1, 1, "3]".into(), true, &ACTIVE).unwrap_err(),
        CONFLICT
    );
    assert_eq!(b.load(0, &ACTIVE).unwrap()["chunk"], "42");
    assert_eq!(
        save(&mut a, 1, r#"{"test":[1, -2, 0.5, "foo", null, true]}"#).unwrap(),
        2
    );
}

#[test]
fn snapshots_larger_than_a_frame_remain_consistent_across_writes() {
    let project = tempfile::tempdir().unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut s = store(profile.path(), project.path());
    let text = json!("🚀".repeat(300_000)).to_string();
    assert!(text.len() > jde_module_sdk::MAX_FRAME);
    let mut offset = 0;
    while offset < text.len() {
        let end = text.floor_char_boundary(offset + WORKSPACE_CHUNK);
        s.save(
            0,
            offset,
            text[offset..end].to_owned(),
            end == text.len(),
            &ACTIVE,
        )
        .unwrap();
        offset = end;
    }
    let mut reply = s.load(0, &ACTIVE).unwrap();
    let mut other = store(profile.path(), project.path());
    save(&mut other, 1, "true").unwrap();
    let mut body = String::new();
    loop {
        assert_eq!(reply["revision"], 1);
        body.push_str(reply["chunk"].as_str().unwrap());
        if reply["last"] == true {
            break;
        }
        reply = s.load(body.len(), &ACTIVE).unwrap();
    }
    assert_eq!(text, body);
    assert_eq!(s.load(0, &ACTIVE).unwrap()["chunk"], "true");
}

#[test]
fn corrupt_state_fails_closed_and_never_overwrites_a_symlink_target() {
    let project = tempfile::tempdir().unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut s = store(profile.path(), project.path());
    save(&mut s, 0, "[1]").unwrap();
    let key = &s.binding.as_ref().unwrap().key;
    let path = profile.path().join("data").join(MODULE).join(key);
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, original.replace("[1]", "[2]")).unwrap();
    assert_eq!(s.load(0, &ACTIVE).unwrap_err(), INVALID_DATA);
    assert_eq!(save(&mut s, 1, "[]").unwrap_err(), INVALID_DATA);
    fs::remove_file(&path).unwrap();
    let target = project.path().join("outside");
    fs::write(&target, "untouched").unwrap();
    symlink(&target, &path).unwrap();
    assert_eq!(save(&mut s, 0, "[]").unwrap_err(), INVALID_PATH);
    assert_eq!(fs::read_to_string(target).unwrap(), "untouched");
}

#[test]
fn oversized_or_discontinuous_transfers_leave_no_partial_state() {
    let project = tempfile::tempdir().unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut s = store(profile.path(), project.path());
    assert_eq!(
        s.save(0, 0, "x".repeat(WORKSPACE_CHUNK + 1), true, &ACTIVE)
            .unwrap_err(),
        LIMIT
    );
    assert_eq!(
        s.save(0, usize::MAX, "[]".into(), true, &ACTIVE)
            .unwrap_err(),
        LIMIT
    );
    s.save(0, 0, "[".into(), false, &ACTIVE).unwrap();
    assert_eq!(
        s.save(0, 2, "]".into(), true, &ACTIVE).unwrap_err(),
        CONFLICT
    );
    let mut offset = 0;
    while offset + WORKSPACE_CHUNK <= MAX_WORKSPACE_STATE {
        s.save(0, offset, "x".repeat(WORKSPACE_CHUNK), false, &ACTIVE)
            .unwrap();
        offset += WORKSPACE_CHUNK;
    }
    assert_eq!(
        s.save(0, offset, "x".repeat(WORKSPACE_CHUNK), true, &ACTIVE)
            .unwrap_err(),
        LIMIT
    );
    assert_eq!(s.load(0, &ACTIVE).unwrap()["revision"], 0);
}
