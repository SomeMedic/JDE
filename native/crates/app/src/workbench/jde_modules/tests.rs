use super::*;
use ::jde_modules::{Manifest, Permission, Surface, Text};
use serde_json::json;

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn sample() -> Installed {
    let title = Text {
        en: "Run Sample".into(),
        ru: "Запустить пример".into(),
    };
    Installed {
        manifest: Manifest {
            id: "sample.test".into(),
            name: Text {
                en: "Sample".into(),
                ru: "Пример".into(),
            },
            description: title.clone(),
            version: "1.2.3".into(),
            protocol: 1,
            jde: "*".into(),
            os: "macos".into(),
            arch: "aarch64".into(),
            permissions: vec![
                Permission::ReadProject,
                Permission::RunProcess,
                Permission::Connections,
            ],
            requires: vec!["git".into()],
            commands: vec![Command {
                id: "run".into(),
                title,
                surface: Surface::Message,
                shortcut: Some("cmd+alt+g".into()),
            }],
            settings: vec![],
        },
        public_key: "fa".repeat(32),
        enabled: true,
        previous: None,
    }
}

#[test]
fn permissions_and_dependencies_are_disclosed_in_both_languages() {
    let module = sample();
    let review = || review::package_detail(&module.manifest, &module.public_key, Some(2817));
    let large = || review::package_detail(&module.manifest, &module.public_key, Some(18_388_920));
    assert!(large().contains("18.4 MB (18388920 bytes)"));
    let detail = review();
    for field in [
        "sample.test",
        "1.2.3",
        "fafafafa",
        "git",
        "2817",
        "Read project files",
        "jde-module allow-tool",
        "jde-module connect",
    ] {
        assert!(detail.contains(field), "missing {field}");
    }
    let _russian = crate::nls::test_pack::russian();
    assert!(large().contains("18,4 МБ (18388920 байт)"));
    let detail = review();
    for field in [
        "Читать файлы проекта",
        "Внешние зависимости",
        "2817 байт",
        "Ключ издателя",
    ] {
        assert!(detail.contains(field), "missing {field}");
    }
}

#[test]
fn updates_use_version_precedence_instead_of_build_labels() {
    assert!(manager::newer("1.10.0", "1.9.0"));
    assert!(manager::newer("1.0.0", "1.0.0-beta.3"));
    assert!(!manager::newer("1.0.0+build.2", "1.0.0+build.1"));
    assert!(!manager::newer("1.0.0-beta.1", "1.0.0"));
    assert!(!manager::newer("invalid", "1.0.0"));
}

pub(super) fn orbit() -> Installed {
    let mut module = sample();
    if let Some(key) = manager::orbit_key() {
        module.public_key = key.into();
    }
    module.manifest.id = manager::ORBIT.into();
    module.manifest.name = Text {
        en: "Voyager".into(),
        ru: "Voyager".into(),
    };
    module.manifest.arch = std::env::consts::ARCH.into();
    module.manifest.permissions = vec![Permission::Interactive];
    module.manifest.requires.clear();
    module.manifest.commands[0].id = "open".into();
    module.manifest.commands[0].surface = Surface::Tab;
    module
}

pub(super) fn relay() -> Installed {
    let mut module = orbit();
    module.manifest.id = manager::RELAY.into();
    module.manifest.name = Text {
        en: "Apollo".into(),
        ru: "Apollo".into(),
    };
    module.manifest.permissions.push(Permission::Git);
    module
}

pub(super) fn strata() -> Installed {
    let mut module = orbit();
    module.manifest.id = manager::STRATA.into();
    module.manifest.name = Text {
        en: "Kepler".into(),
        ru: "Kepler".into(),
    };
    module
        .manifest
        .permissions
        .extend([Permission::LocalFiles, Permission::Secrets]);
    module
}

pub(super) fn nexus() -> Installed {
    let mut module = orbit();
    module.manifest =
        serde_json::from_str(include_str!("../../../../../../modules/nexus/module.json")).unwrap();
    module.manifest.os = std::env::consts::OS.into();
    module.manifest.arch = std::env::consts::ARCH.into();
    module
}

pub(super) fn pioneer() -> Installed {
    let mut module = orbit();
    module.manifest = serde_json::from_str(include_str!(
        "../../../../../../modules/pioneer/module.json"
    ))
    .unwrap();
    module.manifest.os = std::env::consts::OS.into();
    module.manifest.arch = std::env::consts::ARCH.into();
    module
}

pub(super) fn buran() -> Installed {
    let mut module = orbit();
    module.manifest =
        serde_json::from_str(include_str!("../../../../../../modules/buran/module.json")).unwrap();
    module.manifest.os = std::env::consts::OS.into();
    module.manifest.arch = std::env::consts::ARCH.into();
    module
}

pub(super) fn mission() -> Installed {
    let mut module = orbit();
    module.manifest = serde_json::from_str(include_str!(
        "../../../../../../modules/mission/module.json"
    ))
    .unwrap();
    module.manifest.os = std::env::consts::OS.into();
    module.manifest.arch = std::env::consts::ARCH.into();
    module
}

#[test]
fn mission_requires_the_signer_and_all_three_permissions() {
    let module = mission();
    let key = &module.public_key;
    let manifest = &module.manifest;
    assert!(manager::can_open_builtin(manifest, key, Some(key)));
    assert!(!manager::can_open_builtin(
        manifest,
        key,
        Some("different-key")
    ));
    for grant in [
        Permission::Interactive,
        Permission::ReadProject,
        Permission::Git,
    ] {
        let mut reduced = manifest.clone();
        reduced.permissions.retain(|p| *p != grant);
        assert!(!manager::can_open_builtin(&reduced, key, Some(key)));
    }
}

pub(super) fn horizon() -> Installed {
    let mut module = orbit();
    module.manifest = serde_json::from_str(include_str!(
        "../../../../../../modules/horizon/module.json"
    ))
    .unwrap();
    module.manifest.os = std::env::consts::OS.into();
    module.manifest.arch = std::env::consts::ARCH.into();
    module
}

