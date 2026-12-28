//! Profile-owned catalog sources. A user pins a publisher key independently of
//! the server. Listing only downloads signed metadata. Installation checks that
//! the approval, source pin, package digest, and signed manifest still agree.

use crate::package::{MAX_PACKAGE, decode, hex, sha256};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use jde_module_sdk::Manifest;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use url::Url;

#[cfg(test)]
mod tests;

const DOMAIN: &[u8] = b"JDE catalog entry v1\0";
const MAX_SOURCES: usize = 16;
const MAX_INDEX: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 256;
const RELEASES: &str = "https://github.com/SomeMedic/JDE/releases/download/v";
const ORBIT_INDEX: &str = "JDE-Orbit.jdemod.json";
const ORBIT_FILE: &str = "JDE-Orbit.jdemod";
const RELAY_INDEX: &str = "JDE-Relay.jdemod.json";
const RELAY_FILE: &str = "JDE-Relay.jdemod";
const STRATA_INDEX: &str = "JDE-Strata.jdemod.json";
const STRATA_FILE: &str = "JDE-Strata.jdemod";
const NEXUS_INDEX: &str = "JDE-Nexus.jdemod.json";
const NEXUS_FILE: &str = "JDE-Nexus.jdemod";
const PIONEER_INDEX: &str = "JDE-Pioneer.jdemod.json";
const PIONEER_FILE: &str = "JDE-Pioneer.jdemod";
const BURAN_INDEX: &str = "JDE-Buran.jdemod.json";
const BURAN_FILE: &str = "JDE-Buran.jdemod";
const MISSION_INDEX: &str = "JDE-Mission.jdemod.json";
const MISSION_FILE: &str = "JDE-Mission.jdemod";
const HORIZON_INDEX: &str = "JDE-Horizon.jdemod.json";
const HORIZON_FILE: &str = "JDE-Horizon.jdemod";
const CASSINI_INDEX: &str = "JDE-Cassini.jdemod.json";
const CASSINI_FILE: &str = "JDE-Cassini.jdemod";

// Module IDs and publisher pins survive a change of public package name.
// An index must still reference the exact filename for its own generation.
struct ReleaseModule {
    id: &'static str,
    original: (&'static str, &'static str),
    current: (&'static str, &'static str),
}

const RELEASE_MODULES: &[ReleaseModule] = &[
    ReleaseModule {
        id: "jde.orbit",
        original: (ORBIT_INDEX, ORBIT_FILE),
        current: ("JDE-Voyager.jdemod.json", "JDE-Voyager.jdemod"),
    },
    ReleaseModule {
        id: "jde.relay",
        original: (RELAY_INDEX, RELAY_FILE),
        current: ("JDE-Apollo.jdemod.json", "JDE-Apollo.jdemod"),
    },
    ReleaseModule {
        id: "jde.strata",
        original: (STRATA_INDEX, STRATA_FILE),
        current: ("JDE-Kepler.jdemod.json", "JDE-Kepler.jdemod"),
    },
    ReleaseModule {
        id: "jde.nexus",
        original: (NEXUS_INDEX, NEXUS_FILE),
        current: ("JDE-Hubble.jdemod.json", "JDE-Hubble.jdemod"),
    },
    ReleaseModule {
        id: "jde.pioneer",
        original: (PIONEER_INDEX, PIONEER_FILE),
        current: (PIONEER_INDEX, PIONEER_FILE),
    },
    ReleaseModule {
        id: "jde.buran",
        original: (BURAN_INDEX, BURAN_FILE),
        current: (BURAN_INDEX, BURAN_FILE),
    },
    ReleaseModule {
        id: "jde.mission",
        original: (MISSION_INDEX, MISSION_FILE),
        current: (MISSION_INDEX, MISSION_FILE),
    },
    ReleaseModule {
        id: "jde.horizon",
        original: (HORIZON_INDEX, HORIZON_FILE),
        current: (HORIZON_INDEX, HORIZON_FILE),
    },
    ReleaseModule {
        id: "jde.cassini",
        original: (CASSINI_INDEX, CASSINI_FILE),
        current: (CASSINI_INDEX, CASSINI_FILE),
    },
];

