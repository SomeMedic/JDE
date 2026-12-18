//! JWS compact serialization (RFC 7515). The selected algorithm is authoritative.
//! Private keys may be supplied as PKCS#8 PEM or base64 DER.
use super::{
    Result,
    keys::{private_key, rsa},
    optional, required,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::{hmac, rand::SystemRandom, signature};
use serde_json::{Value, json};

fn object(raw: &str, name: &str) -> Result<Value> {
    if raw.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| format!("JWT {name} must be a JSON object"))
}

fn sign(auth: &Value, algorithm: &str, message: &[u8]) -> Result<Vec<u8>> {
    let secret = required(auth, "secretKey")?;
    let rng = SystemRandom::new();
    match algorithm {
        "HS256" | "HS384" | "HS512" => {
            if secret.contains("-----BEGIN ") {
                return Err("JWT HMAC requires a shared secret".into());
            }
            let alg = match algorithm {
                "HS256" => hmac::HMAC_SHA256,
                "HS384" => hmac::HMAC_SHA384,
                _ => hmac::HMAC_SHA512,
            };
            let decoded;
            let bytes = if auth["isBase64"] == true {
                decoded = STANDARD
                    .decode(secret)
                    .map_err(|_| "Invalid base64 JWT secret")?;
                &decoded[..]
            } else {
                secret.as_bytes()
            };
            Ok(hmac::sign(&hmac::Key::new(alg, bytes), message)
                .as_ref()
                .to_vec())
        }
        "ES256" | "ES384" => {
            let alg = if algorithm == "ES256" {
                &signature::ECDSA_P256_SHA256_FIXED_SIGNING
            } else {
                &signature::ECDSA_P384_SHA384_FIXED_SIGNING
            };
            let key = signature::EcdsaKeyPair::from_pkcs8(alg, &private_key(secret)?, &rng)
                .map_err(|_| "Invalid EC PKCS#8 key for the selected algorithm")?;
            Ok(key
                .sign(&rng, message)
                .map_err(|_| "EC signing failed")?
                .as_ref()
                .to_vec())
        }
        "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" => {
            rsa(secret, algorithm, message)
        }
        _ => Err("Unsupported JWT algorithm".into()),
    }
}

pub(super) fn token(auth: &Value) -> Result<String> {
    let algorithm = match optional(auth, "algorithm") {
        "" => "HS256",
        alg => alg,
    };
    let mut header = object(optional(auth, "jwtHeader"), "header")?;
    if header.get("alg").is_some_and(|v| v != algorithm)
        || header.get("b64").is_some()
        || header.get("crit").is_some()
    {
        return Err("Remove conflicting or critical JWT header parameters".into());
    }
    header["alg"] = json!(algorithm);
    if header.get("typ").is_none() {
        header["typ"] = json!("JWT");
    }
    let payload = object(optional(auth, "payload"), "payload")?;
    let encode = |v: &Value| URL_SAFE_NO_PAD.encode(v.to_string());
    let message = format!("{}.{}", encode(&header), encode(&payload));
    let signature = sign(auth, algorithm, message.as_bytes())?;
    Ok(format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature)))
}
