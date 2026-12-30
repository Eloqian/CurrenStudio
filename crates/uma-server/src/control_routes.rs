//! Extended configuration, scenario, daily suite, advisor, and diagnostic HTTP handlers.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SettingsBase {
    /// `config_rev` of the settings that were edited.
    pub(crate) rev: Option<u64>,
}

pub(crate) async fn update_config_handler(
    State(state): State<Arc<ServerState>>,
    Query(base): Query<SettingsBase>,
    Json(raw): Json<Value>,
) -> Result<Json<EnginePublicSnapshot>, ApiError> {
    let config = AppConfig::from_value(raw).map_err(|error| ApiError::bad("invalid_config", error))?;
    let writer = Arc::clone(&state);
    tokio::task::spawn_blocking(move || match base.rev {
        Some(rev) => writer.engine.update_config_since(config, rev),
        None => writer.engine.update_config(config),
    })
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

    /// The program window and a browser both start from the same settings.
    #[tokio::test]
    async fn a_save_from_old_settings_cannot_undo_the_other_page() {
        use http_body_util::BodyExt;
        let service = Arc::new(EngineService::new(AppConfig::default()));
        let app = crate::build_router_with_security(service.clone(), Arc::new(crate::ServerSecurityConfig::with_token("ctrl-123")));
        let save = async |config: &AppConfig, rev: u64| {
            let request = Request::post(format!("/api/config?rev={rev}"))
                .header("authorization", "Bearer ctrl-123").header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(config).unwrap())).unwrap();
            let answer = app.clone().oneshot(request).await.unwrap();
            let status = answer.status();
            (status, serde_json::from_slice::<Value>(&answer.into_body().collect().await.unwrap().to_bytes()).unwrap())
        };
        let rev = service.snapshot().config_rev;
        let (mut window, mut browser) = (service.config_snapshot(), service.config_snapshot());
        window.policy.max_runs = 7;
        let (status, answer) = save(&window, rev).await;
        assert_eq!((status, answer["config_rev"].as_u64()), (StatusCode::OK, Some(rev + 1)));
        browser.skill_prefs.min_pt_to_buy = 400;
        let (status, answer) = save(&browser, rev).await;
        assert_eq!((status, &answer["code"]), (StatusCode::CONFLICT, &json!("config_outdated")));
        // Built again on the present settings, both changes stay.
        let mut browser = service.config_snapshot();
        browser.skill_prefs.min_pt_to_buy = 400;
        assert_eq!(save(&browser, rev + 1).await.0, StatusCode::OK);
        let saved = service.config_snapshot();
        assert_eq!((saved.policy.max_runs, saved.skill_prefs.min_pt_to_buy), (7, 400));
    }

    #[tokio::test]
    async fn a_stale_profile_save_cannot_revert_a_notification_edit() {
        let dir = std::env::temp_dir().join(format!("curren-profile-rev-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let service = Arc::new(EngineService::new(AppConfig::default()));
        service.set_config_path(dir.join("settings.json"));
        let app = crate::build_router_with_security(service.clone(), Arc::new(crate::ServerSecurityConfig::with_token("ctrl-123")));
        let stale = service.config_snapshot();
        let rev = service.snapshot().config_rev;
        let mut next = stale.clone();
        next.ops.notifications.pushplus_token = Some("test-only".into());
        service.update_config_since(next.clone(), rev).unwrap();
        let request = |base, config: &AppConfig| Request::post(format!("/api/profiles/default?rev={base}"))
            .header("authorization", "Bearer ctrl-123").header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(config).unwrap())).unwrap();
        assert_eq!(app.clone().oneshot(request(rev, &stale)).await.unwrap().status(), StatusCode::CONFLICT);
        assert_eq!(service.config_snapshot().ops.notifications, next.ops.notifications);
        assert!(service.list_profiles().unwrap().is_empty());
        assert_eq!(app.clone().oneshot(request(rev + 1, &next)).await.unwrap().status(), StatusCode::OK);
        assert_eq!(service.load_profile("default").unwrap().ops.notifications, next.ops.notifications);
        // No channel remains even if a regression lets the stale test through.
        service.update_config(stale).unwrap();
        let probe = Request::post(format!("/api/control/notify/test?rev={rev}"))
            .header("authorization", "Bearer ctrl-123").body(Body::empty()).unwrap();
        assert_eq!(app.oneshot(probe).await.unwrap().status(), StatusCode::CONFLICT);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
