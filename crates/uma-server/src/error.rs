use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub detail: String,
    #[serde(skip)]
    status: StatusCode,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, detail: impl Into<String>) -> Self {
        Self { code, detail: detail.into(), status }
    }

    pub fn bad(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, detail)
    }
}

impl From<uma_engine::ControlError> for ApiError {
    fn from(error: uma_engine::ControlError) -> Self {
        use uma_engine::ControlError::*;
        match error {
            InvalidConfig(detail) => Self::bad("invalid_config", detail),
            ConfigOutdated => Self::new(StatusCode::CONFLICT, "config_outdated", error.to_string()),
            Notification(detail) => Self::new(StatusCode::BAD_GATEWAY, "notification_failed", detail),
            InvalidProfile(detail) => Self::bad("invalid_profile", detail),
            ProfileNotFound => Self::new(StatusCode::NOT_FOUND, "not_found", error.to_string()),
            Storage(_) => Self::new(StatusCode::INTERNAL_SERVER_ERROR, "storage_error", "Could not access local storage"),
            CatalogUnavailable => Self::new(StatusCode::SERVICE_UNAVAILABLE, "catalog_unavailable", error.to_string()),
            SessionConflict => Self::new(StatusCode::CONFLICT, "session_conflict", error.to_string()),
            DeviceUnavailable => Self::new(StatusCode::BAD_GATEWAY, "device_unavailable", error.to_string()),
            DeviceBusy => Self::new(StatusCode::CONFLICT, "device_busy", error.to_string()),
            Update(code) => Self::new(StatusCode::CONFLICT, code, code),
            InvalidRequest(detail) => Self::bad("invalid_request", detail),
            Internal(detail) => Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", detail),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self)).into_response()
    }
}

/// Normalize Axum rejections (extractors, unknown routes and methods) after routing.
/// Preserve CORS, Allow and other response headers set by the original handler.
pub(crate) async fn normalize_errors(req: Request, next: Next) -> Response {
    let config = req.method() == Method::POST && req.uri().path() == "/api/config";
    let response = next.run(req).await;
    let status = response.status();
    if !(status.is_client_error() || status.is_server_error()) ||
        response.headers().get(header::CONTENT_TYPE).is_some_and(|v| v == "application/json") {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let code = match status {
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed",
        StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "unsupported_media_type",
        _ if status.is_server_error() => "internal_error",
        _ if config => "invalid_config",
        _ => "invalid_request",
    };
    if status == StatusCode::UNPROCESSABLE_ENTITY {
        parts.status = StatusCode::BAD_REQUEST;
    }
    let bytes = to_bytes(body, 65536).await.unwrap_or_default();
    let detail = std::str::from_utf8(&bytes).unwrap_or("").trim();
    let detail = if detail.is_empty() { status.canonical_reason().unwrap_or("Request failed") } else { detail };
    let body = ApiError::new(parts.status, code, detail).into_response().into_body();
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    Response::from_parts(parts, Body::new(body))
}
