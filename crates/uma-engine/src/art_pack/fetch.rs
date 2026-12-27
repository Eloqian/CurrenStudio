//! The download itself. What arrives is only kept when size and SHA-256 are the expected ones.

use std::time::Duration;

use reqwest::redirect::Policy;
use sha2::{Digest, Sha256};

use super::{ArtPackSource, Failure};
use crate::http_client::client_for;
use crate::parity_ops::notifier::validate_webhook_url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Without any new data.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Enough for 6 KB a second.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// A release file on GitHub is one redirect away.
const MAX_REDIRECTS: usize = 5;

/// `progress` hears how much has arrived and ends the download with false.
pub(super) async fn download(
    address: &str, source: &ArtPackSource, progress: impl Fn(u64) -> bool,
) -> Result<Vec<u8>, Failure> {
    let url = validate_webhook_url(address).map_err(|_| Failure::WrongFile("address is not https".into()))?;
    let client = client_for(&url)
        .https_only(url.scheme() == "https")
        .redirect(Policy::limited(MAX_REDIRECTS))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .build()?;
    let mut response = client.get(url).send().await?.error_for_status()?;
    let wrong_size = || Failure::WrongFile(format!("size is not {}", source.size));
    if response.content_length().is_some_and(|length| length != source.size) {
        return Err(wrong_size());
    }
    let mut pack = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if (pack.len() + chunk.len()) as u64 > source.size {
            return Err(wrong_size());
        }
        pack.extend_from_slice(&chunk);
        if !progress(pack.len() as u64) {
            return Err(Failure::Stopped);
        }
    }
    if (pack.len() as u64) < source.size {
        return Err(Failure::Unreachable("the pack was cut off".into()));
    }
    let sha256 = hex::encode(Sha256::digest(&pack));
    if sha256 != source.sha256 {
        return Err(Failure::WrongFile(format!("SHA-256 is {sha256}")));
    }
    Ok(pack)
}
