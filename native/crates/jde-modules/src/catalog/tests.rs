use super::*;
use crate::package;
use serde_json::json;
use std::fs;

struct TestSource {
    dir: tempfile::TempDir,
    root: PathBuf,
    index: String,
    binary: Vec<u8>,
    secret: String,
    public: String,
}

fn manifest() -> Manifest {
    serde_json::from_value(json!({
        "id":"dev.greet","version":"0.1.0","protocol":jde_module_sdk::PROTOCOL,
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "name":{"en":"Greeting","ru":"Приветствие"},
        "description":{"en":"Test command","ru":"Тестовая команда"},
        "commands":[{"id":"greet","title":{"en":"Hello","ru":"Привет"}}]
    }))
    .unwrap()
}

const NAME: &str = "module.jdemod";
static RUN: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(true);

impl TestSource {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("modules");
        let index = dir.path().join("catalog.json").to_str().unwrap().to_owned();
        let secret = package::generate_key().unwrap();
        let public = package::public_key(&secret).unwrap();
        let binary = package::pack(&manifest(), b"fake binary", &secret).unwrap();
        fs::write(
            &index,
            sign_entry(&manifest(), &binary, NAME, &secret).unwrap(),
        )
        .unwrap();
        add_catalog(&root, &index, &public).unwrap();
        Self {
            dir,
            root,
            index,
            binary,
            secret,
            public,
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join(NAME)
    }
}

#[test]
fn manager_filters_incompatible_entries_before_review_or_download() {
    let source = TestSource::new();
    let manager = crate::Manager::new(source.root.clone(), "0.1.0-beta.3".into());
    assert_eq!(manager.catalog(&RUN).unwrap().len(), 1);
    for index in 0..3 {
        let mut sample = manifest();
        match index {
            0 => sample.protocol += 1,
            1 => sample.jde = ">=99.0.0".into(),
            _ => sample.arch = "other".into(),
        }
        fs::write(
            &source.index,
            sign_entry(&sample, &source.binary, NAME, &source.secret).unwrap(),
        )
        .unwrap();
        assert!(manager.catalog(&RUN).unwrap().is_empty());
        let (shown, failed) = manager.catalog_with_errors(&RUN).unwrap();
        assert!(shown.is_empty());
        assert_eq!(failed, 0);
    }
}

#[test]
fn strata_requires_the_new_host_without_excluding_existing_orbit_or_relay() {
    let source = TestSource::new();
    let mut strata: Manifest =
        serde_json::from_str(include_str!("../../../../../modules/strata/module.json")).unwrap();
    // Test the real version/capability declaration on every CI platform.
    strata.os = std::env::consts::OS.into();
    strata.arch = std::env::consts::ARCH.into();
    assert_eq!(strata.jde, ">=0.1.10, <0.3.0");
    let binary = package::pack(&strata, b"test", &source.secret).unwrap();
    fs::write(
        &source.index,
        sign_entry(&strata, &binary, NAME, &source.secret).unwrap(),
    )
    .unwrap();
    for version in ["0.1.1", "0.1.1+strata-preview", "0.1.9", "0.3.0"] {
        let manager = crate::Manager::new(source.root.clone(), version.into());
        let (entries, failed) = manager.catalog_with_errors(&RUN).unwrap();
        assert!(
            entries.is_empty(),
            "incompatible host {version} offered Strata"
        );
        assert_eq!(failed, 0);
        assert_eq!(
            manager.store.inspect(&binary, &source.public).unwrap_err(),
            "Incompatible JDE version"
        );
        assert!(manager.installed().unwrap().is_empty());
    }
    let manager = crate::Manager::new(source.root.clone(), "0.1.10".into());
    assert_eq!(manager.catalog(&RUN).unwrap().len(), 1);
    assert_eq!(
        manager.store.inspect(&binary, &source.public).unwrap(),
        strata
    );
    for json in [
        include_str!("../../../../../modules/orbit/module.json"),
        include_str!("../../../../../modules/relay/module.json"),
    ] {
        let mut existing: Manifest = serde_json::from_str(json).unwrap();
        existing.os = std::env::consts::OS.into();
        existing.arch = std::env::consts::ARCH.into();
        assert!(
            manager.store.supports(&existing),
            "existing {} became incompatible",
            existing.id
        );
    }
}

