//! Embedded local HTTP web shell, shared Tauri asset bridge, and one-time `#launch=` bootstrap gate.

#[path = "browser_app.rs"]
mod browser_app;
#[cfg(test)]
#[path = "web_shell_tests.rs"]
mod tests;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::{App, Assets, Wry};
use uma_server::{ServerSecurityConfig, auth::{authenticate_headers, has_query_token, verify_host, verify_origin}};

pub use browser_app::{
    find_chromium_app_browser, spawn_browser_app_window,
    wait_browser_or_ctrl_c,
};

const BOOTSTRAP_TTL: Duration = Duration::from_secs(60);
const MAX_PENDING_CODES: usize = 16;

struct SharedAssets(Arc<dyn Assets<Wry>>);

impl Assets<Wry> for SharedAssets {
    fn setup(&self, app: &App<Wry>) {
        self.0.setup(app);
    }

    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        self.0.get(key)
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        self.0.iter()
    }

    fn csp_hashes(&self, html_path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        self.0.csp_hashes(html_path)
    }
}

struct EmptyAssets;

impl Assets<Wry> for EmptyAssets {
    fn get(&self, _key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        None
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(std::iter::empty())
    }

    fn csp_hashes(&self, _html_path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

/// Extracts `ctx`'s embedded assets into a shared `Arc` while keeping Tauri's own asset resolver intact.
pub fn share_context_assets(ctx: &mut tauri::Context<Wry>) -> Arc<dyn Assets<Wry>> {
    let original = ctx.set_assets(Box::new(EmptyAssets));
    let shared: Arc<dyn Assets<Wry>> = Arc::from(original);
    ctx.set_assets(Box::new(SharedAssets(Arc::clone(&shared))));
    shared
}

/// Single-use, short-lived launch-code gate for exchanging `#launch=<code>` into bootstrap JSON.
pub struct WebBootstrapGate {
    bootstrap: Box<dyn Fn() -> serde_json::Value + Send + Sync>,
    codes: Mutex<HashMap<String, Instant>>,
}

impl WebBootstrapGate {
    pub fn new<T: Serialize>(bootstrap: impl Fn() -> T + Send + Sync + 'static) -> Self {
        Self {
            bootstrap: Box::new(move || serde_json::to_value(bootstrap()).expect("serialize bootstrap payload")),
            codes: Mutex::new(HashMap::new()),
        }
    }

    pub fn info(&self) -> serde_json::Value {
        (self.bootstrap)()
    }

    /// Generates a 24-byte cryptographic hex launch code valid for 60 seconds.
    pub fn issue_launch_code(&self) -> String {
        let mut buf = [0u8; 24];
        getrandom::getrandom(&mut buf).expect("OS RNG unavailable");
        let code = hex::encode(buf);
        self.insert_code_with_ttl(code.clone(), BOOTSTRAP_TTL);
        code
    }

    fn insert_code_with_ttl(&self, code: String, ttl: Duration) {
        let now = Instant::now();
        let mut guard = self.codes.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, exp| *exp > now);
        while guard.len() >= MAX_PENDING_CODES {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, exp)| **exp)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            } else {
                break;
            }
        }
        guard.insert(code, now + ttl);
    }

    /// Atomically verifies and consumes a one-time launch code using constant-time byte comparison.
    pub fn exchange(&self, code: &str) -> Option<serde_json::Value> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return None;
        }
        let now = Instant::now();
        let mut guard = self.codes.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, exp| *exp > now);

        let matched_key = guard
            .keys()
            .find(|candidate| constant_time_eq(candidate.as_bytes(), trimmed.as_bytes()))
            .cloned();
        if let Some(key) = matched_key {
            guard.remove(&key);
            drop(guard);
            return Some(self.info());
        }
        None
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Clone)]
struct WebShellState {
    assets: Arc<dyn Assets<Wry>>,
    gate: Arc<WebBootstrapGate>,
    security: Arc<ServerSecurityConfig>,
}

#[derive(Deserialize)]
struct BootstrapExchangeRequest {
    code: String,
}