pub(super) fn cassini() -> Installed {
    let mut module = orbit();
    module.manifest = serde_json::from_str(include_str!(
        "../../../../../../modules/cassini/module.json"
    ))
    .unwrap();
    module.manifest.os = std::env::consts::OS.into();
    module.manifest.arch = std::env::consts::ARCH.into();
    module
}

#[test]
fn horizon_requires_the_signer_and_all_three_permissions() {
    let module = horizon();
    let key = &module.public_key;
    let manifest = &module.manifest;
    assert!(manager::can_open_builtin(manifest, key, Some(key)));
    assert!(!manager::can_open_builtin(
        manifest,
        key,
        Some("different-key")
    ));
    for grant in [
        Permission::Interactive,
        Permission::ReadProject,
        Permission::Outbound,
    ] {
        let mut reduced = manifest.clone();
        reduced.permissions.retain(|p| *p != grant);
        assert!(!manager::can_open_builtin(&reduced, key, Some(key)));
    }
}

#[test]
fn cassini_discloses_document_read_access_in_both_languages() {
    let module = cassini();
    let detail = || review::package_detail(&module.manifest, &module.public_key, None);
    assert!(detail().contains("read PDF, DOC, DOCX and ODT files up to 64 MiB"));
    assert!(!detail().contains("for upload"));
    let _russian = crate::nls::test_pack::russian();
    assert!(detail().contains("читать файлы PDF, DOC, DOCX и ODT до 64 МиБ"));
    assert!(!detail().contains("для отправки на сервер"));
}

#[test]
fn cassini_requires_the_signer_and_only_viewer_permissions() {
    let module = cassini();
    let key = &module.public_key;
    let manifest = &module.manifest;
    assert!(manager::can_open_builtin(manifest, key, Some(key)));
    assert!(!manager::can_open_builtin(
        manifest,
        key,
        Some("different-key")
    ));
    for grant in [
        Permission::ReadProject,
        Permission::ProjectUpload,
        Permission::Outbound,
    ] {
        let mut broader = manifest.clone();
        broader.permissions.push(grant);
        assert!(!manager::can_open_builtin(&broader, key, Some(key)));
    }
    for grant in [Permission::Interactive, Permission::ReadDocuments] {
        let mut reduced = manifest.clone();
        reduced.permissions.retain(|p| *p != grant);
        assert!(!manager::can_open_builtin(&reduced, key, Some(key)));
    }
}

#[test]
fn buran_requires_containers_permission_and_discloses_engine_mounts_and_vm() {
    let mut module = buran();
    let key = &module.public_key;
    let manifest = &mut module.manifest;
    assert!(manager::can_open_builtin(manifest, key, Some(key)));
    assert!(!manager::can_open_builtin(manifest, "other", Some(key)));
    let detail = review::package_detail(manifest, key, None);
    for field in [
        "Docker daemon",
        "run images and Compose",
        "mount and modify files",
        "Colima VM",
        "Docker CLI, Compose, Buildx and a Docker Engine or Colima",
    ] {
        assert!(detail.contains(field), "{field}");
    }
    let _russian = crate::nls::test_pack::russian();
    let detail = review::package_detail(manifest, key, None);
    for field in [
        "Управлять Docker Engine",
        "запускать образы и Compose",
        "монтировать и изменять файлы",
        "виртуальной машиной Colima",
        "Docker CLI, Compose, Buildx и Docker Engine или Colima",
    ] {
        assert!(detail.contains(field), "{field}");
    }
    manifest
        .permissions
        .retain(|p| *p != Permission::Containers);
    assert!(!manager::can_open_builtin(manifest, key, Some(key)));
}

#[test]
fn pioneer_review_discloses_ssh_keys_files_and_local_listeners() {
    let module = pioneer();
    let manifest = &module.manifest;
    assert!(manager::can_open_builtin(
        manifest,
        &module.public_key,
        Some(&module.public_key)
    ));
    assert!(!manager::can_open_builtin(
        manifest,
        "wrong signer",
        Some(&module.public_key)
    ));
    let detail = review::package_detail(manifest, &module.public_key, None);
    for field in [
        "An SSH server with an SFTP subsystem",
        "SSH port forwarding",
        "binary files",
        "SSH passwords",
    ] {
        assert!(detail.contains(field), "{field}");
    }
    let _russian = crate::nls::test_pack::russian();
    let detail = review::package_detail(manifest, &module.public_key, None);
    for field in [
        "Сервер SSH с поддержкой SFTP",
        "проброса портов SSH",
        "двоичные",
        "ключи SSH",
    ] {
        assert!(detail.contains(field), "{field}");
    }
    assert!(!detail.contains("баз данных"));
    assert!(!detail.contains("An SSH server"));
}

#[test]
fn legacy_packages_use_the_current_brand_without_modifying_the_signed_manifest() {
    for (mut module, old, current) in [
        (orbit(), "Orbit", "Voyager"),
        (relay(), "Relay", "Apollo"),
        (strata(), "Strata", "Kepler"),
        (nexus(), "Nexus", "Hubble"),
    ] {
        module.manifest.name = Text {
            en: old.into(),
            ru: old.into(),
        };
        for ru in [false, true] {
            assert_eq!(
                manager::display_name(&module.manifest, &module.public_key, ru),
                current
            );
            assert_eq!(module.manifest.name.get(ru), old);
        }
        module.manifest.id = "custom.example".into();
        assert_eq!(
            manager::display_name(&module.manifest, &module.public_key, false),
            old
        );
    }
}

#[test]
fn nexus_review_localizes_access_and_authenticates_the_interactive_entry_point() {
    let module = nexus();
    let mut manifest = module.manifest.clone();
    let eligible = |manifest: &Manifest, publisher: &str| {
        manager::can_open_builtin(manifest, publisher, Some(&module.public_key))
    };
    assert!(eligible(&manifest, &module.public_key));
    assert!(!eligible(&manifest, "other signer"));
    let detail = review::package_detail(&manifest, &module.public_key, None);
    assert!(detail.contains("A MongoDB or Redis server"));
    assert!(detail.contains("private database credentials"));
    assert!(detail.contains("Connect directly"));
    let _russian = crate::nls::test_pack::russian();
    let detail = review::package_detail(&manifest, &module.public_key, None);
    assert!(detail.contains("Сервер MongoDB или Redis"));
    assert!(detail.contains("пароли баз данных"));
    assert!(!detail.contains("A MongoDB or Redis server"));
    manifest.commands[0].surface = Surface::Message;
    assert!(!eligible(&manifest, &module.public_key));
    manifest.commands[0].surface = Surface::Tab;
    manifest
        .permissions
        .retain(|p| *p != Permission::Interactive);
    assert!(!eligible(&manifest, &module.public_key));
}

