//! Files the program fetches by itself. What arrives is only kept when size and SHA-256 are the expected ones.

use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Response, StatusCode};
use sha2::{Digest, Sha256};

use crate::http_client::client_for;
use crate::parity_ops::notifier::validate_webhook_url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Without any new data.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Enough for 17 KB a second with the installer, the largest file.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// A release file on GitHub is one redirect away.
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Failure {
    #[error("not reachable: {0}")]
    Unreachable(String),
    #[error("not the expected file: {0}")]
    WrongFile(String),
    #[error("not saved: {0}")]
    NotSaved(String),
    #[error("switched off meanwhile")]
    Stopped,
}

impl From<reqwest::Error> for Failure {
    fn from(error: reqwest::Error) -> Self {
        Self::Unreachable(format!("{error:?}"))
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::NotSaved(error.to_string())
    }
}

/// What the file has to be.
pub(crate) struct Expected<'a> {
    pub size: u64,
    pub sha256: &'a str,
}

async fn ask(address: &str) -> Result<Response, Failure> {
    let url = validate_webhook_url(address).map_err(|_| Failure::WrongFile("address is not https".into()))?;
    let client = client_for(&url)
        .https_only(url.scheme() == "https")
        .redirect(Policy::limited(MAX_REDIRECTS))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .build()?;
    Ok(client.get(url).send().await?)
}

/// `progress` hears how much has arrived and ends the download with false.
pub(crate) async fn download(
    address: &str, expected: Expected<'_>, progress: impl Fn(u64) -> bool,
) -> Result<Vec<u8>, Failure> {
    let mut response = ask(address).await?.error_for_status()?;
    let wrong_size = || Failure::WrongFile(format!("size is not {}", expected.size));
    if response.content_length().is_some_and(|length| length != expected.size) {
        return Err(wrong_size());
    }
    let mut file = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if (file.len() + chunk.len()) as u64 > expected.size {
            return Err(wrong_size());
        }
        file.extend_from_slice(&chunk);
        if !progress(file.len() as u64) {
            return Err(Failure::Stopped);
        }
    }
    if (file.len() as u64) < expected.size {
        return Err(Failure::Unreachable("the file was cut off".into()));
    }
    let sha256 = hex::encode(Sha256::digest(&file));
    if sha256 != expected.sha256 {
        return Err(Failure::WrongFile(format!("SHA-256 is {sha256}")));
    }
    Ok(file)
}

/// A short file whose contents say themselves whether they are right.
pub(crate) async fn small(address: &str, limit: usize) -> Result<Vec<u8>, Failure> {
    let response = ask(address).await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(Failure::WrongFile("there is no such file".into()));
    }
    let mut response = response.error_for_status()?;
    let mut file = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if file.len() + chunk.len() > limit {
            return Err(Failure::WrongFile(format!("more than {limit} bytes")));
        }
        file.extend_from_slice(&chunk);
    }
    Ok(file)
}

/// Asks the addresses in turn, and those that were not reachable once more after each pause.
pub(crate) async fn first_good<T>(
    addresses: &[String], pauses: &[Duration], mut attempt: impl AsyncFnMut(&str) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let mut addresses: Vec<&String> = addresses.iter().collect();
    let mut last = Failure::Stopped;
    for pause in std::iter::once(Duration::ZERO).chain(pauses.iter().copied()) {
        tokio::time::sleep(pause).await;
        let mut again = Vec::new();
        for address in addresses {
            match attempt(address).await {
                Err(failure @ (Failure::Unreachable(_) | Failure::WrongFile(_))) => {
                    tracing::info!(address, %failure, "not downloaded");
                    // The same address would give the same wrong file.
                    if matches!(failure, Failure::Unreachable(_)) {
                        again.push(address);
                    }
                    last = failure;
                }
                done => return done,
            }
        }
        if again.is_empty() {
            break;
        }
        addresses = again;
    }
    Err(last)
}