/// Builds the Axum router serving `POST /_ui/bootstrap` and embedded `frontend/dist` static assets.
pub fn build_web_shell_router(
    assets: Arc<dyn Assets<Wry>>,
    gate: Arc<WebBootstrapGate>,
    security: Arc<ServerSecurityConfig>,
) -> Router {
    let state = WebShellState {
        assets,
        gate,
        security,
    };
    Router::new()
        .route("/api/bootstrap", get(bootstrap_info_handler))
        .route("/_ui/bootstrap", post(bootstrap_exchange_handler))
        .route("/", get(serve_index_handler))
        .route("/{*path}", get(serve_asset_handler))
        .with_state(state)
}

async fn bootstrap_info_handler(State(state): State<WebShellState>, headers: HeaderMap, uri: Uri) -> Response {
    let failure = if verify_host(&headers).is_err() {
        Some((StatusCode::FORBIDDEN, "host_forbidden", "Expected a loopback Host"))
    } else if verify_origin(&headers).is_err() {
        Some((StatusCode::FORBIDDEN, "origin_forbidden", "Invalid bootstrap origin"))
    } else if authenticate_headers(&headers, &uri, &state.security).is_err() {
        Some((StatusCode::UNAUTHORIZED, "unauthorized", "Invalid bootstrap credentials"))
    } else {
        None
    };
    if let Some((status, code, detail)) = failure {
        return (status, Json(serde_json::json!({"code":code, "detail":detail}))).into_response();
    }
    let mut response = Json(state.gate.info()).into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn bootstrap_exchange_handler(
    State(state): State<WebShellState>,
    headers: HeaderMap,
    uri: Uri,
    Json(req): Json<BootstrapExchangeRequest>,
) -> Response {
    if verify_host(&headers).is_err() || verify_origin(&headers).is_err() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if has_query_token(&uri) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(payload) = state.gate.exchange(&req.code) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mut resp = Json(payload).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

async fn serve_index_handler(State(state): State<WebShellState>, headers: HeaderMap) -> Response {
    serve_path_inner(&state, &headers, "index.html")
}

async fn serve_asset_handler(
    State(state): State<WebShellState>,
    headers: HeaderMap,
    AxumPath(raw_path): AxumPath<String>,
) -> Response {
    serve_path_inner(&state, &headers, &raw_path)
}

fn serve_path_inner(state: &WebShellState, headers: &HeaderMap, raw_path: &str) -> Response {
    if verify_host(headers).is_err()
        || verify_origin(headers).is_err()
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let trimmed = raw_path.trim_start_matches('/');
    let norm = if trimmed.is_empty() {
        "index.html"
    } else {
        trimmed
    };

    if norm.contains('\\')
        || norm.contains('\0')
        || norm.to_ascii_lowercase().contains("%2e%2e")
        || norm.split('/').any(|seg| seg == "..")
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if matches!(norm, "api" | "ws" | "_ui")
        || norm.starts_with("api/")
        || norm.starts_with("ws/")
        || norm.starts_with("_ui/")
    {
        return StatusCode::NOT_FOUND.into_response();
    }

    let (resolved_path, bytes) = match state.assets.get(&AssetKey::from(norm)) {
        Some(data) => (norm, data),
        None if !norm.contains('.') => match state.assets.get(&AssetKey::from("index.html")) {
            Some(index_data) => ("index.html", index_data),
            None => return StatusCode::NOT_FOUND.into_response(),
        },
        None => return StatusCode::NOT_FOUND.into_response(),
    };

    let mime = mime_for_path(resolved_path);
    let cache = if resolved_path == "index.html" || resolved_path.ends_with(".html") {
        "no-store"
    } else if resolved_path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    let mut resp = Response::new(Body::from(bytes.into_owned()));
    *resp.status_mut() = StatusCode::OK;
    let hdrs = resp.headers_mut();
    hdrs.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    hdrs.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    resp
}

fn mime_for_path(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("ico") => "image/x-icon",
        Some("json") => "application/json; charset=utf-8",
        Some("woff2") => "font/woff2",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}