#[test]
fn listing_does_not_read_package_and_fetch_requires_matching_publisher_digest_and_pin() {
    let source = TestSource::new();
    let mut entry = list(&source.root, &RUN).unwrap().pop().unwrap();
    assert_eq!(entry.manifest, manifest());
    assert_eq!(entry.size, source.binary.len() as u64);
    assert_eq!(entry.public_key, source.public);
    assert!(fetch(&entry, &RUN).is_err());
    fs::write(source.file(), &source.binary).unwrap();
    assert_eq!(fetch(&entry, &RUN).unwrap(), source.binary);
    let mut tampered = source.binary.clone();
    tampered[0] ^= 1;
    fs::write(source.file(), &tampered).unwrap();
    assert!(fetch(&entry, &RUN).is_err());
    fs::write(source.file(), &source.binary).unwrap();
    entry.manifest.id = "spoof".to_string();
    assert!(fetch(&entry, &RUN).is_err());
    entry.manifest = manifest();
    assert!(fetch(&entry, &CANCEL).is_err());
    assert!(list(&source.root, &CANCEL).is_err());
    remove_catalog(&source.root, &source.index).unwrap();
    assert!(fetch(&entry, &RUN).is_err());
    assert!(list(&source.root, &RUN).unwrap().is_empty());
}

#[test]
fn reject_tampered_catalog_wrong_signer_and_in_place_repinning() {
    let source = TestSource::new();
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(add_catalog(&source.root, &source.index, &other).is_err());
    let json = fs::read_to_string(&source.index).unwrap();
    fs::write(&source.index, json.replace("Greeting", "Tampered")).unwrap();
    assert!(list(&source.root, &RUN).is_err());
    fs::write(&source.index, json).unwrap();
    remove_catalog(&source.root, &source.index).unwrap();
    add_catalog(&source.root, &source.index, &other).unwrap();
    assert!(list(&source.root, &RUN).is_err());
    let (entries, failed) = list_with_errors(&source.root, &RUN).unwrap();
    assert_eq!(failed, 1);
    assert!(entries.is_empty());
}

#[test]
fn list_other_sources_when_one_is_offline_and_never_change_catalog_on_cancellation() {
    let source = TestSource::new();
    let offline = source.dir.path().join("missing.json");
    add_catalog(&source.root, offline.to_str().unwrap(), &source.public).unwrap();
    let (entries, failed) = list_with_errors(&source.root, &RUN).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(failed, 1);
    assert!(list(&source.root, &RUN).is_err());
    assert!(list_with_errors(&source.root, &CANCEL).is_err());
    assert_eq!(sources(&source.root).unwrap().len(), 2);
}

#[test]
fn prohibit_paths_credentials_redirects_and_ambiguous_names() {
    let source = TestSource::new();
    for invalid in [
        "http://example.org/catalog.json",
        "ftp://example.org/catalog.json",
        "https://user@example.org/catalog.json",
        "https://example.org/catalog.json?key=secret",
        "https://example.org/catalog.json#fragment",
        "catalog.json",
        "file:///tmp/catalog.json",
        "/tmp/file.json\n",
    ] {
        assert!(
            add_catalog(&source.root, invalid, &source.public).is_err(),
            "{invalid}"
        );
    }
    for file in [
        "../../outside.jdemod",
        "a/.jdemod",
        ".jdemod",
        "/tmp/data.jdemod",
        "f%2F.jdemod",
        "https://example.org/module.jdemod",
        "a.jdemod#x",
        "a.jdemod?key=x",
        "",
    ] {
        assert!(sign_entry(&manifest(), &source.binary, file, &source.secret).is_err());
    }
    assert!(add_catalog(&source.root, "https://example.org/catalog.json", "bad").is_err());
    assert!(
        add_catalog(
            &source.root,
            "https://example.org/catalog.json",
            &"0".repeat(64)
        )
        .is_err()
    );
    add_catalog(
        &source.root,
        "https://example.org/catalog.json",
        &source.public,
    )
    .unwrap();
    assert_eq!(sources(&source.root).unwrap().len(), 2);
    let example = "https://example.org/catalog.json";
    assert!(download(example, example, 100, &CANCEL).is_err());
}

