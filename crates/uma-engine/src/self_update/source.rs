//! Where new versions come from, and whose signature they need.

use std::time::Duration;

/// Folders with one subfolder `v<version>` per release. Another place with the same files can be added:
/// the signature decides, not the address.
const ADDRESSES: &[&str] = &[concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/download")];

/// Ed25519. The private half never leaves the computer of the maker, see `tools/sign_release.py`.
const KEY: &str = "aeca625239fce49cff8c0d9e41cf9905b5e8a00780a8070e44b3503801acf7ab";

#[derive(Debug, Clone)]
pub struct UpdateSource {
    pub key: String,
    pub addresses: Vec<String>,
    /// The version of this program.
    pub current: String,
    /// Pauses before the addresses are asked again.
    pub retry_waits: Vec<Duration>,
}

impl UpdateSource {
    /// Nothing outside the program can change it.
    pub fn published() -> Self {
        Self {
            key: KEY.into(),
            addresses: ADDRESSES.iter().map(|&address| address.into()).collect(),
            current: env!("CARGO_PKG_VERSION").into(),
            retry_waits: vec![Duration::from_secs(5), Duration::from_secs(60)],
        }
    }
}