#[test]
fn strata_auto_open_requires_its_reviewed_publisher_and_permissions() {
    let mut module = strata();
    module.manifest.requires = vec![
        "A database server, or an explicitly approved local SQLite file".into(),
        "Oracle Instant Client for Oracle connections".into(),
        "Custom DB client".into(),
    ];
    assert!(manager::can_open_builtin(
        &module.manifest,
        &module.public_key,
        Some(&module.public_key)
    ));
    assert!(!manager::can_open_builtin(
        &module.manifest,
        "different signer",
        Some(&module.public_key)
    ));
    let detail = review::package_detail(&module.manifest, &module.public_key, None);
    assert!(detail.contains("independently selected local files"));
    assert!(detail.contains("private database credentials"));
    let _russian = crate::nls::test_pack::russian();
    let detail = review::package_detail(&module.manifest, &module.public_key, None);
    assert!(detail.contains("отдельно выбранным локальным файлам"));
    assert!(detail.contains("пароли баз данных"));
    assert!(detail.contains("Сервер базы данных"));
    assert!(detail.contains("Для подключения к Oracle нужен Oracle Instant Client"));
    assert!(!detail.contains("A database server"));
    assert!(detail.contains("Custom DB client"));
}

#[test]
fn relay_auto_open_uses_the_same_signer_and_interactive_contract_as_orbit() {
    let module = relay();
    let eligible = |manifest: &Manifest, publisher: &str| {
        manager::can_open_builtin(manifest, publisher, Some(&module.public_key))
    };
    assert!(eligible(&module.manifest, &module.public_key));
    assert!(!eligible(&module.manifest, "a different signer"));
    let mut manifest = module.manifest.clone();
    manifest.id = "another.relay".into();
    assert!(!eligible(&manifest, &module.public_key));
    manifest.id = manager::RELAY.into();
    manifest.commands[0].surface = Surface::Message;
    assert!(!eligible(&manifest, &module.public_key));
    let detail = review::package_detail(&module.manifest, &module.public_key, None);
    for phrase in [
        "Read and change Git repositories",
        "hooks",
        "filters",
        "signing",
        "remotes",
        "credentials",
    ] {
        assert!(detail.contains(phrase), "{phrase}");
    }
    let _russian = crate::nls::test_pack::russian();
    let detail = review::package_detail(&module.manifest, &module.public_key, None);
    for phrase in [
        "Читать и изменять Git",
        "хуки",
        "фильтры",
        "подписи",
        "удалённым",
        "учётными",
    ] {
        assert!(detail.contains(phrase), "{phrase}");
    }
}

#[test]
fn orbit_auto_open_requires_the_expected_publisher_and_interactive_command() {
    let module = orbit();
    let key = module.public_key.as_str();
    let eligible =
        |manifest: &Manifest, pin: Option<&str>| manager::can_open_orbit(manifest, key, pin);
    assert!(eligible(&module.manifest, Some(key)));
    assert!(eligible(&module.manifest, None));
    assert!(!eligible(&module.manifest, Some("different signer")));
    let mut manifest = module.manifest;
    manifest.commands[0].surface = Surface::Message;
    assert!(!eligible(&manifest, Some(key)));
    manifest.commands[0].surface = Surface::Tab;
    manifest.permissions.clear();
    assert!(!eligible(&manifest, Some(key)));
}

pub(super) fn restrict_project(w: &mut Workbench) {
    use crate::workspace_trust::{Startup, WorkspaceTrust};
    let trust = WorkspaceTrust::new(
        Arc::new(std::sync::Mutex::new(storage::Storage::in_memory())),
        Startup {
            enabled: true,
            workspace: w.workspace(),
            empty_window_trusted: false,
            workspace_storage: &mut w.workspace_storage.lock().unwrap(),
            user_data: std::path::Path::new(""),
        },
    );
    w.workspace_trust = trust;
    assert!(!w.workspace_trust.is_trusted());
}

#[gpui::test]
fn orbit_refusal_and_stale_prompts_never_grant_trust_or_start_code(app: &mut gpui::TestAppContext) {
    builtin_refusal_and_stale_prompts(app, orbit());
}

#[gpui::test]
fn relay_refusal_and_stale_prompts_never_grant_trust_or_start_code(app: &mut gpui::TestAppContext) {
    builtin_refusal_and_stale_prompts(app, relay());
}

#[gpui::test]
fn strata_refusal_and_stale_prompts_never_grant_trust_or_start_code(
    app: &mut gpui::TestAppContext,
) {
    builtin_refusal_and_stale_prompts(app, strata());
}

#[gpui::test]
fn nexus_refusal_and_stale_prompts_never_grant_trust_or_start_code(app: &mut gpui::TestAppContext) {
    builtin_refusal_and_stale_prompts(app, nexus());
}

#[gpui::test]
fn pioneer_refusal_and_stale_prompts_never_grant_trust_or_start_code(
    app: &mut gpui::TestAppContext,
) {
    builtin_refusal_and_stale_prompts(app, pioneer());
}

#[gpui::test]
fn buran_refusal_and_stale_prompts_never_grant_trust_or_start_code(app: &mut gpui::TestAppContext) {
    builtin_refusal_and_stale_prompts(app, buran());
}

#[gpui::test]
fn mission_refusal_and_stale_prompts_never_grant_trust_or_start_code(
    app: &mut gpui::TestAppContext,
) {
    builtin_refusal_and_stale_prompts(app, mission());
}

#[gpui::test]
fn horizon_refusal_and_stale_prompts_never_grant_trust_or_start_code(
    app: &mut gpui::TestAppContext,
) {
    builtin_refusal_and_stale_prompts(app, horizon());
}