#[cfg(unix)]
#[test]
fn refuse_profile_or_lock_symlinks_and_leave_existing_pins_untouched() {
    let source = TestSource::new();
    let link = source.dir.path().join("linked-profile");
    std::os::unix::fs::symlink(&source.root, &link).unwrap();
    assert!(sources(&link).is_err());
    assert!(remove_catalog(&link, &source.index).is_err());
    let lock = source.root.join(".catalogs.lock");
    fs::remove_file(&lock).unwrap();
    std::os::unix::fs::symlink(source.root.join("catalogs.json"), &lock).unwrap();
    assert!(remove_catalog(&source.root, &source.index).is_err());
    assert_eq!(list(&source.root, &RUN).unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn release_catalog_lock_even_when_a_spawn_retains_its_file_description() {
    let source = TestSource::new();
    let file = OpenOptions::new()
        .write(true)
        .open(source.root.join(".catalogs.lock"))
        .unwrap();
    file.try_lock().unwrap();
    let lock = crate::FileLock(file);
    // try_clone shares the same open file description, as a descriptor
    // inherited across fork does until the child completes exec.
    let inherited = lock.0.try_clone().unwrap();
    let next = source.dir.path().join("another.json");
    assert_eq!(
        add_catalog(&source.root, next.to_str().unwrap(), &source.public).unwrap_err(),
        "Catalog settings are busy"
    );
    assert_eq!(sources(&source.root).unwrap().len(), 1);
    drop(lock);
    add_catalog(&source.root, next.to_str().unwrap(), &source.public).unwrap();
    assert_eq!(sources(&source.root).unwrap().len(), 2);
    drop(inherited);
}

#[cfg(unix)]
#[test]
fn reject_symlinked_artifacts_and_oversized_indexes() {
    let source = TestSource::new();
    let entry = list(&source.root, &RUN).unwrap().pop().unwrap();
    let target = source.dir.path().join("target");
    fs::write(&target, &source.binary).unwrap();
    std::os::unix::fs::symlink(&target, source.file()).unwrap();
    assert!(fetch(&entry, &RUN).is_err());
    File::create(source.index)
        .unwrap()
        .set_len(MAX_INDEX as u64 + 1)
        .unwrap();
    assert!(list(&source.root, &RUN).is_err());
}

#[test]
fn redirects_are_limited_to_the_official_orbit_index_and_its_own_https_asset() {
    let source =
        "https://github.com/SomeMedic/JDE/releases/download/v0.1.0-beta.3/JDE-Orbit.jdemod.json";
    let package = source.strip_suffix(".json").unwrap();
    let args = |source: &str, url: &str| {
        download_command(source, url, 8192)
            .get_args()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect::<Vec<_>>()
    };
    for url in [source, package] {
        let options = args(source, url);
        assert_eq!(options[0], "-q");
        assert!(options.iter().any(|arg| arg == "--location"));
        for pair in [
            ["--proto", "=https"],
            ["--proto-redir", "=https"],
            ["--max-redirs", "4"],
        ] {
            assert!(options.windows(2).any(|chunk| chunk == pair));
        }
    }
    for other in [
        source.replace("github.com", "github.com.example.org"),
        source.replace("SomeMedic", "another-account"),
        source.replace("v0.1.0-beta.3", "latest"),
        source.replace("v0.1.0-beta.3", "v1.0.0/extra"),
        source.replace("JDE-Orbit", "custom"),
        format!("{source}?other"),
    ] {
        for url in [&*other, source, package] {
            assert!(!args(&other, url).iter().any(|arg| arg == "--location"));
        }
    }
    assert!(
        !args(source, &package.replace("Orbit", "Other"))
            .iter()
            .any(|arg| arg == "--location")
    );
}

#[test]
fn orbit_updates_follow_the_app_version_without_repinning_or_resubscribing() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), "0.1.0-beta.3".into());
    let initial = manager.sources().unwrap();
    manager
        .follow_orbit_release("0.1.0-beta.3", &f.public)
        .unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
    assert!(
        manager
            .orbit_release("0.1.0-beta.3", &f.public, &CANCEL)
            .is_err()
    );
    assert!(manager.orbit_release("../latest", &f.public, &RUN).is_err());
    assert!(manager.orbit_release("0.1.0-beta.3", "bad", &RUN).is_err());
    assert_eq!(manager.sources().unwrap(), initial);

    let old = pin_orbit(&f.root, "0.1.0-beta.3", &f.public.to_uppercase(), true).unwrap();
    assert_eq!(
        old,
        "https://github.com/SomeMedic/JDE/releases/download/v0.1.0-beta.3/JDE-Orbit.jdemod.json"
    );
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_orbit_release("0.2.0", &other).is_err());
    assert!(pin_orbit(&f.root, "0.2.0", &other, true).is_err());
    assert_eq!(read_pins(&f.root).unwrap().get(&old), Some(&f.public));
    manager.follow_orbit_release("0.2.0", &f.public).unwrap();
    let next = old
        .replace("v0.1.0-beta.3", "v0.2.0")
        .replace("JDE-Orbit", "JDE-Voyager");
    let pins = read_pins(&f.root).unwrap();
    assert_eq!(pins.len(), 2);
    assert_eq!(pins.get(&next), Some(&f.public));
    assert_eq!(pins.get(&f.index), Some(&f.public));
    assert!(!pins.contains_key(&old));
    manager.remove_catalog(&next).unwrap();
    manager.follow_orbit_release("0.3.0", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
}