fn release_index(source: &str) -> Option<&str> {
    let (version, index) = source.strip_prefix(RELEASES)?.split_once('/')?;
    semver::Version::parse(version).ok()?;
    Some(index)
}

fn release_identity(source: &str) -> Option<(&'static str, &'static str)> {
    let index = release_index(source)?;
    RELEASE_MODULES.iter().find_map(|module| {
        [module.original, module.current]
            .into_iter()
            .find_map(|(name, file)| (name == index).then_some((file, module.id)))
    })
}

fn orbit_source(url: &str) -> bool {
    release_source(url, ORBIT_INDEX)
}

fn release_source(url: &str, index: &str) -> bool {
    release_index(url).is_some_and(|name| {
        RELEASE_MODULES
            .iter()
            .any(|module| module.original.0 == index && (name == index || name == module.current.0))
    })
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub manifest: Manifest,
    pub size: u64,
    pub public_key: String,
    pub(crate) root: PathBuf,
    source: String,
    proof: Proof,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    entries: Vec<Proof>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    // Sign the original UTF-8 bytes. Consumers need no JSON canonicalizer.
    payload: String,
    signature: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    file: String,
    manifest: Manifest,
    size: u64,
    sha256: String,
}

fn filename(file: &str) -> Result<(), String> {
    if file.len() > 200
        || !file.ends_with(".jdemod")
        || file.contains("..")
        || !file.as_bytes()[0].is_ascii_alphanumeric()
        || !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(
            "Expected a single .jdemod filename using letters, digits, dots, dashes or underscores"
                .into(),
        );
    }
    Ok(())
}

fn signed_bytes(payload: &str) -> Vec<u8> {
    [DOMAIN, payload.as_bytes()].concat()
}

/// Create a signed catalog for a single artifact. A publisher can concatenate
/// entries from separate catalogs without modifying or re-signing their payloads.
pub fn sign_entry(
    manifest: &Manifest,
    bytes: &[u8],
    file: &str,
    secret: &str,
) -> Result<Vec<u8>, String> {
    manifest.validate()?;
    filename(file)?;
    if bytes.is_empty() || bytes.len() > MAX_PACKAGE {
        return Err("Invalid module package size".into());
    }
    let key = SigningKey::from_bytes(&decode(secret)?);
    let payload = serde_json::to_string(&Payload {
        file: file.into(),
        manifest: manifest.clone(),
        size: bytes.len() as u64,
        sha256: sha256(bytes),
    })
    .map_err(|_| "Cannot encode module metadata")?;
    let signature = hex(&key.sign(&signed_bytes(&payload)).to_bytes());
    let json = serde_json::to_vec_pretty(&Catalog {
        entries: vec![Proof { payload, signature }],
    })
    .map_err(|_| "Cannot encode module catalog")?;
    if json.len() > MAX_INDEX {
        return Err("Module catalog is too large".into());
    }
    Ok(json)
}

fn verifying_key(key: &str) -> Result<VerifyingKey, String> {
    let k = VerifyingKey::from_bytes(&decode(key)?).map_err(|_| "Invalid publisher key")?;
    if k.is_weak() {
        return Err("Invalid publisher key".into());
    }
    Ok(k)
}

impl Proof {
    fn verify(&self, key: &VerifyingKey) -> Result<Payload, String> {
        let sig = Signature::from_bytes(&decode(&self.signature)?);
        key.verify_strict(&signed_bytes(&self.payload), &sig)
            .map_err(|_| "Invalid catalog signature or publisher key")?;
        let data: Payload =
            serde_json::from_str(&self.payload).map_err(|_| "Invalid catalog entry")?;
        filename(&data.file)?;
        data.manifest.validate()?;
        if data.size == 0 || data.size > MAX_PACKAGE as u64 || decode::<32>(&data.sha256).is_err() {
            return Err("Invalid package size or checksum in catalog".into());
        }
        Ok(data)
    }
}

