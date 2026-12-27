//! Extended configuration, scenario, daily suite, advisor, and diagnostic HTTP handlers.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use uma_core::{AppConfig, DailyTaskConfig};
use uma_engine::EnginePublicSnapshot;

use crate::{ApiError, ServerState};

#[derive(Debug, Deserialize)]
pub struct DailyControlRequest {
    pub action: String,
    #[serde(default)]
    pub config: Option<DailyTaskConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FollowControlRequest {
    enabled: bool,
}

pub(crate) async fn follow_control_handler(
    State(state): State<Arc<ServerState>>,
    Json(req): Json<FollowControlRequest>,
) -> Result<Json<EnginePublicSnapshot>, ApiError> {
    state.engine.set_follow_enabled(req.enabled)?;
    Ok(Json(state.engine.snapshot()))
}

pub(crate) async fn get_config_handler(
    State(state): State<Arc<ServerState>>,
) -> Json<AppConfig> {
    Json(state.engine.config_snapshot())
}

pub(crate) async fn update_config_handler(
    State(state): State<Arc<ServerState>>,
    Json(raw): Json<Value>,
) -> Result<Json<EnginePublicSnapshot>, ApiError> {
    let config = AppConfig::from_value(raw).map_err(|error| ApiError::bad("invalid_config", error))?;
    let writer = Arc::clone(&state);
    tokio::task::spawn_blocking(move || writer.engine.update_config(config))
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e.to_string()))?
        .map_err(ApiError::from)?;
    Ok(Json(state.engine.snapshot()))
}

pub(crate) async fn resolve_transaction(
    State(state): State<Arc<ServerState>>,
    Json(raw): Json<Value>,
) -> Result<Json<EnginePublicSnapshot>, ApiError> {
    use uma_engine::executor::ReviewError;
    let review = serde_json::from_value(raw).map_err(|e| ApiError::bad("invalid_transaction_review", e.to_string()))?;
    state.engine.resolve_pending_transaction(&review).map_err(|err| {
        let (status, code) = match err {
            ReviewError::Invalid => (StatusCode::BAD_REQUEST, "invalid_transaction_review"),
            ReviewError::Conflict(_) => (StatusCode::CONFLICT, "transaction_conflict"),
            ReviewError::Journal(_) | ReviewError::Checkpoint(_) => (StatusCode::INTERNAL_SERVER_ERROR, "storage_error"),
        };
        ApiError::new(status, code, err.to_string())
    })?;
    Ok(Json(state.engine.snapshot()))
}

pub(crate) async fn daily_control_handler(
    State(state): State<Arc<ServerState>>,
    Json(req): Json<DailyControlRequest>,
) -> Result<Json<EnginePublicSnapshot>, ApiError> {
    match req.action.as_str() {
        "start" => state
            .engine
            .start_daily_suite(req.config)
            .map_err(|e| crate::admission_error(e, StatusCode::BAD_REQUEST))?,
        "start_then_career" => state.engine.start_daily_then_career(req.config)
            .map_err(|e| crate::admission_error(e, StatusCode::BAD_REQUEST))?,
        "stop" => state.engine.stop_daily_suite(),
        other => {
            return Err(ApiError::bad(
                "invalid_request",
                format!("unknown daily action: {other}"),
            ));
        }
    }
    Ok(Json(state.engine.snapshot()))
}

pub(crate) async fn export_diagnostics_handler(
    State(state): State<Arc<ServerState>>,
) -> Result<Json<Value>, StatusCode> {
    let engine = Arc::clone(&state.engine);
    let doc = tokio::task::spawn_blocking(move || engine.export_diagnostics())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(doc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use serde_json::json;
    use tower::ServiceExt;
    use uma_engine::EngineService;

    #[tokio::test]
    async fn complete_config_updates_are_atomic_and_preserve_explicit_null() {
        let service = Arc::new(EngineService::new(AppConfig::default()));
        let security = Arc::new(crate::ServerSecurityConfig::with_token("ctrl-123"));
        let app = crate::build_router_with_security(service.clone(), security);
        let save = |raw: &Value| app.clone().oneshot(
            Request::post("/api/config")
                .header("authorization", "Bearer ctrl-123")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(raw).unwrap()))
                .unwrap()
        );
        let mut raw = json!(AppConfig::default());
        raw["skill_prefs"]["pre_race_min_sp"] = json!(150);
        assert_eq!(save(&raw).await.unwrap().status(), StatusCode::OK);
        let mut bad = raw.clone();
        bad["device"].as_object_mut().unwrap().remove("instance_player_name");
        assert_eq!(save(&bad).await.unwrap().status(), StatusCode::BAD_REQUEST);
        raw["skill_prefs"]["pre_race_min_sp"] = Value::Null;
        assert_eq!(save(&raw).await.unwrap().status(), StatusCode::OK);
        assert_eq!(service.config_snapshot().skill_prefs.pre_race_min_sp, None);
    }
}