#[test]
fn relay_subscription_is_independent_and_never_resurrected_or_rekeyed() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), "0.1.0".into());
    let initial = manager.sources().unwrap();
    manager.follow_relay_release("0.1.0", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
    assert!(manager.relay_release("0.1.0", &f.public, &CANCEL).is_err());
    assert_eq!(manager.sources().unwrap(), initial);
    let orbit = pin_orbit(&f.root, "0.1.0", &f.public, true).unwrap();
    let relay = pin_release(&f.root, "0.1.0", &f.public, true, RELAY_INDEX).unwrap();
    assert_ne!(orbit, relay);
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_relay_release("0.1.1", &other).is_err());
    manager.follow_relay_release("0.1.1", &f.public).unwrap();
    let next = relay.replace("v0.1.0/", "v0.1.1/");
    let pins = read_pins(&f.root).unwrap();
    assert_eq!(pins.len(), initial.len() + 2);
    assert_eq!(pins.get(&orbit), Some(&f.public));
    assert_eq!(pins.get(&next), Some(&f.public));
    assert!(!pins.contains_key(&relay));
    manager.remove_catalog(&next).unwrap();
    manager.follow_relay_release("0.1.2", &f.public).unwrap();
    assert!(
        !read_pins(&f.root)
            .unwrap()
            .keys()
            .any(|url| release_source(url, RELAY_INDEX))
    );
}

#[test]
fn relay_catalog_rejects_another_modules_identity_filename_or_entry_point() {
    let f = TestSource::new();
    let source = pin_release(&f.root, "0.1.0", &f.public, true, RELAY_INDEX).unwrap();
    let mut relay = manifest();
    relay.id = "jde.relay".into();
    relay.commands[0].id = "open".into();
    let parse = |manifest: &Manifest, filename: &str| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(parse(&relay, RELAY_FILE).unwrap()[0].manifest, relay);
    assert!(parse(&relay, ORBIT_FILE).is_err());
    relay.id = "jde.orbit".into();
    assert!(parse(&relay, RELAY_FILE).is_err());
    relay.id = "jde.relay".into();
    relay.commands[0].id = "other".into();
    assert!(parse(&relay, RELAY_FILE).is_err());
}

#[test]
fn current_host_supports_every_bundled_catalog_manifest() {
    let root = tempfile::tempdir().unwrap();
    let manager = crate::Manager::new(root.path().to_owned(), env!("CARGO_PKG_VERSION").into());
    let manifests = [
        include_str!("../../../../../modules/orbit/module.json"),
        include_str!("../../../../../modules/relay/module.json"),
        include_str!("../../../../../modules/strata/module.json"),
        include_str!("../../../../../modules/nexus/module.json"),
        include_str!("../../../../../modules/pioneer/module.json"),
        include_str!("../../../../../modules/buran/module.json"),
        include_str!("../../../../../modules/mission/module.json"),
        include_str!("../../../../../modules/horizon/module.json"),
        include_str!("../../../../../modules/cassini/module.json"),
    ];
    assert_eq!(manifests.len(), RELEASE_MODULES.len());
    for (json, release) in manifests.into_iter().zip(RELEASE_MODULES) {
        let mut manifest: Manifest = serde_json::from_str(json).unwrap();
        assert_eq!(manifest.id, release.id);
        manifest.os = std::env::consts::OS.into();
        manifest.arch = std::env::consts::ARCH.into();
        assert!(manager.store.supports(&manifest), "{}", manifest.id);
    }
}

#[test]
fn pioneer_catalog_pins_package_identity_grants_and_subscription() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), env!("CARGO_PKG_VERSION").into());
    let initial = manager.sources().unwrap();
    manager.follow_pioneer_release("0.1.6", &f.public).unwrap();
    assert!(
        manager
            .pioneer_release("0.1.6", &f.public, &CANCEL)
            .is_err()
    );
    assert_eq!(manager.sources().unwrap(), initial);
    let source = pin_release(&f.root, "0.1.6", &f.public, true, PIONEER_INDEX).unwrap();
    assert_eq!(source, format!("{RELEASES}0.1.6/JDE-Pioneer.jdemod.json"));
    let mut manifest: Manifest =
        serde_json::from_str(include_str!("../../../../../modules/pioneer/module.json")).unwrap();
    manifest.os = std::env::consts::OS.into();
    manifest.arch = std::env::consts::ARCH.into();
    assert!(manager.store.supports(&manifest));
    assert!(
        !crate::Manager::new(f.root.clone(), "0.1.5".into())
            .store
            .supports(&manifest)
    );
    assert_eq!(manifest.id, "jde.pioneer");
    assert_eq!(manifest.commands.len(), 1);
    assert_eq!(manifest.commands[0].id, "open");
    assert_eq!(manifest.commands[0].surface, crate::Surface::Tab);
    assert_eq!(manifest.permissions.len(), 6);
    for grant in [
        crate::Permission::Interactive,
        crate::Permission::Outbound,
        crate::Permission::LoopbackListener,
        crate::Permission::Secrets,
        crate::Permission::ProjectUpload,
        crate::Permission::ProjectDownload,
    ] {
        assert!(manifest.permissions.contains(&grant));
    }
    let parse = |manifest: &Manifest, filename| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(
        parse(&manifest, PIONEER_FILE).unwrap()[0].manifest,
        manifest
    );
    assert!(parse(&manifest, NEXUS_FILE).is_err());
    manifest.id = "jde.nexus".into();
    assert!(parse(&manifest, PIONEER_FILE).is_err());
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_pioneer_release("0.1.7", &other).is_err());
    manager.follow_pioneer_release("0.1.7", &f.public).unwrap();
    let next = source.replace("v0.1.6/", "v0.1.7/");
    assert_eq!(read_pins(&f.root).unwrap().get(&next), Some(&f.public));
    manager.remove_catalog(&next).unwrap();
    manager.follow_pioneer_release("0.1.8", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
}