fn location(s: &str) -> Result<String, String> {
    if s.len() > 4096 || s.chars().any(char::is_control) || s.contains('\\') || s.trim() != s {
        return Err("Invalid module source".into());
    }
    if Path::new(s).is_absolute() && s.ends_with(".json") && !s.contains("://") {
        return Ok(s.into());
    }
    let url = Url::parse(s).map_err(|_| "Expected an absolute .json path or HTTPS URL")?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.path().ends_with(".json")
    {
        return Err(
            "Catalog URLs must use HTTPS and a .json path without credentials, query, or fragment"
                .into(),
        );
    }
    Ok(url.into())
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Module download cancelled".into());
    }
    Ok(())
}

fn read_local(path: &Path, limit: usize, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    let meta = path
        .symlink_metadata()
        .map_err(|_| "Cannot inspect module file")?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err("Expected a regular module file within size limits".into());
    }
    let mut file = File::open(path).map_err(|_| "Cannot open module file")?;
    let mut bytes = Vec::new();
    let mut chunk = [0; 65536];
    loop {
        check_cancel(cancel)?;
        let n = file
            .read(&mut chunk)
            .map_err(|_| "Cannot read module file")?;
        if n == 0 {
            return Ok(bytes);
        }
        if n > limit - bytes.len() {
            return Err("Module file exceeds size limit".into());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
}

fn download_command(source: &str, url: &str, limit: usize) -> Command {
    // Only the official index and its own package may follow GitHub's HTTPS redirects.
    let mut command = Command::new("/usr/bin/curl");
    command.env_clear().arg("-q");
    if release_identity(source).is_some()
        && (url == source || source.strip_suffix(".json") == Some(url))
    {
        command.args(["--location", "--proto-redir", "=https", "--max-redirs", "4"]);
    }
    command
        .args([
            "--proto",
            "=https",
            "--globoff",
            "--silent",
            "--fail",
            "--connect-timeout",
            "6",
            "--max-time",
            "60",
            "--max-filesize",
            &limit.to_string(),
            "--write-out",
            "%{response_code}",
            "--url",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    command
}

fn download(source: &str, url: &str, limit: usize, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    check_cancel(cancel)?;
    // Also enforce the limit for chunked bodies on older macOS curl versions.
    let mut child = download_command(source, url, limit)
        .spawn()
        .map_err(|_| "Cannot start HTTPS transfer")?;
    let pipe = child.stdout.take().expect("piped curl output");
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(limit as u64 + 4)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let outcome = loop {
        if let Err(e) = check_cancel(cancel) {
            break Err(e);
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(_)) | Err(_) => break Err("Module HTTPS transfer failed".to_string()),
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
        }
    };
    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let bytes = reader.join().map_err(|_| "Module download interrupted")?;
    outcome?;
    let mut bytes = bytes.map_err(|_| "Cannot read module download")?;
    if bytes.len() > limit + 3 || !bytes.ends_with(b"200") {
        return Err("Invalid HTTPS status or response size".into());
    }
    bytes.truncate(bytes.len() - 3);
    Ok(bytes)
}

fn read_source(
    source: &str,
    file: Option<&str>,
    limit: usize,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    check_cancel(cancel)?;
    if let Some(file) = file {
        filename(file)?;
    }
    if source.starts_with("https://") {
        let mut url = Url::parse(source).map_err(|_| "Invalid catalog URL")?;
        if let Some(name) = file {
            url = url.join(name).map_err(|_| "Invalid package URL")?;
        }
        download(source, url.as_str(), limit, cancel)
    } else {
        let path = Path::new(source);
        read_local(
            &file.map_or_else(|| path.to_owned(), |f| path.with_file_name(f)),
            limit,
            cancel,
        )
    }
}

fn read_pins(root: &Path) -> Result<BTreeMap<String, String>, String> {
    if root.is_symlink() {
        return Err("Invalid module profile directory".into());
    }
    let path = root.join("catalogs.json");
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(_) => return Err("Cannot inspect catalog pins".into()),
        _ => {}
    }
    let pins: BTreeMap<String, String> =
        serde_json::from_slice(&read_local(&path, MAX_INDEX, &AtomicBool::new(false))?)
            .map_err(|_| "Invalid module catalog settings")?;
    if pins.len() > MAX_SOURCES {
        return Err("Too many module catalogs".into());
    }
    for (source, key) in &pins {
        if location(source)? != *source || hex(verifying_key(key)?.as_bytes()) != *key {
            return Err("Invalid module catalog settings".into());
        }
    }
    Ok(pins)
}

/// Return the user's catalog URLs/paths and public key pins without any network access.
pub fn sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    Ok(read_pins(root)?.into_iter().collect())
}

