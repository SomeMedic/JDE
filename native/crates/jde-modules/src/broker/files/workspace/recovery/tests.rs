use super::*;
use crate::{Permission, package};
use serde_json::json;
use std::fs;
use std::os::unix::fs::symlink;
use tempfile::tempdir;

const MISSION: &str = "jde.mission";
const BOARD: &str = r#"{"schema":1,"name":"Atlas","tasks":[{"branch":"demo","commits":["123abcd"],"resources":[{"source":"horizon"},{"source":"voyager"}]}]}"#;

fn install(manager: &Manager, module: &str) -> String {
    let name = json!({"en":"Workspace","ru":"Проект"});
    let permission = if module == "jde.cassini" {
        Permission::ReadDocuments
    } else {
        Permission::ReadProject
    };
    let manifest = serde_json::from_value(json!({
        "id":module,"version":"1.0.0","protocol":1,
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "name":name,"description":name,"permissions":[permission],
        "commands":[{"id":"run","title":name}]
    }))
    .unwrap();
    let key = package::generate_key().unwrap();
    let publisher = package::public_key(&key).unwrap();
    manager
        .store
        .install(
            &package::pack(&manifest, b"test", &key).unwrap(),
            &publisher,
            &[permission],
            &AtomicBool::new(false),
        )
        .unwrap();
    publisher
}

fn store(
    manager: &Manager,
    module: &str,
    publisher: &str,
    project: &Path,
) -> super::super::WorkspaceStore {
    super::super::WorkspaceStore::new(
        manager.profile_root(),
        module,
        publisher,
        Some(project),
        true,
        &[Permission::ReadProject],
    )
}

fn save(s: &mut super::super::WorkspaceStore, revision: u64, text: &str) {
    s.save(revision, 0, text.into(), true, &AtomicBool::new(false))
        .unwrap();
}

#[test]
fn publisher_and_project_matrix_preserves_the_original_and_never_switches_automatically() {
    for changed_key in [false, true] {
        for moved in [false, true] {
            let tmp = tempdir().unwrap();
            let manager = Manager::new(tmp.path().join("modules"), "0.1.10".into());
            let publisher = install(&manager, MISSION);
            install(&manager, "jde.horizon");
            let original = tmp.path().join("Atlas");
            fs::create_dir(&original).unwrap();
            let old = if changed_key {
                "ab".repeat(32)
            } else {
                publisher.clone()
            };
            let mut s = store(&manager, MISSION, &old, &original);
            save(&mut s, 0, BOARD);
            save(&mut s, 1, BOARD);
            let project = if moved {
                let path = tmp.path().join("Moved");
                fs::rename(&original, &path).unwrap();
                path
            } else {
                let alias = tmp.path().join("alias");
                symlink(&original, &alias).unwrap();
                alias
            };
            let hint = manager.workspace_recovery(MISSION, &project, true).unwrap();
            let mut target = store(&manager, MISSION, &publisher, &project);
            if !changed_key && !moved {
                assert!(hint.is_none());
                assert_eq!(
                    Document::read(target.binding.as_ref().unwrap())
                        .unwrap()
                        .revision,
                    2
                );
                continue;
            }
            assert_eq!(
                target.load(0, &AtomicBool::new(false)).unwrap()["revision"],
                0
            );
            let hint = hint.unwrap();
            assert_eq!(hint.publisher, publisher);
            let report = if moved {
                assert!(hint.same_project.is_none());
                let sources = manager.workspace_list(MISSION, &project, true).unwrap();
                let receipt = manager
                    .workspace_export(MISSION, &project, true, &sources[0].source)
                    .unwrap();
                manager
                    .workspace_import(MISSION, &project, true, &receipt.confirmation)
                    .unwrap()
            } else {
                let candidate = hint.same_project.unwrap();
                assert_eq!(candidate.publisher, old);
                assert_eq!(candidate.revision, 2);
                manager
                    .restore_workspace(MISSION, &project, true, &candidate)
                    .unwrap()
            };
            assert_eq!(report.revision, 2);
            assert_eq!((report.restored_links, report.unavailable_links), (1, 3));
            assert_eq!(
                Document::read(target.binding.as_ref().unwrap())
                    .unwrap()
                    .text,
                BOARD
            );
            assert!(
                manager
                    .workspace_recovery(MISSION, &project, true)
                    .unwrap()
                    .is_none()
            );
            save(&mut target, 2, BOARD);
            assert_eq!(
                Document::read(s.binding.as_ref().unwrap())
                    .unwrap()
                    .revision,
                2
            );
        }
    }
}