#[test]
fn buran_catalog_pins_package_identity_grants_and_subscription() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), env!("CARGO_PKG_VERSION").into());
    let initial = manager.sources().unwrap();
    manager.follow_buran_release("0.1.7", &f.public).unwrap();
    assert!(manager.buran_release("0.1.7", &f.public, &CANCEL).is_err());
    assert_eq!(manager.sources().unwrap(), initial);
    let source = pin_release(&f.root, "0.1.7", &f.public, true, BURAN_INDEX).unwrap();
    assert_eq!(source, format!("{RELEASES}0.1.7/JDE-Buran.jdemod.json"));
    let mut manifest: Manifest =
        serde_json::from_str(include_str!("../../../../../modules/buran/module.json")).unwrap();
    manifest.os = std::env::consts::OS.into();
    manifest.arch = std::env::consts::ARCH.into();
    assert!(manager.store.supports(&manifest));
    assert!(
        !crate::Manager::new(f.root.clone(), "0.1.6".into())
            .store
            .supports(&manifest)
    );
    assert_eq!(manifest.id, "jde.buran");
    assert_eq!(manifest.commands.len(), 1);
    assert_eq!(manifest.commands[0].id, "open");
    assert_eq!(manifest.commands[0].surface, crate::Surface::Tab);
    assert_eq!(
        manifest.permissions,
        vec![
            crate::Permission::Interactive,
            crate::Permission::Containers
        ]
    );
    let parse = |manifest: &Manifest, filename| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(parse(&manifest, BURAN_FILE).unwrap()[0].manifest, manifest);
    assert!(parse(&manifest, NEXUS_FILE).is_err());
    manifest.id = "jde.nexus".into();
    assert!(parse(&manifest, BURAN_FILE).is_err());
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_buran_release("0.1.8", &other).is_err());
    manager.follow_buran_release("0.1.8", &f.public).unwrap();
    let next = source.replace("v0.1.7/", "v0.1.8/");
    assert_eq!(read_pins(&f.root).unwrap().get(&next), Some(&f.public));
    manager.remove_catalog(&next).unwrap();
    manager.follow_buran_release("0.1.9", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
}

#[test]
fn mission_catalog_pins_package_identity_grants_and_subscription() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), env!("CARGO_PKG_VERSION").into());
    let initial = manager.sources().unwrap();
    manager.follow_mission_release("0.1.8", &f.public).unwrap();
    assert!(
        manager
            .mission_release("0.1.8", &f.public, &CANCEL)
            .is_err()
    );
    assert_eq!(manager.sources().unwrap(), initial);
    let source = pin_release(&f.root, "0.1.8", &f.public, true, MISSION_INDEX).unwrap();
    assert_eq!(source, format!("{RELEASES}0.1.8/JDE-Mission.jdemod.json"));
    let mut manifest: Manifest =
        serde_json::from_str(include_str!("../../../../../modules/mission/module.json")).unwrap();
    manifest.os = std::env::consts::OS.into();
    manifest.arch = std::env::consts::ARCH.into();
    assert!(manager.store.supports(&manifest));
    assert!(
        !crate::Manager::new(f.root.clone(), "0.1.7".into())
            .store
            .supports(&manifest)
    );
    assert_eq!(manifest.id, "jde.mission");
    assert_eq!(manifest.commands.len(), 1);
    assert_eq!(manifest.commands[0].id, "open");
    assert_eq!(manifest.commands[0].surface, crate::Surface::Tab);
    assert_eq!(
        manifest.permissions,
        vec![
            crate::Permission::Interactive,
            crate::Permission::ReadProject,
            crate::Permission::Git
        ]
    );
    let parse = |manifest: &Manifest, filename| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(
        parse(&manifest, MISSION_FILE).unwrap()[0].manifest,
        manifest
    );
    assert!(parse(&manifest, NEXUS_FILE).is_err());
    manifest.id = "jde.nexus".into();
    assert!(parse(&manifest, MISSION_FILE).is_err());
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_mission_release("0.1.9", &other).is_err());
    manager.follow_mission_release("0.1.9", &f.public).unwrap();
    let next = source.replace("v0.1.8/", "v0.1.9/");
    assert_eq!(read_pins(&f.root).unwrap().get(&next), Some(&f.public));
    manager.remove_catalog(&next).unwrap();
    manager.follow_mission_release("0.1.10", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
}

