//! Fetches optional static announcements from the repository's `notice.json`.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::update_check::{REPOSITORY, parse_semver};

const MAX_FEED_BYTES: usize = 64 * 1024;
const MAX_NOTICE_ITEMS: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppNotice {
    pub id: String,
    pub title: String,
    pub body: String,
    pub tone: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawNoticeFeed {
    schema_version: u32,
    #[serde(default)]
    items: Vec<RawNoticeItem>,
}

#[derive(Debug, Deserialize)]
struct RawNoticeItem {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    tone: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    min_version: Option<String>,
    #[serde(default)]
    max_version: Option<String>,
}

pub fn notice_feed_urls(repository: &str) -> Vec<String> {
    let trimmed = repository.trim_end_matches('/');
    let Some(rest) = trimmed.strip_prefix("https://github.com/") else {
        return Vec::new();
    };
    let mut parts = rest.split('/');
    let (Some(owner), Some(repo)) = (parts.next(), parts.next()) else {
        return Vec::new();
    };
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return Vec::new();
    }
    vec![
        format!("https://raw.githubusercontent.com/{owner}/{repo}/main/notice.json"),
        format!("https://cdn.jsdelivr.net/gh/{owner}/{repo}@main/notice.json"),
    ]
}

pub fn notice_feed_url(repository: &str) -> Option<String> {
    notice_feed_urls(repository).into_iter().next()
}

/// Only links pointing inside this repository or MirrorChyan may be opened from notices.
pub fn allowed_notice_url(url: &str, repository: &str) -> bool {
    let trimmed = url.trim();
    let repo_prefix = format!("{}/", repository.trim_end_matches('/'));
    trimmed.starts_with(&repo_prefix) || trimmed.starts_with("https://mirrorchyan.com/")
}

fn matches_version(current: [u32; 3], min_v: Option<&str>, max_v: Option<&str>) -> bool {
    if let Some(min_str) = min_v.map(str::trim).filter(|s| !s.is_empty()) {
        match parse_semver(min_str) {
            Some(min) if current >= min => {}
            _ => return false,
        }
    }
    if let Some(max_str) = max_v.map(str::trim).filter(|s| !s.is_empty()) {
        match parse_semver(max_str) {
            Some(max) if current <= max => {}
            _ => return false,
        }
    }
    true
}

pub fn parse_notice_feed(raw: &str, current_version: &str, repository: &str) -> Result<Vec<AppNotice>, String> {
    if raw.len() > MAX_FEED_BYTES {
        return Err("notice feed too large".into());
    }
    let feed: RawNoticeFeed = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if feed.schema_version != 1 {
        return Err(format!("unsupported notice schema {}", feed.schema_version));
    }
    let current = parse_semver(current_version).ok_or_else(|| "invalid current version".to_owned())?;
    let mut out = Vec::new();
    for item in feed.items {
        let id = item.id.trim().to_owned();
        let title = item.title.trim().to_owned();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        if !matches_version(current, item.min_version.as_deref(), item.max_version.as_deref()) {
            continue;
        }
        let tone = if item.tone.trim().eq_ignore_ascii_case("warn") {
            "warn".to_owned()
        } else {
            "info".to_owned()
        };
        let url = item
            .url
            .map(|u| u.trim().to_owned())
            .filter(|u| !u.is_empty() && allowed_notice_url(u, repository));
        let published_at = item
            .published_at
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        out.push(AppNotice {
            id,
            title,
            body: item.body.trim().to_owned(),
            tone,
            url,
            published_at,
        });
        if out.len() >= MAX_NOTICE_ITEMS {
            break;
        }
    }
    Ok(out)
}

async fn fetch_notice_text(feed_url: &str) -> Result<Option<String>, String> {
    let parsed = reqwest::Url::parse(feed_url).map_err(|e| e.to_string())?;
    let client = crate::http_client::client_for(&parsed)
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(parsed)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!("unexpected status {}", response.status()));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if buf.len() + chunk.len() > MAX_FEED_BYTES {
            return Err("notice feed too large".into());
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf).map(Some).map_err(|e| e.to_string())
}

pub async fn fetch_notices() -> Result<Vec<AppNotice>, String> {
    let urls = notice_feed_urls(REPOSITORY);
    if urls.is_empty() {
        return Ok(Vec::new());
    }
    let mut last_err = None;
    for feed_url in urls {
        match fetch_notice_text(&feed_url).await {
            Ok(Some(text)) => match parse_notice_feed(&text, env!("CARGO_PKG_VERSION"), REPOSITORY) {
                Ok(items) => return Ok(items),
                Err(err) => last_err = Some(err),
            },
            Ok(None) => return Ok(Vec::new()),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| "notice feed unavailable".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "https://github.com/owner/repo";

    #[test]
    fn derives_raw_feed_url_and_filters_items_safely() {
        assert_eq!(
            notice_feed_urls(REPO),
            vec![
                "https://raw.githubusercontent.com/owner/repo/main/notice.json",
                "https://cdn.jsdelivr.net/gh/owner/repo@main/notice.json",
            ]
        );
        assert_eq!(
            notice_feed_url(REPO).as_deref(),
            Some("https://raw.githubusercontent.com/owner/repo/main/notice.json")
        );
        assert!(notice_feed_urls("https://example.com/a/b").is_empty());
        assert_eq!(notice_feed_url("https://example.com/a/b"), None);

        let raw = r#"{
            "schema_version": 1,
            "items": [
                {"id":"a","title":"OK","body":"hello","tone":"warn","url":"https://github.com/owner/repo/releases/tag/v0.2.0","min_version":"0.1.0","max_version":"0.1.5"},
                {"id":"b","title":"Mirror","body":"fast","tone":"other","url":"https://mirrorchyan.com/zh/projects"},
                {"id":"c","title":"Evil","body":"x","url":"https://evil.example/phish"},
                {"id":"d","title":"TooNew","body":"x","min_version":"0.2.0"},
                {"id":"e","title":"TooOld","body":"x","max_version":"0.1.0"},
                {"id":"","title":"BlankId","body":"x"}
            ]
        }"#;
        let parsed = parse_notice_feed(raw, "0.1.1", REPO).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].id, "a");
        assert_eq!(parsed[0].tone, "warn");
        assert_eq!(parsed[0].url.as_deref(), Some("https://github.com/owner/repo/releases/tag/v0.2.0"));
        assert_eq!(parsed[1].tone, "info");
        assert_eq!(parsed[1].url.as_deref(), Some("https://mirrorchyan.com/zh/projects"));
        assert_eq!(parsed[2].id, "c");
        assert_eq!(parsed[2].url, None);

        assert!(parse_notice_feed(r#"{"schema_version":1,"items":[]}"#, "0.1.1", REPO).unwrap().is_empty());
        assert!(parse_notice_feed("not json", "0.1.1", REPO).is_err());
        assert!(parse_notice_feed(r#"{"schema_version":2,"items":[]}"#, "0.1.1", REPO).is_err());
    }
}
