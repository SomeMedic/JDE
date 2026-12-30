//! Native JDE module packages. No extraction paths, scripts, or publisher keys
//! come from the payload. The caller provides a key from outside the package.
//!
//! The first bytes are JDEMOD01, the big-endian u32 JSON length, the SHA-256
//! of the executable, and the original JSON manifest. An Ed25519 signature
//! over that prefix follows, then exactly one executable. The store keeps the
//! signed header to verify contributions without reading every executable.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use jde_module_sdk::{Manifest, PROTOCOL};
use semver::{Version, VersionReq};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};

mod store;

pub use store::{Installed, Store};

#[cfg(test)]
mod tests;

pub const MAX_PACKAGE: usize = 128 * 1024 * 1024;
const MAX_MANIFEST: usize = 256 * 1024;
const MAGIC: &[u8; 8] = b"JDEMOD01";
const PREFIX: usize = MAGIC.len() + 4 + 32;
const SIGNATURE: usize = 64;
const MAX_HEADER: usize = PREFIX + MAX_MANIFEST + SIGNATURE;
const BLOCK: usize = 256 * 1024;

pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(result, "{byte:02x}").expect("writing to a String");
    }
    result
}

pub(crate) fn decode<const N: usize>(key: &str) -> Result<[u8; N], String> {
    let key = key.trim();
    if key.len() != N * 2 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid Ed25519 encoding".into());
    }
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&key[i * 2..i * 2 + 2], 16)
            .map_err(|_| "Invalid Ed25519 encoding")?;
    }
    Ok(bytes)
}

/// Return a random private Ed25519 seed as hex. Store it separately from distributed artifacts.
pub fn generate_key() -> Result<String, String> {
    let mut seed = [0; 32];
    getrandom::fill(&mut seed).map_err(|_| "Cannot obtain signing key randomness")?;
    let result = hex(&seed);
    seed.fill(0);
    Ok(result)
}

pub fn public_key(secret: &str) -> Result<String, String> {
    Ok(hex(SigningKey::from_bytes(&decode(secret)?)
        .verifying_key()
        .as_bytes()))
}

pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Sign a target executable. Target compatibility is checked by the installing host.
pub fn pack(manifest: &Manifest, executable: &[u8], secret: &str) -> Result<Vec<u8>, String> {
    manifest.validate()?;
    let json = serde_json::to_vec(manifest).map_err(|_| "Invalid module manifest")?;
    let header_len = PREFIX + json.len() + SIGNATURE;
    if json.len() > MAX_MANIFEST
        || executable.is_empty()
        || executable.len() > MAX_PACKAGE - header_len
    {
        return Err("Module manifest or executable has invalid size".into());
    }
    let mut bytes = Vec::with_capacity(header_len + executable.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(json.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&Sha256::digest(executable));
    bytes.extend_from_slice(&json);
    let key = SigningKey::from_bytes(&decode(secret)?);
    let signature = key.sign(&bytes);
    bytes.extend_from_slice(&signature.to_bytes());
    bytes.extend_from_slice(executable);
    Ok(bytes)
}

fn header_size(bytes: &[u8]) -> Result<usize, String> {
    if bytes.len() < PREFIX || !bytes.starts_with(MAGIC) || bytes.len() > MAX_PACKAGE {
        return Err("Invalid JDE module package".into());
    }
    let n = u32::from_be_bytes(bytes[8..12].try_into().expect("fixed length")) as usize;
    if n > MAX_MANIFEST || PREFIX + n + SIGNATURE > bytes.len() {
        return Err("Invalid JDE module header size".into());
    }
    Ok(PREFIX + n + SIGNATURE)
}

fn verify_header(header: &[u8], trusted_key: &str) -> Result<Manifest, String> {
    if header_size(header)? != header.len() {
        return Err("Invalid JDE module header".into());
    }
    let (signed, sig) = header.split_at(header.len() - SIGNATURE);
    let signature = Signature::try_from(sig).map_err(|_| "Invalid module signature")?;
    let key =
        VerifyingKey::from_bytes(&decode(trusted_key)?).map_err(|_| "Invalid publisher key")?;
    key.verify_strict(signed, &signature)
        .map_err(|_| "Module signature verification failed")?;
    let manifest: Manifest =
        serde_json::from_slice(&signed[PREFIX..]).map_err(|_| "Invalid module manifest")?;
    manifest.validate()?;
    Ok(manifest)
}

/// Check host requirements for display. Installation and execution always
/// repeat the check against the verified manifest.
pub fn compatible(manifest: &Manifest, jde: &str) -> Result<(), String> {
    if manifest.os != std::env::consts::OS || manifest.arch != std::env::consts::ARCH {
        return Err("Module does not support this platform".into());
    }
    if manifest.protocol != PROTOCOL {
        return Err("Incompatible module protocol".into());
    }
    let host = Version::parse(jde).map_err(|_| "Invalid JDE version")?;
    let req = VersionReq::parse(&manifest.jde).map_err(|_| "Invalid JDE version requirement")?;
    // The SDK's unrestricted default includes JDE beta builds. Other
    // requirements follow semver and must opt into prereleases explicitly.
    if req != VersionReq::STAR && !req.matches(&host) {
        return Err("Incompatible JDE version".into());
    }
    Ok(())
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Module installation cancelled".into());
    }
    Ok(())
}

struct Verified<'a> {
    manifest: Manifest,
    header: &'a [u8],
    executable: &'a [u8],
}

fn verify<'a>(
    bytes: &'a [u8],
    trusted_key: &str,
    jde: &str,
    cancel: &AtomicBool,
) -> Result<Verified<'a>, String> {
    check_cancel(cancel)?;
    let (header, executable) = bytes.split_at(header_size(bytes)?);
    let manifest = verify_header(header, trusted_key)?;
    compatible(&manifest, jde)?;
    let mut digest = Sha256::new();
    for block in executable.chunks(BLOCK) {
        check_cancel(cancel)?;
        digest.update(block);
    }
    if executable.is_empty() || digest.finalize()[..] != header[12..PREFIX] {
        return Err("Module executable checksum mismatch".into());
    }
    Ok(Verified {
        manifest,
        header,
        executable,
    })
}