#[test]
fn horizon_catalog_pins_package_identity_grants_and_subscription() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), env!("CARGO_PKG_VERSION").into());
    let initial = manager.sources().unwrap();
    manager.follow_horizon_release("0.1.9", &f.public).unwrap();
    assert!(
        manager
            .horizon_release("0.1.9", &f.public, &CANCEL)
            .is_err()
    );
    assert_eq!(manager.sources().unwrap(), initial);
    let source = pin_release(&f.root, "0.1.9", &f.public, true, HORIZON_INDEX).unwrap();
    assert_eq!(source, format!("{RELEASES}0.1.9/JDE-Horizon.jdemod.json"));
    let mut manifest: Manifest =
        serde_json::from_str(include_str!("../../../../../modules/horizon/module.json")).unwrap();
    manifest.os = std::env::consts::OS.into();
    manifest.arch = std::env::consts::ARCH.into();
    assert!(manager.store.supports(&manifest));
    assert!(
        !crate::Manager::new(f.root.clone(), "0.1.8".into())
            .store
            .supports(&manifest)
    );
    assert_eq!(manifest.id, "jde.horizon");
    assert_eq!(manifest.commands.len(), 1);
    assert_eq!(manifest.commands[0].id, "open");
    assert_eq!(manifest.commands[0].surface, crate::Surface::Tab);
    assert_eq!(
        manifest.permissions,
        vec![
            crate::Permission::Interactive,
            crate::Permission::ReadProject,
            crate::Permission::Outbound
        ]
    );
    let parse = |manifest: &Manifest, filename| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(
        parse(&manifest, HORIZON_FILE).unwrap()[0].manifest,
        manifest
    );
    assert!(parse(&manifest, MISSION_FILE).is_err());
    manifest.id = "jde.mission".into();
    assert!(parse(&manifest, HORIZON_FILE).is_err());
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_horizon_release("0.1.10", &other).is_err());
    manager.follow_horizon_release("0.1.10", &f.public).unwrap();
    let next = source.replace("v0.1.9/", "v0.1.10/");
    assert_eq!(read_pins(&f.root).unwrap().get(&next), Some(&f.public));
    manager.remove_catalog(&next).unwrap();
    manager.follow_horizon_release("0.1.11", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
}

#[test]
fn cassini_catalog_pins_package_identity_grants_and_subscription() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), env!("CARGO_PKG_VERSION").into());
    let initial = manager.sources().unwrap();
    manager.follow_cassini_release("0.1.10", &f.public).unwrap();
    assert!(
        manager
            .cassini_release("0.1.10", &f.public, &CANCEL)
            .is_err()
    );
    assert_eq!(manager.sources().unwrap(), initial);
    let source = pin_release(&f.root, "0.1.10", &f.public, true, CASSINI_INDEX).unwrap();
    assert_eq!(source, format!("{RELEASES}0.1.10/JDE-Cassini.jdemod.json"));
    let mut manifest: Manifest =
        serde_json::from_str(include_str!("../../../../../modules/cassini/module.json")).unwrap();
    manifest.os = std::env::consts::OS.into();
    manifest.arch = std::env::consts::ARCH.into();
    assert!(manager.store.supports(&manifest));
    assert!(
        !crate::Manager::new(f.root.clone(), "0.1.9".into())
            .store
            .supports(&manifest)
    );
    assert_eq!(manifest.id, "jde.cassini");
    assert_eq!(manifest.commands.len(), 1);
    assert_eq!(manifest.commands[0].id, "open");
    assert_eq!(manifest.commands[0].surface, crate::Surface::Tab);
    assert_eq!(
        manifest.permissions,
        vec![
            crate::Permission::Interactive,
            crate::Permission::ReadDocuments
        ]
    );
    let parse = |manifest: &Manifest, filename| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(
        parse(&manifest, CASSINI_FILE).unwrap()[0].manifest,
        manifest
    );
    assert!(parse(&manifest, HORIZON_FILE).is_err());
    manifest.id = "jde.horizon".into();
    assert!(parse(&manifest, CASSINI_FILE).is_err());
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_cassini_release("0.1.11", &other).is_err());
    manager.follow_cassini_release("0.1.11", &f.public).unwrap();
    let next = source.replace("v0.1.10/", "v0.1.11/");
    assert_eq!(read_pins(&f.root).unwrap().get(&next), Some(&f.public));
    manager.remove_catalog(&next).unwrap();
    manager.follow_cassini_release("0.1.12", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
}