enum Change {
    Add(String),
    Remove,
    Builtin {
        index: &'static str,
        key: String,
        add_if_missing: bool,
    },
}

fn change_pins(root: &Path, source: &str, change: Change) -> Result<(), String> {
    let source = location(source)?;
    let io_err = |_| "Cannot update module catalog settings".to_owned();
    crate::private_dir(root)?;
    let path = root.join(".catalogs.lock");
    if path.is_symlink() {
        return Err("Invalid module catalog lock".into());
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(io_err)?;
    lock.try_lock().map_err(|_| "Catalog settings are busy")?;
    let _lock = crate::FileLock(lock);
    let mut pins = read_pins(root)?;
    let key = match change {
        Change::Add(key) => Some(key),
        Change::Remove => None,
        Change::Builtin {
            index,
            key,
            add_if_missing,
        } => {
            // Replace the release path in one locked write. Never revive a
            // removed source on update or rotate a publisher key implicitly.
            let mut found = false;
            for (url, stored) in &pins {
                if release_source(url, index) {
                    if *stored != key {
                        return Err("Publisher key differs from the profile pin".into());
                    }
                    found = true;
                }
            }
            if !found && !add_if_missing {
                return Ok(());
            }
            pins.retain(|url, _| !release_source(url, index));
            Some(key)
        }
    };
    if let Some(key) = key {
        if pins.get(&source).is_some_and(|existing| existing != &key) {
            return Err("Remove this source before changing its publisher key".into());
        }
        pins.insert(source, key);
        if pins.len() > MAX_SOURCES {
            return Err("Too many module catalogs".into());
        }
    } else if pins.remove(&source).is_none() {
        return Err("Unknown module catalog".into());
    }
    let json =
        serde_json::to_vec_pretty(&pins).map_err(|_| "Cannot encode module catalog settings")?;
    let mut output = tempfile::NamedTempFile::new_in(root).map_err(io_err)?;
    output
        .write_all(&json)
        .and_then(|_| output.as_file().sync_all())
        .map_err(io_err)?;
    output
        .persist(root.join("catalogs.json"))
        .map_err(|e| io_err(e.error))?;
    Ok(())
}

/// Pin one source. No network request or installation occurs here.
pub fn add_catalog(root: &Path, source: &str, key: &str) -> Result<(), String> {
    change_pins(
        root,
        source,
        Change::Add(hex(verifying_key(key)?.as_bytes())),
    )
}

pub fn remove_catalog(root: &Path, source: &str) -> Result<(), String> {
    change_pins(root, source, Change::Remove)
}

fn pin_orbit(
    root: &Path,
    version: &str,
    key: &str,
    add_if_missing: bool,
) -> Result<String, String> {
    pin_release(root, version, key, add_if_missing, ORBIT_INDEX)
}

fn pin_release(
    root: &Path,
    version: &str,
    key: &str,
    add_if_missing: bool,
    index: &'static str,
) -> Result<String, String> {
    let version = semver::Version::parse(version).map_err(|_| "Invalid JDE version")?;
    let filename = if (version.major, version.minor, version.patch) >= (0, 1, 5) {
        RELEASE_MODULES
            .iter()
            .find(|module| module.original.0 == index)
            .ok_or("Unknown JDE module")?
            .current
            .0
    } else {
        index
    };
    let source = format!("{RELEASES}{version}/{filename}");
    let key = hex(verifying_key(key)?.as_bytes());
    change_pins(
        root,
        &source,
        Change::Builtin {
            index,
            key,
            add_if_missing,
        },
    )?;
    Ok(source)
}

impl crate::Manager {
    /// Read one explicitly pinned local catalog without subscribing the profile
    /// or contacting other sources. Fetch rechecks the pin after user review.
    pub fn pinned_local_catalog(
        &self,
        source: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Vec<Entry>, String> {
        check_cancel(cancel)?;
        let key = hex(verifying_key(key)?.as_bytes());
        if !Path::new(source).is_absolute() || read_pins(&self.root)?.get(source) != Some(&key) {
            return Err("Module source is no longer trusted".into());
        }
        let mut catalog = entries(&self.root, source, &key, cancel)?;
        catalog.retain(|entry| self.store.supports(&entry.manifest));
        Ok(catalog)
    }

    /// Only the explicit Install Voyager action subscribes a profile. Fetch the
    /// signed index alone and return one compatible entry for normal review.
    pub fn orbit_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        check_cancel(cancel)?;
        let source = pin_orbit(&self.root, jde_version, key, true)?;
        entries(&self.root, &source, key, cancel)?
            .into_iter()
            .find(|entry| self.store.supports(&entry.manifest))
            .ok_or_else(|| "Incompatible JDE version".into())
    }

    /// Called only on Browse Catalog and Updates. An unsubscribed profile
    /// keeps exactly its existing sources, including when another window has
    /// removed the catalog since the picker opened.
    pub fn follow_orbit_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        if self.sources()?.iter().any(|(url, _)| orbit_source(url)) {
            pin_orbit(&self.root, jde_version, key, false)?;
        }
        Ok(())
    }

    /// Subscribe only after an explicit Install Apollo action. Package review and
    /// permission approval remain separate from this signed metadata fetch.
    pub fn relay_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        check_cancel(cancel)?;
        let source = pin_release(&self.root, jde_version, key, true, RELAY_INDEX)?;
        entries(&self.root, &source, key, cancel)?
            .into_iter()
            .find(|entry| self.store.supports(&entry.manifest))
            .ok_or_else(|| "Incompatible JDE version".into())
    }

    /// Preserve a removed source and never rotate a publisher key implicitly.
    pub fn follow_relay_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        if self
            .sources()?
            .iter()
            .any(|(url, _)| release_source(url, RELAY_INDEX))
        {
            pin_release(&self.root, jde_version, key, false, RELAY_INDEX)?;
        }
        Ok(())
    }
    /// Subscribe only after an explicit Install Kepler action. Package review and
    /// permission approval remain separate from this signed metadata fetch.
    pub fn strata_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        self.data_release(jde_version, key, cancel, STRATA_INDEX)
    }

    pub fn nexus_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        self.data_release(jde_version, key, cancel, NEXUS_INDEX)
    }

    pub fn pioneer_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        self.data_release(jde_version, key, cancel, PIONEER_INDEX)
    }

    pub fn buran_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        self.data_release(jde_version, key, cancel, BURAN_INDEX)
    }

    pub fn mission_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        self.data_release(jde_version, key, cancel, MISSION_INDEX)
    }

    pub fn horizon_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        self.data_release(jde_version, key, cancel, HORIZON_INDEX)
    }

    pub fn cassini_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
    ) -> Result<Entry, String> {
        self.data_release(jde_version, key, cancel, CASSINI_INDEX)
    }

    fn data_release(
        &self,
        jde_version: &str,
        key: &str,
        cancel: &AtomicBool,
        index: &'static str,
    ) -> Result<Entry, String> {
        check_cancel(cancel)?;
        let source = pin_release(&self.root, jde_version, key, true, index)?;
        entries(&self.root, &source, key, cancel)?
            .into_iter()
            .find(|entry| self.store.supports(&entry.manifest))
            .ok_or_else(|| "Incompatible JDE version".into())
    }

    /// Preserve a removed source and never rotate a publisher key implicitly.
    pub fn follow_strata_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        self.follow_data_release(jde_version, key, STRATA_INDEX)
    }

    pub fn follow_nexus_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        self.follow_data_release(jde_version, key, NEXUS_INDEX)
    }

    pub fn follow_pioneer_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        self.follow_data_release(jde_version, key, PIONEER_INDEX)
    }

    pub fn follow_buran_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        self.follow_data_release(jde_version, key, BURAN_INDEX)
    }

    pub fn follow_mission_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        self.follow_data_release(jde_version, key, MISSION_INDEX)
    }

    pub fn follow_horizon_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        self.follow_data_release(jde_version, key, HORIZON_INDEX)
    }

    pub fn follow_cassini_release(&self, jde_version: &str, key: &str) -> Result<(), String> {
        self.follow_data_release(jde_version, key, CASSINI_INDEX)
    }

    fn follow_data_release(
        &self,
        jde_version: &str,
        key: &str,
        index: &'static str,
    ) -> Result<(), String> {
        if self
            .sources()?
            .iter()
            .any(|(url, _)| release_source(url, index))
        {
            pin_release(&self.root, jde_version, key, false, index)?;
        }
        Ok(())
    }
}

