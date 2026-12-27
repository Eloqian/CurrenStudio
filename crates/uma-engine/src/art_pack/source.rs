//! Where the picture pack comes from. A new pack changes nothing but the constants of this file.
//! `tools/build_art_pack.py` builds the pack and writes its version, size and SHA-256 beside it.

use std::time::Duration;

/// The https address of the pack, then the same file somewhere else for players who cannot reach GitHub.
/// Without an address nothing is downloaded.
const ADDRESSES: &[&str] = &["https://github.com/Eloqian/CurrenStudio/releases/download/art-1/CurrenStudio-art-1.zip"];

const VERSION: u32 = 1;
const SIZE: u64 = 10_569_291;
const SHA256: &str = "d60e9e4b5488ea1dbbd9fb88ec02376a014d0a738c0a8ffbe84c6ef81224f0f3";

/// One pack, the same bytes at every address.
#[derive(Debug, Clone)]
pub struct ArtPackSource {
    pub version: u32,
    pub size: u64,
    pub sha256: String,
    pub addresses: Vec<String>,
    /// Pauses before the addresses are asked again.
    pub retry_waits: Vec<Duration>,
}

impl ArtPackSource {
    /// The pack this version of the program wants. Nothing outside the program can change it.
    pub fn published() -> Self {
        Self {
            version: VERSION,
            size: SIZE,
            sha256: SHA256.into(),
            addresses: ADDRESSES.iter().map(|&address| address.into()).collect(),
            retry_waits: vec![Duration::from_secs(5), Duration::from_secs(60)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_published_pack_is_pinned_and_only_asked_over_https() {
        let source = ArtPackSource::published();
        assert!(source.addresses.iter().all(|address| address.starts_with("https://")), "{:?}", source.addresses);
        assert!(source.version > 0 && source.size > 0);
        assert!(source.sha256.len() == 64 && source.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }
}