#[gpui::test]
fn cassini_refusal_and_stale_prompts_never_grant_trust_or_start_code(
    app: &mut gpui::TestAppContext,
) {
    builtin_refusal_and_stale_prompts(app, cassini());
}

fn builtin_refusal_and_stale_prompts(app: &mut gpui::TestAppContext, module: Installed) {
    use crate::workbench::part_grid::tests::{open, stores};
    let folder = std::path::Path::new(env!("VSCODE_SRC")).join("extensions/theme-defaults");
    let (w, cx) = open(Some(folder), &stores(), app);
    w.update(cx, |w, _| restrict_project(w));
    for action in ["cancel", "enter", "disable", "profile", "project"] {
        w.update_in(cx, |w, window, cx| {
            w.replace_modules(vec![module.clone()], window, cx);
            for _ in 0..2 {
                w.run_module(&module.manifest.id, "open", json!({}), window, cx);
            }
            assert_eq!(w.dialogs.len(), 1);
            assert_eq!(w.workspace_trust.requests.len(), 1);
            let prompt = &w.dialogs[0].dialog;
            assert_eq!(prompt.buttons.len(), 2);
            assert_eq!(prompt.cancel, Some(1));
            assert!(
                prompt.buttons[0]
                    .label
                    .contains(module.manifest.name.get(crate::nls::is_russian()))
            );
            assert!(prompt.detail.as_ref().unwrap().contains("theme-defaults"));
            match action {
                "enter" => {
                    assert!(w.custom_dialog_key(
                        &gpui::Keystroke::parse("enter").unwrap(),
                        window,
                        cx
                    ));
                    return;
                }
                "disable" => w.replace_modules(
                    vec![Installed {
                        enabled: false,
                        ..module.clone()
                    }],
                    window,
                    cx,
                ),
                "profile" => w.clear_module_profile(window, cx),
                "project" => w.folder = None,
                _ => {}
            }
            let button = if action == "cancel" {
                w.dialogs[0].dialog.cancel.unwrap()
            } else {
                0
            };
            w.close_custom_dialog(button, cx);
        });
        cx.run_until_parked();
        w.read_with(cx, |w, _| {
            assert!(!w.workspace_trust.is_trusted(), "{action}");
            assert!(w.modules.pending_trust.is_none());
            assert!(w.modules.running.is_none());
            assert!(w.workspace_trust.requests.is_empty());
        });
    }
}

#[gpui::test]
fn signed_orbit_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, orbit());
}

#[gpui::test]
fn signed_relay_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, relay());
}

#[gpui::test]
fn signed_strata_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, strata());
}

#[gpui::test]
fn signed_nexus_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, nexus());
}

#[gpui::test]
fn signed_pioneer_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, pioneer());
}

#[gpui::test]
fn signed_buran_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, buran());
}

#[gpui::test]
fn signed_mission_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, mission());
}

#[gpui::test]
fn signed_horizon_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, horizon());
}

#[gpui::test]
fn signed_cassini_install_continues_to_trust_and_rechecks_enablement_on_launch(
    app: &mut gpui::TestAppContext,
) {
    signed_builtin_install(app, cassini());
}

fn signed_builtin_install(app: &mut gpui::TestAppContext, module: Installed) {
    check_signed_install(app, module, false);
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn onboarding_install_requires_consent_and_never_launches_the_module(app: &mut gpui::TestAppContext) {
    check_signed_install(app, orbit(), true);
}

fn check_signed_install(app: &mut gpui::TestAppContext, module: Installed, setup: bool) {
    use crate::workbench::part_grid::tests::{open, stores};
    use ::jde_modules::{catalog, package};
    use std::fs;

    let secret = package::generate_key().unwrap();
    let key = package::public_key(&secret).unwrap();
    let home = std::env::temp_dir().join(format!("jde-builtin-install-{}", &key[..16]));
    fs::create_dir(&home).unwrap();
    let _fixture = Fixture(home.clone());
    let folder = home.join("project");
    fs::create_dir(&folder).unwrap();
    let (w, cx) = open((!setup).then_some(folder), &stores(), app);
    let manager = w.update(cx, |w, _| {
        restrict_project(w);
        let user = home.join("User");
        w.user_data_profiles.state = Some(crate::user_data_profile::ProfileState {
            current: storage::profiles::to_profile(
                "local",
                "Local",
                &user,
                &user,
                &Default::default(),
                None,
            ),
            workspace: None,
        });
        w.module_manager().unwrap()
    });
    let manifest = module.manifest;
    let id = manifest.id.as_str();
    let name = manifest.name.get(crate::nls::is_russian());
    let bytes = package::pack(&manifest, b"inert fixture", &secret).unwrap();
    let index = home.join("orbit.json");
    fs::write(home.join("orbit.jdemod"), &bytes).unwrap();
    fs::write(
        &index,
        catalog::sign_entry(&manifest, &bytes, "orbit.jdemod", &secret).unwrap(),
    )
    .unwrap();
    let source = index.to_str().unwrap();
    let run = AtomicBool::new(false);
    assert!(manager.pinned_local_catalog(source, &key, &run).is_err());
    manager.add_catalog(source, &key).unwrap();
    assert!(
        manager
            .pinned_local_catalog("orbit.json", &key, &run)
            .is_err()
    );
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.pinned_local_catalog(source, &other, &run).is_err());
    let entry = manager
        .pinned_local_catalog(source, &key, &run)
        .unwrap()
        .remove(0);
    if setup {
        for accept in [false, true] {
            let (tx, mut result) = futures::channel::oneshot::channel();
            w.update_in(cx, |w, window, cx| {
                w.review_module_then(entry.clone(), Some(tx), window, cx);
                assert!(!w.dialogs[0].dialog.buttons[0].label.contains(name));
                w.close_custom_dialog(usize::from(!accept), cx);
            });
            cx.run_until_parked();
            assert_eq!(result.try_recv().ok().flatten().is_some(), accept);
            assert_eq!(manager.installed().unwrap().len(), usize::from(accept));
            w.read_with(cx, |w, _| {
                assert_eq!(w.modules.installed.len(), usize::from(accept));
                assert!(w.dialogs.is_empty() && w.quick_inputs.current().is_none());
                assert!(w.modules.running.is_none() && w.modules.sessions.is_empty());
                assert!(w.editors.active().is_none());
            });
        }
        return;
    }
    w.update_in(cx, |w, window, cx| {
        w.review_module(entry.clone(), window, cx);
        let dialog = &w.dialogs[0].dialog;
        assert!(dialog.message.contains(&manifest.version));
        assert!(dialog.detail.as_ref().unwrap().contains(id));
        assert_eq!(
            dialog.buttons[0].label.contains(name),
            manager::orbit_key().is_none()
        );
    });
    cx.run_until_parked();
    let frame = cx.debug_bounds("dialog-frame").unwrap();
    let content = cx.debug_bounds("dialog-consent").unwrap();
    let action = cx.debug_bounds("dialog-action-0").unwrap();
    assert!(content.top() >= frame.top() && content.bottom() <= action.top());
    assert!(action.right() <= frame.right() && action.bottom() <= frame.bottom());
    w.update_in(cx, |w, window, cx| {
        assert!(w.custom_dialog_key(&gpui::Keystroke::parse("enter").unwrap(), window, cx));
    });
    cx.run_until_parked();
    assert!(manager.installed().unwrap().is_empty());
    // Keep this fixture independent of any compiled Preview catalog. The
    // opt-in integration test below checks that separate installation path.
    w.update_in(cx, |w, window, cx| {
        w.review_module(entry, window, cx);
        w.close_custom_dialog(0, cx);
    });
    cx.run_until_parked();
    w.update_in(cx, |w, window, cx| {
        assert_eq!(w.modules.installed.len(), 1);
        assert!(!w.workspace_trust.is_trusted());
        if manager::orbit_key().is_some() {
            // Our ephemeral test signer differs from the release pin. Explicit
            // launch is still allowed via the user's own signed catalog.
            assert!(w.dialogs.is_empty());
            let picker = w.quick_inputs.current().unwrap().id;
            w.hide_quick_input_by_id(picker, window, cx);
            w.run_module(id, "open", json!({}), window, cx);
        }
        assert_eq!(w.dialogs.len(), 1);
        assert!(w.modules.pending_trust.is_some());
        assert!(w.modules.running.is_none());
    });
    // Simulate another window disabling the package while the prompt is open.
    // The automatic invocation reaches the real manager but cannot run the fixture.
    manager.set_enabled(id, false).unwrap();
    w.update(cx, |w, cx| w.close_custom_dialog(0, cx));
    cx.run_until_parked();
    w.read_with(cx, |w, _| {
        assert!(w.workspace_trust.is_trusted());
        assert!(w.modules.pending_trust.is_none());
        assert!(w.modules.running.is_none());
        let disabled = errors::describe("Module is disabled");
        assert_eq!(
            w.notifications
                .model
                .items
                .iter()
                .filter(|n| n.message.raw == disabled)
                .count(),
            1
        );
    });
}