fn entries(
    root: &Path,
    source: &str,
    key: &str,
    cancel: &AtomicBool,
) -> Result<Vec<Entry>, String> {
    let bytes = read_source(source, None, MAX_INDEX, cancel)?;
    parse_entries(root, source, key, &bytes, cancel)
}

fn parse_entries(
    root: &Path,
    source: &str,
    key: &str,
    bytes: &[u8],
    cancel: &AtomicBool,
) -> Result<Vec<Entry>, String> {
    let catalog: Catalog = serde_json::from_slice(bytes).map_err(|_| "Invalid module catalog")?;
    if catalog.entries.len() > MAX_ENTRIES {
        return Err("Too many catalog entries".into());
    }
    let key = verifying_key(key)?;
    let builtin = release_identity(source);
    let mut entries = Vec::new();
    for proof in catalog.entries {
        check_cancel(cancel)?;
        let data = proof.verify(&key)?;
        if let Some((file, module)) = builtin
            && (data.file != file
                || data.manifest.id != module
                || !data
                    .manifest
                    .commands
                    .iter()
                    .any(|command| command.id == "open"))
        {
            return Err("catalog_mismatch".into());
        }
        entries.push(Entry {
            manifest: data.manifest,
            size: data.size,
            public_key: hex(key.as_bytes()),
            source: source.into(),
            root: root.into(),
            proof,
        });
    }
    Ok(entries)
}