#[test]
fn import_is_bound_to_profile_destination_and_unchanged_source() {
    let tmp = tempdir().unwrap();
    let manager = Manager::new(tmp.path().join("modules"), "0.1.10".into());
    let other = Manager::new(tmp.path().join("other"), "0.1.10".into());
    let publisher = install(&manager, MISSION);
    install(&other, MISSION);
    let project = tmp.path();
    let moved = project.join("another");
    fs::create_dir(&moved).unwrap();
    let mut old = store(&manager, MISSION, &"cd".repeat(32), project);
    save(&mut old, 0, BOARD);
    let candidate = manager
        .workspace_recovery(MISSION, project, true)
        .unwrap()
        .unwrap()
        .same_project
        .unwrap();
    for (m, destination, trusted) in [
        (&manager, project, false),
        (&manager, moved.as_path(), true),
        (&other, project, true),
    ] {
        assert!(
            m.restore_workspace(MISSION, destination, trusted, &candidate)
                .is_err()
        );
    }
    let lease = manager.lease(MISSION, false).unwrap();
    assert_eq!(
        manager
            .restore_workspace(MISSION, project, true, &candidate)
            .unwrap_err(),
        "module_busy"
    );
    drop(lease);
    save(&mut old, 1, BOARD);
    assert!(
        manager
            .restore_workspace(MISSION, project, true, &candidate)
            .is_err()
    );
    let source = manager
        .workspace_list(MISSION, project, true)
        .unwrap()
        .pop()
        .unwrap()
        .source;
    let copy = manager
        .workspace_export(MISSION, project, true, &source)
        .unwrap();
    assert!(
        manager
            .workspace_import(MISSION, project, true, "")
            .is_err()
    );
    assert!(
        manager
            .workspace_import(MISSION, &moved, true, &copy.confirmation)
            .is_err()
    );
    assert!(
        manager
            .workspace_import(MISSION, project, false, &copy.confirmation)
            .is_err()
    );
    let original = fs::read(&copy.path).unwrap();
    fs::write(&copy.path, b"changed").unwrap();
    assert!(
        manager
            .workspace_import(MISSION, project, true, &copy.confirmation)
            .is_err()
    );
    fs::write(&copy.path, original).unwrap();
    let mut current = store(&manager, MISSION, &publisher, project);
    assert_eq!(
        Document::read(current.binding.as_ref().unwrap())
            .unwrap()
            .revision,
        0
    );
    save(&mut current, 0, r#"{"schema":1,"tasks":[]}"#);
    assert!(
        manager
            .workspace_import(MISSION, project, true, &copy.confirmation)
            .is_err()
    );
    assert_eq!(
        Document::read(current.binding.as_ref().unwrap())
            .unwrap()
            .revision,
        1
    );
}

#[test]
fn legacy_snapshots_are_identified_by_exact_project_and_an_existing_public_pin() {
    let tmp = tempdir().unwrap();
    let manager = Manager::new(tmp.path().join("modules"), "0.1.10".into());
    let old = install(&manager, MISSION);
    let project = tmp.path();
    for (module, body) in [
        ("jde.horizon", r#"{"tabs":[{"title":"Test"}],"history":[]}"#),
        ("jde.cassini", r#"[{"path":"sample.pdf","fingerprint":42}]"#),
    ] {
        let recipient = install(&manager, module);
        let mut previous = store(&manager, module, &old, project);
        save(&mut previous, 0, body);
        let dir = manager.root.join("data").join(module);
        fs::remove_file(dir.join(format!("publisher-{old}.hint"))).unwrap();
        let candidate = manager
            .workspace_recovery(module, project, true)
            .unwrap()
            .unwrap()
            .same_project
            .unwrap();
        assert_eq!(candidate.publisher, old);
        assert!(
            manager
                .workspace_recovery(module, project, false)
                .unwrap()
                .is_none()
        );
        assert!(manager.workspace_list(module, project, false).is_err());
        let report = manager
            .restore_workspace(module, project, true, &candidate)
            .unwrap();
        assert_eq!(
            (
                report.revision,
                report.restored_links,
                report.unavailable_links
            ),
            (1, 0, 0)
        );
        let current = store(&manager, module, &recipient, project);
        assert_eq!(
            Document::read(current.binding.as_ref().unwrap())
                .unwrap()
                .text,
            body
        );
        assert_eq!(
            Document::read(previous.binding.as_ref().unwrap())
                .unwrap()
                .text,
            body
        );
    }
}

#[test]
fn ambiguous_matches_require_manual_choice_and_reject_corruption_and_links() {
    let tmp = tempdir().unwrap();
    let manager = Manager::new(tmp.path().join("modules"), "0.1.10".into());
    let publisher = install(&manager, MISSION);
    let project = tmp.path();
    for key in ["12".repeat(32), "34".repeat(32)] {
        let mut previous = store(&manager, MISSION, &key, project);
        save(&mut previous, 0, BOARD);
    }
    let hint = manager
        .workspace_recovery(MISSION, project, true)
        .unwrap()
        .unwrap();
    assert!(hint.same_project.is_none());
    let sources = manager.workspace_list(MISSION, project, true).unwrap();
    assert_eq!(sources.len(), 2);
    assert!(
        manager
            .workspace_export(MISSION, project, true, "../test")
            .is_err()
    );
    let source = &sources[0].source;
    let dir = manager.root.join("data").join(MISSION);
    let path = dir.join(format!("workspace-{source}.json"));
    let original = fs::read(&path).unwrap();
    fs::write(
        &path,
        String::from_utf8_lossy(&original).replace("Atlas", "Changed"),
    )
    .unwrap();
    assert!(
        manager
            .workspace_export(MISSION, project, true, source)
            .is_err()
    );
    let outside = tmp.path().join("outside");
    fs::write(&outside, &original).unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&outside, &path).unwrap();
    assert!(
        manager
            .workspace_export(MISSION, project, true, source)
            .is_err()
    );
    fs::remove_file(&path).unwrap();
    fs::hard_link(&outside, &path).unwrap();
    assert!(
        manager
            .workspace_export(MISSION, project, true, source)
            .is_err()
    );
    fs::remove_file(&path).unwrap();
    fs::write(&path, &original).unwrap();
    let copy = manager
        .workspace_export(MISSION, project, true, source)
        .unwrap();
    let target = dir.join(Binding::key(&publisher, &project.canonicalize().unwrap()));
    symlink(&outside, &target).unwrap();
    assert!(
        manager
            .workspace_import(MISSION, project, true, &copy.confirmation)
            .is_err()
    );
    assert_eq!(fs::read(outside).unwrap(), original);
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn replacing_the_recipient_after_review_invalidates_both_confirmations() {
    let tmp = tempdir().unwrap();
    let manager = Manager::new(tmp.path().join("modules"), "0.1.10".into());
    let first = install(&manager, MISSION);
    let project = tmp.path();
    let mut previous = store(&manager, MISSION, &"ef".repeat(32), project);
    save(&mut previous, 0, BOARD);
    let review = manager
        .workspace_recovery(MISSION, project, true)
        .unwrap()
        .unwrap();
    assert_eq!(review.publisher, first);
    let candidate = review.same_project.unwrap();
    let export = manager
        .workspace_export(MISSION, project, true, &candidate.source)
        .unwrap();

    // Simulate replacing signed packages while retaining only the test profile's
    // data. A normal in-place update itself rejects a change of publisher pin.
    fs::rename(
        manager.root.join("packages"),
        tmp.path().join("previous-installation"),
    )
    .unwrap();
    let second = install(&manager, MISSION);
    assert_ne!(first, second);
    assert_eq!(
        manager
            .restore_workspace(MISSION, project, true, &candidate)
            .unwrap_err(),
        CONFLICT
    );
    assert_eq!(
        manager
            .workspace_import(MISSION, project, true, &export.confirmation)
            .unwrap_err(),
        CONFLICT
    );
    let current = store(&manager, MISSION, &second, project);
    assert_eq!(
        Document::read(current.binding.as_ref().unwrap())
            .unwrap()
            .revision,
        0
    );
    assert_eq!(
        Document::read(previous.binding.as_ref().unwrap())
            .unwrap()
            .text,
        BOARD
    );
    let fresh = manager
        .workspace_recovery(MISSION, project, true)
        .unwrap()
        .unwrap();
    assert_eq!(fresh.publisher, second);
    assert_eq!(
        manager
            .restore_workspace(MISSION, project, true, &fresh.same_project.unwrap())
            .unwrap()
            .revision,
        1
    );
}
