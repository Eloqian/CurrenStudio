//! Origin verification and role-based token authentication for REST and WebSockets (P1-6).

use std::sync::Arc;

use crate::ServerState;
use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, Method, Request, StatusCode, Uri, header},
    middleware::Next,
    response::Response,
};

#[derive(Debug, Clone)]
pub struct ServerSecurityConfig {
    pub control_token: String,
}

impl ServerSecurityConfig {
    pub fn local_random() -> Self {
        let mut buf = [0u8; 24];
        getrandom::getrandom(&mut buf).expect("OS RNG unavailable");
        Self {
            control_token: hex::encode(buf),
        }
    }

    pub fn with_token(token: impl Into<String>) -> Self {
        Self { control_token: token.into() }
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

pub fn authenticate_token_str(token: &str, cfg: &ServerSecurityConfig) -> bool {
    let token = token.trim();
    !token.is_empty() && constant_time_eq(token.as_bytes(), cfg.control_token.as_bytes())
}

pub fn has_query_token(uri: &Uri) -> bool {
    uri.query().is_some_and(|q| {
        q.split('&')
            .any(|pair| pair.starts_with("token=") || pair.starts_with("auth="))
    })
}

fn parse_origin(raw: &str) -> Option<(&'static str, String, Option<u16>)> {
    if raw.contains(['@', '?', '#']) || raw.chars().any(char::is_whitespace) {
        return None;
    }
    let uri: Uri = raw.parse().ok()?;
    if !matches!(uri.path(), "" | "/") || raw.ends_with('/') {
        return None;
    }
    let scheme = match uri.scheme_str()? {
        s if s.eq_ignore_ascii_case("http") => "http",
        s if s.eq_ignore_ascii_case("https") => "https",
        s if s.eq_ignore_ascii_case("tauri") => "tauri",
        _ => return None,
    };
    let auth = uri.authority()?;
    Some((scheme, auth.host().to_ascii_lowercase(), auth.port_u16()))
}

pub fn allowed_origin(
    headers: &HeaderMap,
) -> Result<Option<String>, StatusCode> {
    let Some(origin_val) = headers.get(header::ORIGIN) else {
        return Ok(None);
    };
    let origin = origin_val
        .to_str()
        .map_err(|_| StatusCode::FORBIDDEN)?
        .trim();
    let Some((scheme, orig_host, orig_port)) = parse_origin(origin) else {
        return Err(StatusCode::FORBIDDEN);
    };
    let local_allowed = (scheme == "tauri" && orig_host == "localhost" && orig_port.is_none())
        || (matches!(scheme, "http" | "https")
            && orig_host == "tauri.localhost"
            && orig_port.is_none())
        || (scheme == "http" && matches!(orig_host.as_str(), "127.0.0.1" | "localhost" | "[::1]"));
    if local_allowed {
        return Ok(Some(origin.to_string()));
    }
    Err(StatusCode::FORBIDDEN)
}

pub fn verify_origin(headers: &HeaderMap) -> Result<(), StatusCode> {
    allowed_origin(headers).map(|_| ())
}

pub fn verify_host(headers: &HeaderMap) -> Result<(), StatusCode> {
    let Some(host_val) = headers.get(header::HOST) else {
        return Ok(());
    };
    let host = host_val.to_str().map_err(|_| StatusCode::FORBIDDEN)?.trim();
    let is_loopback =
        if let Some(rest) = host.strip_prefix("[::1]") {
            rest.is_empty()
                || rest
                    .strip_prefix(':')
                    .is_some_and(|p| p.parse::<u16>().is_ok())
        } else {
            let name = host
                .split_once(':')
                .map_or(host, |(n, p)| if p.parse::<u16>().is_ok() { n } else { "" });
            name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
        };
    if is_loopback {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

pub fn authenticate_headers(
    headers: &HeaderMap,
    uri: &Uri,
    cfg: &ServerSecurityConfig,
) -> Result<(), StatusCode> {
    if has_query_token(uri) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let candidate = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .or_else(|| headers.get("X-Uma-Token").and_then(|v| v.to_str().ok()));

    candidate
        .filter(|tok| authenticate_token_str(tok, cfg)).map(|_| ())
        .ok_or(StatusCode::UNAUTHORIZED)
}

pub(crate) async fn authorize(
    axum::Extension(config): axum::Extension<Arc<ServerSecurityConfig>>,
    req: Request<Body>,
    next: Next,
) -> Result<Response, crate::ApiError> {
    authenticate_headers(req.headers(), req.uri(), &config).map_err(|s| crate::ApiError::new(s, "unauthorized", "A valid control token is required"))?;
    Ok(next.run(req).await)
}

pub(crate) async fn cors_origin_host_guard(
    State(state): State<Arc<ServerState>>,
    mut req: Request<Body>,
    next: Next,
) -> Result<Response, crate::ApiError> {
    verify_host(req.headers()).map_err(|s| crate::ApiError::new(s, "host_forbidden", "Expected a loopback host"))?;
    let allowed_orig = allowed_origin(req.headers()).map_err(|s| crate::ApiError::new(s, "origin_forbidden", "Browser origin is not allowed"))?;
    req.extensions_mut().insert(Arc::clone(&state.security));
    let mut resp = if req.method() == Method::OPTIONS {
        let mut r = Response::new(Body::empty());
        *r.status_mut() = StatusCode::NO_CONTENT;
        let hdrs = r.headers_mut();
        hdrs.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, PUT, DELETE, OPTIONS"),
        );
        hdrs.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Authorization, Content-Type, X-Uma-Token"),
        );
        r
    } else {
        next.run(req).await
    };
    if let Some(origin) = allowed_orig
        && let Ok(val) = HeaderValue::from_str(&origin)
    {
        resp.headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
        resp.headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_origins_and_query_tokens() {
        let cfg = ServerSecurityConfig::with_token("ctrl-secret");

        let mut bad_origin = HeaderMap::new();
        bad_origin.insert(header::ORIGIN, "https://evil.example".parse().unwrap());
        assert_eq!(verify_origin(&bad_origin), Err(StatusCode::FORBIDDEN));

        for (origin, expected) in [
            ("http://127.0.0.1.evil.test", Err(StatusCode::FORBIDDEN)),
            ("http://localhost:5173/extra", Err(StatusCode::FORBIDDEN)),
            ("http://[::1]:5173", Ok(())),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(header::ORIGIN, origin.parse().unwrap());
            assert_eq!(verify_origin(&headers), expected, "{origin}");
        }

        let mut tauri_origin = HeaderMap::new();
        tauri_origin.insert(header::ORIGIN, "http://tauri.localhost".parse().unwrap());
        assert_eq!(verify_origin(&tauri_origin), Ok(()));

        let mut auth_hdr = HeaderMap::new();
        auth_hdr.insert(header::AUTHORIZATION, "Bearer ctrl-secret".parse().unwrap());
        let query_uri: Uri = "/api/state?token=ctrl-secret".parse().unwrap();
        assert_eq!(
            authenticate_headers(&auth_hdr, &query_uri, &cfg),
            Err(StatusCode::UNAUTHORIZED)
        );
        let ok_uri: Uri = "/api/state".parse().unwrap();
        assert_eq!(
            authenticate_headers(&auth_hdr, &ok_uri, &cfg),
            Ok(())
        );

        let mut lan_same = HeaderMap::new();
        lan_same.insert(header::HOST, "192.168.1.50:18936".parse().unwrap());
        lan_same.insert(header::ORIGIN, "http://192.168.1.50:18936".parse().unwrap());
        assert_eq!(verify_origin(&lan_same), Err(StatusCode::FORBIDDEN));

        let mut lan_cross = HeaderMap::new();
        lan_cross.insert(header::HOST, "192.168.1.50:18936".parse().unwrap());
        lan_cross.insert(header::ORIGIN, "https://evil.example".parse().unwrap());
        assert_eq!(
            verify_origin(&lan_cross),
            Err(StatusCode::FORBIDDEN)
        );
    }
}