/// Return valid sources plus the count of offline or invalid sources. Reject
/// the entire affected source on signature failure. Never mask cancellation.
pub fn list_with_errors(root: &Path, cancel: &AtomicBool) -> Result<(Vec<Entry>, usize), String> {
    check_cancel(cancel)?;
    let mut all = Vec::new();
    let mut failed = 0;
    for (source, key) in sources(root)? {
        match entries(root, &source, &key, cancel) {
            Ok(entries) => all.extend(entries),
            Err(_) => failed += 1,
        }
        check_cancel(cancel)?;
    }
    Ok((all, failed))
}

pub fn list(root: &Path, cancel: &AtomicBool) -> Result<Vec<Entry>, String> {
    let (entries, failed) = list_with_errors(root, cancel)?;
    if failed != 0 {
        return Err(format!("{failed} module catalog(s) unavailable or invalid"));
    }
    Ok(entries)
}

/// Download only the package the user reviewed, even if the server updates its catalog mid-install.
pub fn fetch(entry: &Entry, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    check_cancel(cancel)?;
    let key = verifying_key(&entry.public_key)?;
    let data = entry.proof.verify(&key)?;
    let still_pinned = || -> Result<(), String> {
        if read_pins(&entry.root)?.get(&entry.source) != Some(&entry.public_key) {
            return Err("Module source is no longer trusted".into());
        }
        Ok(())
    };
    if data.manifest != entry.manifest || data.size != entry.size {
        return Err("Module details no longer match the reviewed catalog entry".into());
    }
    still_pinned()?;
    let bytes = read_source(&entry.source, Some(&data.file), data.size as usize, cancel)?;
    check_cancel(cancel)?;
    if bytes.len() as u64 != data.size || sha256(&bytes) != data.sha256 {
        return Err("Module size or SHA-256 checksum mismatch".into());
    }
    still_pinned()?;
    check_cancel(cancel)?;
    Ok(bytes)
}