#[test]
fn nexus_release_identity_and_access_match_the_actual_package() {
    let f = TestSource::new();
    let source = pin_release(&f.root, "0.1.3", &f.public, true, NEXUS_INDEX).unwrap();
    let mut nexus: Manifest =
        serde_json::from_str(include_str!("../../../../../modules/nexus/module.json")).unwrap();
    nexus.os = std::env::consts::OS.into();
    nexus.arch = std::env::consts::ARCH.into();
    assert_eq!(nexus.id, "jde.nexus");
    assert_eq!(nexus.commands.len(), 1);
    assert_eq!(nexus.commands[0].id, "open");
    assert_eq!(nexus.commands[0].surface, crate::Surface::Tab);
    assert_eq!(nexus.permissions.len(), 3);
    for grant in [
        crate::Permission::Interactive,
        crate::Permission::Outbound,
        crate::Permission::Secrets,
    ] {
        assert!(nexus.permissions.contains(&grant));
    }
    let manager = crate::Manager::new(f.root.clone(), env!("CARGO_PKG_VERSION").into());
    assert!(manager.store.supports(&nexus));
    for version in ["0.1.2", "0.1.2+nexus-preview", "0.1.9", "0.3.0"] {
        assert!(
            !crate::Manager::new(f.root.clone(), version.into())
                .store
                .supports(&nexus)
        );
    }
    let parse = |manifest: &Manifest, filename| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(parse(&nexus, NEXUS_FILE).unwrap()[0].manifest, nexus);
    assert!(parse(&nexus, STRATA_FILE).is_err());
    nexus.id = "jde.strata".into();
    assert!(parse(&nexus, NEXUS_FILE).is_err());
    nexus.id = "jde.nexus".into();
    nexus.commands[0].id = "other".into();
    assert!(parse(&nexus, NEXUS_FILE).is_err());
}

#[test]
fn nexus_subscription_is_opt_in_independent_and_respects_removal() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), "0.1.2".into());
    let strata = pin_release(&f.root, "0.1.2", &f.public, true, STRATA_INDEX).unwrap();
    let initial = manager.sources().unwrap();
    manager.follow_nexus_release("0.1.2", &f.public).unwrap();
    assert!(manager.nexus_release("0.1.2", &f.public, &CANCEL).is_err());
    assert_eq!(manager.sources().unwrap(), initial);
    let source = pin_release(&f.root, "0.1.2", &f.public, true, NEXUS_INDEX).unwrap();
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_nexus_release("0.1.3", &other).is_err());
    manager.follow_nexus_release("0.1.3", &f.public).unwrap();
    let next = source.replace("v0.1.2/", "v0.1.3/");
    let pins = read_pins(&f.root).unwrap();
    assert_eq!(pins.get(&strata), Some(&f.public));
    assert_eq!(pins.get(&next), Some(&f.public));
    assert!(!pins.contains_key(&source));
    manager.remove_catalog(&next).unwrap();
    manager.follow_nexus_release("0.1.4", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
}

#[test]
fn database_release_redirects_are_scoped_to_the_matching_package_only() {
    let redirects = |source: &str, url: &str| {
        download_command(source, url, 8192)
            .get_args()
            .any(|option| option == "--location")
    };
    for (index, other) in [(NEXUS_INDEX, STRATA_FILE), (STRATA_INDEX, NEXUS_FILE)] {
        let source = format!("{RELEASES}0.1.2/{index}");
        assert!(redirects(&source, &source));
        assert!(redirects(&source, source.strip_suffix(".json").unwrap()));
        assert!(!redirects(&source, &format!("{RELEASES}0.1.2/{other}")));
        let custom = source.replace("SomeMedic", "other");
        assert!(!redirects(&custom, &custom));
    }
}

#[test]
fn strata_subscription_is_independent_and_never_resurrected_or_rekeyed() {
    let f = TestSource::new();
    let manager = crate::Manager::new(f.root.clone(), "0.1.0".into());
    let initial = manager.sources().unwrap();
    manager.follow_strata_release("0.1.0", &f.public).unwrap();
    assert_eq!(manager.sources().unwrap(), initial);
    assert!(manager.strata_release("0.1.0", &f.public, &CANCEL).is_err());
    assert_eq!(manager.sources().unwrap(), initial);
    let orbit = pin_orbit(&f.root, "0.1.0", &f.public, true).unwrap();
    let strata = pin_release(&f.root, "0.1.0", &f.public, true, STRATA_INDEX).unwrap();
    assert_ne!(orbit, strata);
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    assert!(manager.follow_strata_release("0.1.1", &other).is_err());
    manager.follow_strata_release("0.1.1", &f.public).unwrap();
    let next = strata.replace("v0.1.0/", "v0.1.1/");
    let pins = read_pins(&f.root).unwrap();
    assert_eq!(pins.len(), initial.len() + 2);
    assert_eq!(pins.get(&orbit), Some(&f.public));
    assert_eq!(pins.get(&next), Some(&f.public));
    assert!(!pins.contains_key(&strata));
    manager.remove_catalog(&next).unwrap();
    manager.follow_strata_release("0.1.2", &f.public).unwrap();
    assert!(
        !read_pins(&f.root)
            .unwrap()
            .keys()
            .any(|url| release_source(url, STRATA_INDEX))
    );
}

