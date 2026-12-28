//! `update.json`: the version, size and SHA-256 of an installer, signed by the maker of the program.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

use super::Failure;

/// The text is signed as it stands, so nothing has to be written the same way twice.
#[derive(Deserialize)]
struct Envelope {
    signed: String,
    signature: String,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release {
    version: String,
    pub size: u64,
    pub sha256: String,
}

/// The version is part of what is signed: an old installer cannot be passed off as a new one.
pub(super) fn read(file: &[u8], key: &str, version: &str) -> Result<Release, Failure> {
    let wrong = |what: &str| Failure::WrongFile(format!("{what} of the signed description"));
    let Envelope { signed, signature } = serde_json::from_slice(file).map_err(|_| wrong("form"))?;
    let mut bytes = [0; 32];
    hex::decode_to_slice(key, &mut bytes).map_err(|_| wrong("key"))?;
    let key = VerifyingKey::from_bytes(&bytes).map_err(|_| wrong("key"))?;
    let mut bytes = [0; 64];
    hex::decode_to_slice(signature, &mut bytes).map_err(|_| wrong("signature"))?;
    key.verify_strict(signed.as_bytes(), &Signature::from_bytes(&bytes)).map_err(|_| wrong("signature"))?;
    let release: Release = serde_json::from_str(&signed).map_err(|_| wrong("contents"))?;
    if release.version != version {
        return Err(wrong("version"));
    }
    Ok(release)
}