/// Exercise the real Install Apollo action only when a signed local artifact
/// has been built. Trust is refused, so the module executable never starts.
#[cfg(feature = "jde-preview")]
#[gpui::test]
#[ignore = "requires compiled JDE_PREVIEW_RELAY_INDEX and JDE_MODULE_PUBLIC_KEY"]
fn signed_relay_preview_install_requires_review_and_project_trust(app: &mut gpui::TestAppContext) {
    let source = option_env!("JDE_PREVIEW_RELAY_INDEX").expect("JDE_PREVIEW_RELAY_INDEX");
    preview_install(
        app,
        source,
        manager::RELAY,
        "Apollo",
        Permission::Git,
        Workbench::install_relay,
    );
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
#[ignore = "requires compiled JDE_PREVIEW_NEXUS_INDEX and JDE_MODULE_PUBLIC_KEY"]
fn signed_nexus_preview_install_requires_review_and_project_trust(app: &mut gpui::TestAppContext) {
    let source = option_env!("JDE_PREVIEW_NEXUS_INDEX").expect("JDE_PREVIEW_NEXUS_INDEX");
    preview_install(
        app,
        source,
        manager::NEXUS,
        "Hubble",
        Permission::Secrets,
        Workbench::install_nexus,
    );
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
#[ignore = "requires compiled JDE_PREVIEW_PIONEER_INDEX and JDE_MODULE_PUBLIC_KEY"]
fn signed_pioneer_preview_install_requires_review_and_project_trust(
    app: &mut gpui::TestAppContext,
) {
    let source = option_env!("JDE_PREVIEW_PIONEER_INDEX").expect("JDE_PREVIEW_PIONEER_INDEX");
    preview_install(
        app,
        source,
        manager::PIONEER,
        "Pioneer",
        Permission::Secrets,
        Workbench::install_pioneer,
    );
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
#[ignore = "requires compiled JDE_PREVIEW_BURAN_INDEX and JDE_MODULE_PUBLIC_KEY"]
fn signed_buran_preview_install_requires_review_and_project_trust(app: &mut gpui::TestAppContext) {
    let source = option_env!("JDE_PREVIEW_BURAN_INDEX").expect("JDE_PREVIEW_BURAN_INDEX");
    preview_install(
        app,
        source,
        manager::BURAN,
        "Buran",
        Permission::Containers,
        Workbench::install_buran,
    );
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
#[ignore = "requires compiled JDE_PREVIEW_MISSION_INDEX and JDE_MODULE_PUBLIC_KEY"]
fn signed_mission_preview_install_requires_review_and_project_trust(
    app: &mut gpui::TestAppContext,
) {
    let source = option_env!("JDE_PREVIEW_MISSION_INDEX").expect("JDE_PREVIEW_MISSION_INDEX");
    preview_install(
        app,
        source,
        manager::MISSION,
        "Mission",
        Permission::ReadProject,
        Workbench::install_mission,
    );
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
#[ignore = "requires compiled JDE_PREVIEW_HORIZON_INDEX and JDE_MODULE_PUBLIC_KEY"]
fn signed_horizon_preview_install_requires_review_and_project_trust(
    app: &mut gpui::TestAppContext,
) {
    let source = option_env!("JDE_PREVIEW_HORIZON_INDEX").expect("JDE_PREVIEW_HORIZON_INDEX");
    preview_install(
        app,
        source,
        manager::HORIZON,
        "Horizon",
        Permission::Outbound,
        Workbench::install_horizon,
    );
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
#[ignore = "requires compiled JDE_PREVIEW_CASSINI_INDEX and JDE_MODULE_PUBLIC_KEY"]
fn signed_cassini_preview_install_requires_review_and_project_trust(
    app: &mut gpui::TestAppContext,
) {
    let source = option_env!("JDE_PREVIEW_CASSINI_INDEX").expect("JDE_PREVIEW_CASSINI_INDEX");
    preview_install(
        app,
        source,
        manager::CASSINI,
        "Cassini",
        Permission::ReadDocuments,
        Workbench::install_cassini,
    );
}

#[cfg(feature = "jde-preview")]
fn preview_install(
    app: &mut gpui::TestAppContext,
    source: &str,
    id: &str,
    name: &str,
    permission: Permission,
    install: fn(&mut Workbench, &mut gpui::Window, &mut gpui::Context<Workbench>),
) {
    use crate::workbench::part_grid::tests::{open, stores};
    use ::jde_modules::package;
    use std::{fs, path::Path};

    let key = manager::orbit_key().expect("JDE_MODULE_PUBLIC_KEY");
    assert!(Path::new(source).is_absolute());
    assert!(
        Path::new(source).is_file(),
        "missing Preview catalog: {source}"
    );
    let unique = package::public_key(&package::generate_key().unwrap()).unwrap();
    let home = std::env::temp_dir().join(format!("{id}-preview-install-{}", &unique[..16]));
    fs::create_dir(&home).unwrap();
    let _fixture = Fixture(home.clone());
    let folder = home.join("project");
    fs::create_dir(&folder).unwrap();
    let (w, cx) = open(Some(folder), &stores(), app);
    let manager = w.update_in(cx, |w, window, cx| {
        restrict_project(w);
        let user = home.join("User");
        w.user_data_profiles.state = Some(crate::user_data_profile::ProfileState {
            current: storage::profiles::to_profile(
                "local",
                "Local",
                &user,
                &user,
                &Default::default(),
                None,
            ),
            workspace: None,
        });
        let manager = w.module_manager().unwrap();
        assert!(manager.sources().unwrap().is_empty());
        assert!(manager.installed().unwrap().is_empty());
        install(w, window, cx);
        manager
    });
    cx.run_until_parked();
    w.update(cx, |w, cx| {
        assert_eq!(
            w.dialogs.len(),
            1,
            "Install {name} must show package review"
        );
        let dialog = &w.dialogs[0].dialog;
        assert!(dialog.detail.as_deref().unwrap().contains(id));
        assert!(dialog.buttons[0].label.contains(name));
        let cancel = dialog.cancel.unwrap();
        w.close_custom_dialog(cancel, cx);
    });
    cx.run_until_parked();
    assert!(manager.installed().unwrap().is_empty());
    assert_eq!(manager.sources().unwrap().len(), 1);
    w.update_in(cx, install);
    cx.run_until_parked();
    w.update(cx, |w, cx| {
        assert_eq!(w.dialogs.len(), 1);
        w.close_custom_dialog(0, cx);
    });
    cx.run_until_parked();
    w.update(cx, |w, cx| {
        assert_eq!(w.modules.installed.len(), 1);
        let installed = &w.modules.installed[0];
        assert_eq!(installed.manifest.id, id);
        assert_eq!(installed.public_key, key);
        assert!(installed.manifest.permissions.contains(&permission));
        assert!(installed.enabled);
        assert!(!w.workspace_trust.is_trusted());
        assert!(w.modules.pending_trust.is_some());
        assert!(w.modules.running.is_none());
        assert_eq!(w.dialogs.len(), 1);
        let cancel = w.dialogs[0].dialog.cancel.unwrap();
        w.close_custom_dialog(cancel, cx);
    });
    cx.run_until_parked();
    w.read_with(cx, |w, _| {
        assert!(!w.workspace_trust.is_trusted());
        assert!(w.modules.pending_trust.is_none());
        assert!(w.modules.running.is_none());
        assert!(w.workspace_trust.requests.is_empty());
    });
}

#[test]
fn settings_preserve_string_content_and_reject_wrong_number_types() {
    assert_eq!(
        review::setting_value(&json!(""), " 42 "),
        Some(json!(" 42 "))
    );
    assert_eq!(review::setting_value(&json!(0), "-3.5"), Some(json!(-3.5)));
    for invalid in ["null", "true", "[]", "NaN", "\"3\""] {
        assert!(review::setting_value(&json!(0), invalid).is_none());
    }
}

#[gpui::test]
fn profile_commands_shortcuts_and_pickers_are_revocable(cx: &mut gpui::TestAppContext) {
    let root = std::path::Path::new(env!("VSCODE_SRC")).to_owned();
    let theme = crate::theme::load_theme(
        &[exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true).unwrap()],
        "Dark Modern",
    )
    .unwrap();
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        Workbench::new(
            theme,
            root.clone(),
            None,
            crate::languages::Languages::new(&[]),
            crate::default_settings(),
            crate::host_sync::HostSync::new(std::sync::mpsc::channel().0),
            cx,
        )
    });
    let _russian = crate::nls::test_pack::russian();
    workbench.update_in(cx, |w, window, cx| {
        let id = "jde.module.sample.test:run";
        assert!(w.commands.get(MANAGE).is_some());
        assert!(w.commands.get(CANCEL).is_some());
        w.replace_modules(vec![sample()], window, cx);
        let indirect = w.commands.get(id).unwrap();
        assert!(matches!(indirect(w, vec![], window, cx), Outcome::Ready(Err(_))));
        assert!(w.modules.running.is_none());
        assert!(!w.keybindings.resolver.lookup_keybindings(id).is_empty());
        w.set_command_palette_menu(w.quick_access.menu.clone());
        let titles: Vec<_> = w.quick_access.menu.iter().filter(|item| item.id == id).map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["Запустить пример"]);
        w.module_home(Vec::new(), window, cx);
        let picker = w.quick_inputs.current().unwrap();
        assert!(picker.match_on_description && picker.match_on_detail);
        assert!(matches!(&picker.items()[0], crate::quick_input::Entry::Item(row) if row.label == "Пример"));
        w.replace_modules(vec![Installed { enabled: false, ..sample() }], window, cx);
        assert!(w.commands.get(id).is_none());
        assert!(w.keybindings.resolver.lookup_keybindings(id).is_empty());
        assert!(!w.quick_access.menu.iter().any(|entry| entry.id == id));
        let cancel = Arc::new(AtomicBool::new(false));
        w.modules.running = Some(Running { module: None, project: None, cancel: cancel.clone(), notification: None, invocation: true, prompt: None });
        w.clear_module_profile(window, cx);
        assert!(cancel.load(Ordering::Acquire));
        assert!(w.modules.installed.is_empty());
    });
}

#[gpui::test]
fn manage_command_opens_empty_profile_and_cancelling_setup_leaves_it_empty(
    cx: &mut gpui::TestAppContext,
) {
    let root = std::path::Path::new(env!("VSCODE_SRC")).to_owned();
    let theme = crate::theme::load_theme(
        &[exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true).unwrap()],
        "Dark Modern",
    )
    .unwrap();
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        Workbench::new(
            theme,
            root,
            None,
            crate::languages::Languages::new(&[]),
            crate::default_settings(),
            crate::host_sync::HostSync::new(std::sync::mpsc::channel().0),
            cx,
        )
    });
    let home = std::env::temp_dir().join(format!("jde-empty-modules-{}", std::process::id()));
    assert!(!home.exists());
    workbench.update_in(cx, |w, window, cx| {
        let current = storage::profiles::to_profile(
            "clean",
            "Clean",
            &home,
            &home,
            &Default::default(),
            None,
        );
        w.user_data_profiles.state = Some(crate::user_data_profile::ProfileState {
            current,
            workspace: None,
        });
        drop(w.execute_command(MANAGE, vec![], window, cx));
    });
    cx.run_until_parked();
    workbench.update_in(cx, |w, window, cx| {
        let picker = w.quick_inputs.current_mut().unwrap();
        assert!(picker.title.as_deref().unwrap().contains("Clean"));
        let builtins = [
            manager::install_orbit_title(),
            manager::install_relay_title(),
            manager::install_strata_title(),
            manager::install_nexus_title(),
            manager::install_pioneer_title(),
            manager::install_buran_title(),
            manager::install_mission_title(),
            manager::install_horizon_title(),
            manager::install_cassini_title(),
        ];
        let install = builtins.len() * usize::from(manager::orbit_key().is_some());
        assert_eq!(picker.items().len(), install + 1);
        for (item, expected) in picker.items().iter().take(install).zip(builtins) {
            assert!(matches!(item, crate::quick_input::Entry::Item(row) if row.label == expected));
        }
        picker.set_active_items(&[install as i64]);
        picker.accept_from_ui();
        w.flush_quick_input_events(window, cx);
    });
    cx.run_until_parked();
    workbench.update(cx, |w, cx| {
        let prompt = &w.dialogs.first().unwrap().dialog;
        assert_eq!(prompt.inputs.len(), 2);
        assert!(prompt.inputs.iter().all(|field| field.value.is_empty()));
        w.close_custom_dialog(prompt.cancel.unwrap(), cx);
    });
    cx.run_until_parked();
    assert!(!home.exists());
}