#[test]
fn strata_catalog_rejects_another_modules_identity_filename_or_entry_point() {
    let f = TestSource::new();
    let source = pin_release(&f.root, "0.1.0", &f.public, true, STRATA_INDEX).unwrap();
    let mut strata = manifest();
    strata.id = "jde.strata".into();
    strata.commands[0].id = "open".into();
    let parse = |manifest: &Manifest, filename: &str| {
        let bytes = sign_entry(manifest, &f.binary, filename, &f.secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    assert_eq!(parse(&strata, STRATA_FILE).unwrap()[0].manifest, strata);
    assert!(parse(&strata, ORBIT_FILE).is_err());
    strata.id = "jde.orbit".into();
    assert!(parse(&strata, STRATA_FILE).is_err());
    strata.id = "jde.strata".into();
    strata.commands[0].id = "other".into();
    assert!(parse(&strata, STRATA_FILE).is_err());
}

#[test]
fn signed_orbit_review_is_bound_to_the_index_publisher_filename_and_entry_point() {
    let f = TestSource::new();
    let source = pin_orbit(&f.root, "0.1.0-beta.3", &f.public, true).unwrap();
    let mut orbit = manifest();
    orbit.id = "jde.orbit".into();
    orbit.commands[0].id = "open".into();
    let parse = |manifest: &Manifest, file: &str, secret: &str| {
        let bytes = sign_entry(manifest, &f.binary, file, secret).unwrap();
        parse_entries(&f.root, &source, &f.public, &bytes, &RUN)
    };
    let entry = parse(&orbit, ORBIT_FILE, &f.secret).unwrap().pop().unwrap();
    assert_eq!(entry.manifest, orbit);
    assert_eq!(entry.source, source);
    assert_eq!(entry.public_key, f.public);
    assert!(parse(&orbit, NAME, &f.secret).is_err());
    assert!(parse(&orbit, ORBIT_FILE, &package::generate_key().unwrap()).is_err());
    let mut wrong = orbit.clone();
    wrong.id = "another.module".into();
    assert!(parse(&wrong, ORBIT_FILE, &f.secret).is_err());
    orbit.commands[0].id = "other".into();
    assert!(parse(&orbit, ORBIT_FILE, &f.secret).is_err());
    // Removing the publisher between review and consent must stop the fetch before any I/O to GitHub.
    remove_catalog(&f.root, &source).unwrap();
    assert_eq!(
        fetch(&entry, &RUN).unwrap_err(),
        "Module source is no longer trusted"
    );
}

#[test]
fn renamed_releases_follow_only_the_same_module_and_publisher() {
    let f = TestSource::new();
    let other = package::public_key(&package::generate_key().unwrap()).unwrap();
    let families = [
        (ORBIT_INDEX, "Voyager", "jde.orbit"),
        (RELAY_INDEX, "Apollo", "jde.relay"),
        (STRATA_INDEX, "Kepler", "jde.strata"),
        (NEXUS_INDEX, "Hubble", "jde.nexus"),
    ];
    for (index, _, _) in families {
        pin_release(&f.root, "0.1.4", &f.public, true, index).unwrap();
    }
    let initial = read_pins(&f.root).unwrap();
    for (index, brand, id) in families {
        let old = format!("{RELEASES}0.1.4/{index}");
        assert_eq!(
            release_identity(&old),
            Some((index.strip_suffix(".json").unwrap(), id))
        );
        assert!(pin_release(&f.root, "0.1.5", &other, false, index).is_err());
        assert_eq!(read_pins(&f.root).unwrap().get(&old), Some(&f.public));
        let next = pin_release(&f.root, "0.1.5", &f.public, false, index).unwrap();
        let file = format!("JDE-{brand}.jdemod");
        assert_eq!(next, format!("{RELEASES}0.1.5/{file}.json"));
        assert_eq!(release_identity(&next), Some((file.as_str(), id)));
        assert!(release_identity(&format!("{next}?other")).is_none());
        let mut package = manifest();
        package.id = id.into();
        package.commands[0].id = "open".into();
        let parse = |m: &Manifest, filename: &str| {
            let signed = sign_entry(m, &f.binary, filename, &f.secret).unwrap();
            parse_entries(&f.root, &next, &f.public, &signed, &RUN)
        };
        assert_eq!(parse(&package, &file).unwrap()[0].manifest, package);
        assert!(parse(&package, index.strip_suffix(".json").unwrap()).is_err());
        package.id = "custom.example".into();
        assert!(parse(&package, &file).is_err());
        let pins = read_pins(&f.root).unwrap();
        assert!(!pins.contains_key(&old));
        assert_eq!(pins.get(&next), Some(&f.public));
        assert_eq!(pins.len(), initial.len());
    }
    for (index, _, _) in families {
        pin_release(&f.root, "0.1.4", &f.public, false, index).unwrap();
    }
    assert_eq!(read_pins(&f.root).unwrap(), initial);
}
