//! Checks `{REPOSITORY}/releases/latest` redirect without consuming GitHub API quota.

use std::time::Duration;

use serde::Serialize;

pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateCheckResult {
    pub current: String,
    pub newer: Option<String>,
    pub release_url: String,
}

/// Parses `v1.2.3` or `1.2.3` into `[major, minor, patch]`.
pub(crate) fn parse_semver(text: &str) -> Option<[u32; 3]> {
    let mut parts = text
        .strip_prefix('v')
        .unwrap_or(text)
        .split('.')
        .map(|part| part.parse::<u32>().ok());
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(parsed)
}

/// `{repository}/releases/latest` redirects to `/releases/tag/vX.Y.Z`, or to `/releases` when none exists.
pub fn read_redirect(location: &str, repository: &str, current: &str) -> Result<Option<String>, &'static str> {
    let base = repository.trim_end_matches('/');
    let Some(rest) = location.strip_prefix(base).and_then(|s| s.strip_prefix("/releases")) else {
        return Err("unexpected_redirect_host");
    };
    if rest.is_empty() {
        return Ok(None);
    }
    let Some(tag) = rest.strip_prefix("/tag/") else {
        return Err("unexpected_redirect_path");
    };
    let (Some(latest), Some(own)) = (parse_semver(tag), parse_semver(current)) else {
        return Err("non_version_release_tag");
    };
    Ok((latest > own).then(|| tag.trim_start_matches('v').to_owned()))
}

pub async fn check_latest_release() -> Result<UpdateCheckResult, String> {
    let base = REPOSITORY.trim_end_matches('/');
    let latest_url = format!("{base}/releases/latest");
    let parsed = reqwest::Url::parse(&latest_url).map_err(|e| e.to_string())?;
    let client = crate::http_client::client_for(&parsed)
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(parsed)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_redirection() {
        return Err(format!("unexpected status {status}"));
    }
    let location = response
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let current = env!("CARGO_PKG_VERSION").to_owned();
    let newer = read_redirect(location, base, &current).map_err(str::to_owned)?;
    let release_url = match &newer {
        Some(ver) => format!("{base}/releases/tag/v{ver}"),
        None => latest_url,
    };
    Ok(UpdateCheckResult {
        current,
        newer,
        release_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "https://github.com/owner/repo";

    #[test]
    fn redirect_compares_semver_and_rejects_unexpected_targets() {
        let check = |path: &str, own: &str| read_redirect(&format!("{REPO}{path}"), REPO, own);
        assert_eq!(check("/releases/tag/v0.2.0", "0.1.1"), Ok(Some("0.2.0".into())));
        assert_eq!(check("/releases/tag/v0.1.10", "0.1.9"), Ok(Some("0.1.10".into())));
        assert_eq!(check("/releases/tag/v0.1.1", "0.1.1"), Ok(None));
        assert_eq!(check("/releases/tag/v0.1.0", "0.1.1"), Ok(None));
        assert_eq!(check("/releases", "0.1.1"), Ok(None));

        for bad in [
            "https://github.com/login",
            "https://example.com/owner/repo/releases/tag/v9.0.0",
            &format!("{REPO}/releases/tag/art-1"),
            &format!("{REPO}/releases/tag/ai-r9"),
            &format!("{REPO}/releases/tag/nightly"),
            &format!("{REPO}/releases/tag/v1.0.0-beta"),
            &format!("{REPO}/releases/tag/v1.0"),
            &format!("{REPO}/releases/tag/v1.0.0.0"),
            "",
        ] {
            assert!(read_redirect(bad, REPO, "0.1.1").is_err(), "{bad}");
        }
    }
}