#[gpui::test]
fn prompts_return_only_explicit_text_or_list_choices(cx: &mut gpui::TestAppContext) {
    let root = std::path::Path::new(env!("VSCODE_SRC")).to_owned();
    let theme = crate::theme::load_theme(
        &[exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true).unwrap()],
        "Dark Modern",
    )
    .unwrap();
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        Workbench::new(
            theme,
            root,
            None,
            crate::languages::Languages::new(&[]),
            crate::default_settings(),
            crate::host_sync::HostSync::new(std::sync::mpsc::channel().0),
            cx,
        )
    });
    let request = |items| {
        let (reply, result) = std::sync::mpsc::sync_channel(1);
        (
            Event::Prompt {
                module: "sample.probe".into(),
                label: "Answer".into(),
                items,
                reply,
            },
            result,
        )
    };
    let (event, name) = request(Vec::new());
    let (overlap, dismissed) = request(Vec::new());
    workbench.update_in(cx, |w, window, cx| {
        w.modules.running = Some(Running {
            module: None,
            project: None,
            cancel: Arc::new(AtomicBool::new(false)),
            notification: None,
            invocation: true,
            prompt: None,
        });
        w.module_prompt(event, window, cx);
        w.module_prompt(overlap, window, cx);
        assert!(dismissed.try_recv().unwrap().is_none());
        assert_eq!(w.dialogs.len(), 1);
        assert!(w.dialogs[0].dialog.message.contains("sample.probe"));
        w.dialogs[0].inputs[0].input.value = "Test".into();
        w.close_custom_dialog(0, cx);
    });
    cx.run_until_parked();
    assert_eq!(name.try_recv().unwrap().as_deref(), Some("Test"));
    let (event, color) = request(vec!["Blue".into(), "Green".into()]);
    workbench.update_in(cx, |w, window, cx| {
        w.module_prompt(event, window, cx);
        let picker = w.quick_inputs.current_mut().unwrap();
        picker.set_active_items(&[1]);
        picker.accept_from_ui();
        w.flush_quick_input_events(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(color.try_recv().unwrap().as_deref(), Some("Green"));
    let (event, dismissed) = request(Vec::new());
    workbench.update_in(cx, |w, window, cx| {
        w.module_prompt(event, window, cx);
        w.close_custom_dialog(1, cx);
    });
    cx.run_until_parked();
    assert!(dismissed.try_recv().unwrap().is_none());
}

/// Opt in only with the locally built workspace fixture. Uses a new key and
/// profile on each run. The terminal has an in-memory PTY, never a user shell.
#[gpui::test]
#[ignore = "set JDE_MODULE_TEST_PROBE to the absolute path of the SDK test probe"]
fn signed_probe_survives_crash(cx: &mut gpui::TestAppContext) {
    use ::jde_modules::{catalog, package};
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    let binary =
        PathBuf::from(std::env::var_os("JDE_MODULE_TEST_PROBE").expect("JDE_MODULE_TEST_PROBE"));
    assert!(binary.is_absolute());
    let executable = fs::read(binary).unwrap();
    let secret = package::generate_key().unwrap();
    let key = package::public_key(&secret).unwrap();
    let home = std::env::temp_dir().join(format!(
        "jde-gpui-module-{}-{}",
        std::process::id(),
        &key[..12]
    ));
    fs::create_dir(&home).unwrap();
    let _fixture = Fixture(home.clone());
    let mut manifest = sample().manifest;
    manifest.id = "sample.probe".into();
    manifest.arch = std::env::consts::ARCH.into();
    manifest.permissions.clear();
    manifest.requires.clear();
    manifest.commands[0].id = "crash".into();
    manifest.commands[0].shortcut = Some("cmd+alt+g".into());
    manifest.commands.push(Command {
        id: "ping".into(),
        title: Text {
            en: "Ping".into(),
            ru: "Пинг".into(),
        },
        surface: Surface::Tab,
        shortcut: Some("cmd+alt+p".into()),
    });
    let bytes = package::pack(&manifest, &executable, &secret).unwrap();
    let metadata = catalog::sign_entry(&manifest, &bytes, "probe.jdemod", &secret).unwrap();
    fs::write(home.join("probe.jdemod"), bytes).unwrap();
    let source = home.join("probe.jdemod.json");
    fs::write(&source, metadata).unwrap();
    let profile = home.join("User");
    let manager = Manager::new(profile.join("modules"), env!("CARGO_PKG_VERSION").into());
    manager.add_catalog(source.to_str().unwrap(), &key).unwrap();
    let entry = manager.catalog(&AtomicBool::new(false)).unwrap().remove(0);
    let doc = home.join("draft.txt");
    fs::write(&doc, "draft").unwrap();
    let root = Path::new(env!("VSCODE_SRC")).to_owned();
    let theme = crate::theme::load_theme(
        &[exthost::scan::scan_extension(&root.join("extensions/theme-defaults"), true).unwrap()],
        "Dark Modern",
    )
    .unwrap();
    let (sender, _receiver) = std::sync::mpsc::channel();
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        let settings = crate::default_settings();
        let mut w = Workbench::new(
            theme,
            root,
            None,
            crate::languages::Languages::new(&[]),
            settings,
            crate::host_sync::HostSync::new(sender),
            cx,
        );
        let current = storage::profiles::to_profile(
            "probe",
            "Probe",
            &profile,
            &profile,
            &Default::default(),
            None,
        );
        w.user_data_profiles.state = Some(crate::user_data_profile::ProfileState {
            current,
            workspace: None,
        });
        w
    });
    workbench.update_in(cx, |w, window, cx| {
        w.review_module(entry, window, cx);
        assert!(
            w.dialogs[0]
                .dialog
                .detail
                .as_deref()
                .unwrap()
                .contains("sample.probe")
        );
        assert!(w.modules.installed.is_empty());
        w.close_custom_dialog(0, cx);
    });
    cx.run_until_parked();
    let (terminal, history) = workbench.update_in(cx, |w, window, cx| {
        assert_eq!(w.modules.installed.len(), 1);
        let id = w.quick_inputs.current().unwrap().id;
        w.hide_quick_input_by_id(id, window, cx);
        let terminal = w.add_terminal(
            crate::terminal::ShellLaunchConfig {
                extension_pty: true,
                ..Default::default()
            },
            None,
            window,
            cx,
        );
        w.terminal_data(terminal, "line\r\n".repeat(90).as_bytes(), window, cx);
        let history = w
            .terminal_view
            .instance(terminal)
            .unwrap()
            .term
            .history_size();
        assert!(history > 0);
        w.open_file(doc.clone(), true, window, cx);
        (terminal, history)
    });
    cx.run_until_parked();
    cx.simulate_input("unsaved ");
    let text = workbench.update_in(cx, |w, window, cx| {
        let editor = w.editors.active().unwrap();
        assert!(editor.is_dirty());
        let text = editor.document().lines.join("\n");
        assert!(text.contains("unsaved"));
        w.dispatch_key(&gpui::Keystroke::parse("alt-cmd-g").unwrap(), window, cx);
        assert!(w.modules.running.is_some());
        text
    });
    cx.run_until_parked();
    workbench.update_in(cx, |w, window, cx| {
        assert!(w.modules.running.is_none());
        assert!(
            w.notifications
                .model
                .items
                .iter()
                .any(|item| item.severity == Severity::Error)
        );
        let editor = w.editors.active().unwrap();
        assert!(editor.is_dirty());
        assert_eq!(editor.document().lines.join("\n"), text);
        assert_eq!(w.terminal_view.group_instances(), vec![vec![terminal]]);
        assert_eq!(
            w.terminal_view
                .instance(terminal)
                .unwrap()
                .term
                .history_size(),
            history
        );
        w.dispatch_key(&gpui::Keystroke::parse("alt-cmd-p").unwrap(), window, cx);
        assert!(w.modules.running.is_some());
    });
    cx.run_until_parked();
    let path = Path::new("jde-module:sample.probe:ping");
    workbench.update_in(cx, |w, window, cx| {
        let editor = w.editors.active().unwrap();
        assert!(editor.document().is(crate::output::OUTPUT_SCHEME, path));
        assert_eq!(editor.document().lines.join("\n"), "pong");
        w.change_modules(
            |manager| manager.set_enabled("sample.probe", false),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    workbench.update_in(cx, |w, window, cx| {
        assert!(!w.modules.installed[0].enabled);
        assert!(w.commands.get("jde.module.sample.probe:ping").is_none());
        assert!(
            w.editors
                .model(crate::output::OUTPUT_SCHEME, path)
                .is_none()
        );
        assert_eq!(
            w.terminal_view
                .instance(terminal)
                .unwrap()
                .term
                .history_size(),
            history
        );
        w.clear_module_profile(window, cx);
    });
    assert_eq!(fs::read_to_string(doc).unwrap(), "draft");
}
