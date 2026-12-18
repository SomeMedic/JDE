//! PKCS#8 signing keys shared by JWT and OAuth 1.0.
use super::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{rand::SystemRandom, signature};

pub(super) fn private_key(key: &str) -> Result<Vec<u8>> {
    let key = key.trim();
    let data = if let Some(data) = key.strip_prefix("-----BEGIN PRIVATE KEY-----") {
        data.strip_suffix("-----END PRIVATE KEY-----")
            .ok_or("Incomplete PKCS#8 PEM")?
    } else {
        key
    };
    STANDARD
        .decode(data.split_ascii_whitespace().collect::<String>())
        .map_err(|_| "Use an unencrypted PKCS#8 private key".into())
}

pub(super) fn rsa(secret: &str, algorithm: &str, message: &[u8]) -> Result<Vec<u8>> {
    let encoding: &dyn signature::RsaEncoding = match algorithm {
        "RS256" | "RSA-SHA256" => &signature::RSA_PKCS1_SHA256,
        "RS384" | "RSA-SHA384" => &signature::RSA_PKCS1_SHA384,
        "RS512" | "RSA-SHA512" => &signature::RSA_PKCS1_SHA512,
        "PS256" => &signature::RSA_PSS_SHA256,
        "PS384" => &signature::RSA_PSS_SHA384,
        "PS512" => &signature::RSA_PSS_SHA512,
        _ => return Err("Unsupported RSA encoding".into()),
    };
    let key = signature::RsaKeyPair::from_pkcs8(&private_key(secret)?)
        .map_err(|_| "Invalid RSA PKCS#8 private key")?;
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(encoding, &SystemRandom::new(), message, &mut signature)
        .map_err(|_| "RSA signing failed")?;
    Ok(signature)
}
