//! Axum control-plane REST & WebSocket server exposing auth-guarded state, mutations, and frame streams.

pub mod auth;
mod error;
pub use error::ApiError;
mod control_routes;
mod listeners;
mod parity_routes;
mod update_routes;
pub mod ws;

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::middleware;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use uma_engine::{EnginePublicSnapshot, EngineService, MuMuInstanceInfo, SessionRunStatus};

pub use auth::ServerSecurityConfig;
pub use listeners::{
    serve, serve_loopback, serve_with_security, validate_listener_addr,
};

#[derive(Clone)]
pub struct ServerState {
    pub engine: Arc<EngineService>,
    pub security: Arc<ServerSecurityConfig>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub ok: bool,
    pub service: &'static str,
    pub version: &'static str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunControlRequest {
    pub action: String,
}

#[derive(Debug, Deserialize)]
pub struct DeviceControlRequest {
    pub action: String,
    #[serde(default)]
    pub instance_index: Option<i32>,
}

pub fn build_router(engine: Arc<EngineService>) -> Router {
    let security = Arc::new(ServerSecurityConfig::local_random());
    build_router_with_security(engine, security)
}

pub fn build_router_with_security(
    engine: Arc<EngineService>,
    security: Arc<ServerSecurityConfig>,
) -> Router {
    let state = Arc::new(ServerState {
        engine,
        security,
    });
    Router::new()
        .merge(parity_routes::router())
        .route("/api/state", get(state_handler))
        .route(
            "/api/config",
            get(control_routes::get_config_handler)
                .post(control_routes::update_config_handler),
        )
        .route("/api/instances", get(instances_handler))
        .route("/api/diagnostics/export", get(control_routes::export_diagnostics_handler))
        .route("/api/control/daily", post(control_routes::daily_control_handler))
        .route("/api/control/follow", post(control_routes::follow_control_handler))
        .route("/api/control/run", post(set_run_handler))
        .route("/api/control/device", post(device_control_handler))
        .route_layer(middleware::from_fn(auth::authorize))
        // Health is public. WebSockets authenticate on the first frame.
        .route("/api/health", get(health))
        .route("/ws/control", get(ws::ws_control_handler))
        .route("/ws/frames", get(ws::ws_frames_handler))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            auth::cors_origin_host_guard,
        ))
        .layer(middleware::from_fn(error::normalize_errors))
        .with_state(state)
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        service: "curren-studio",
        version: env!("CARGO_PKG_VERSION"),
    })
}

async fn state_handler(
    State(state): State<Arc<ServerState>>,
) -> Json<EnginePublicSnapshot> {
    Json(state.engine.snapshot())
}

async fn instances_handler(
    State(state): State<Arc<ServerState>>,
) -> Result<Json<Vec<MuMuInstanceInfo>>, ApiError> {
    let engine = Arc::clone(&state.engine);
    let instances = tokio::task::spawn_blocking(move || engine.list_instances())
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e.to_string()))?
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "device_unavailable", e))?;
    Ok(Json(instances))
}

pub(crate) fn admission_error(error: String, fallback: StatusCode) -> ApiError {
    match error.as_str() {
        uma_engine::DEVICE_TRANSITION_BUSY | uma_engine::CONNECT_WHILE_RUNNING =>
            ApiError::new(StatusCode::CONFLICT, "device_busy", error),
        _ if error.starts_with(uma_engine::TEXT_RECOGNITION_MISSING) =>
            ApiError::new(StatusCode::CONFLICT, uma_engine::TEXT_RECOGNITION_MISSING, error),
        _ if error.starts_with(uma_engine::UAF_MODEL_MISSING) =>
            ApiError::new(StatusCode::CONFLICT, uma_engine::UAF_MODEL_MISSING, error),
        _ if error.starts_with(uma_engine::RACE_SCHEDULE_INVALID) =>
            ApiError::new(StatusCode::CONFLICT, uma_engine::RACE_SCHEDULE_INVALID, error),
        "consumable receipt pending" | "daily receipt pending" =>
            ApiError::new(StatusCode::CONFLICT, "consumable_receipt_pending", error),
        _ if fallback == StatusCode::BAD_GATEWAY => ApiError::new(fallback, "device_unavailable", error),
        _ => ApiError::new(StatusCode::CONFLICT, "session_conflict", error),
    }
}

async fn set_run_handler(
    State(state): State<Arc<ServerState>>,
    Json(req): Json<RunControlRequest>,
) -> Result<Json<EnginePublicSnapshot>, ApiError> {
    let next = match req.action.as_str() {
        "start" => SessionRunStatus::Running,
        "pause" => SessionRunStatus::paused("User paused"),
        "stop" => SessionRunStatus::Idle,
        other => {
            return Err(ApiError::bad(
                "invalid_request",
                format!("unknown run action: {other}"),
            ));
        }
    };
    state.engine.try_set_run_status(next).map_err(|e| admission_error(e, StatusCode::BAD_REQUEST))?;
    Ok(Json(state.engine.snapshot()))
}

async fn device_control_handler(
    State(state): State<Arc<ServerState>>,
    Json(req): Json<DeviceControlRequest>,
) -> Result<Json<EnginePublicSnapshot>, ApiError> {
    let engine = Arc::clone(&state.engine);
    let snap = tokio::task::spawn_blocking(move || match req.action.as_str() {
        "connect" => engine
            .connect_configured_capture(req.instance_index)
            .map(|_| engine.snapshot())
            .map_err(|e| admission_error(e, StatusCode::BAD_GATEWAY)),
        "disconnect" => {
            engine.try_disconnect_capture().map_err(|e| ApiError::new(StatusCode::CONFLICT, "device_busy", e))?;
            Ok(engine.snapshot())
        }
        other => Err(ApiError::bad(
            "invalid_request",
            format!("unknown device action: {other}"),
        )),
    })
    .await
    .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e.to_string()))??;
    Ok(Json(snap))
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        http::{Request, StatusCode, header},
    };
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    use uma_core::AppConfig;

    use super::*;

    #[tokio::test]
    async fn connect_conflicts_before_backend_selection_while_running() {
        let engine = Arc::new(EngineService::new(AppConfig::default()));
        engine.try_set_run_status(SessionRunStatus::Running).unwrap();
        let original = engine.snapshot();
        let sec = Arc::new(ServerSecurityConfig::with_token("control"));
        let app = build_router_with_security(engine.clone(), sec);
        let request = Request::builder()
            .method("POST")
            .uri("/api/control/device")
            .header(header::AUTHORIZATION, "Bearer control")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"action":"connect","instance_index":7}"#))
            .unwrap();
        assert_eq!(app.oneshot(request).await.unwrap().status(), StatusCode::CONFLICT);
        let after = engine.snapshot();
        assert_eq!(after.target_instance_index, original.target_instance_index);
        assert_eq!(after.run_status, original.run_status);
    }

    #[tokio::test]
    async fn a_start_without_the_chosen_network_names_the_reason() {
        let engine = Arc::new(EngineService::new(AppConfig::default()));
        engine.attach_uaf_solver(None);
        let app = build_router_with_security(engine.clone(), Arc::new(ServerSecurityConfig::with_token("control")));
        let request = Request::builder().method("POST").uri("/api/control/run")
            .header(header::AUTHORIZATION, "Bearer control")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"action":"start"}"#)).unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.contains(r#""uaf_solver_model_unattached""#) && body.contains(": uaf_model_unattached"), "{body}");
        assert_eq!(engine.snapshot().run_status, SessionRunStatus::Idle);
    }

    #[test]
    fn a_refused_start_names_what_the_player_can_settle() {
        for (error, code) in [
            ("race_schedule_invalid: 缺少赛事数据，无法按日期安排比赛", "race_schedule_invalid"),
            ("consumable receipt pending", "consumable_receipt_pending"),
            ("daily receipt pending", "consumable_receipt_pending"),
            ("stop the active session before switching modes", "session_conflict"),
        ] {
            let refused = admission_error(error.into(), StatusCode::BAD_REQUEST);
            assert_eq!(refused.code, code);
            assert_eq!(axum::response::IntoResponse::into_response(refused).status(), StatusCode::CONFLICT);
        }
    }

    #[tokio::test]
    async fn incomplete_config_never_changes_the_active_device() {
        let engine = Arc::new(EngineService::new(AppConfig::default()));
        let before = engine.config_snapshot().device.instance_index;
        let mut raw = serde_json::to_value(engine.config_snapshot()).unwrap();
        raw["device"]["instance_index"] = serde_json::json!(7);
        raw["skill_prefs"].as_object_mut().unwrap().remove("surface");
        let app = build_router_with_security(engine.clone(), Arc::new(ServerSecurityConfig::with_token("control")));
        let request = Request::builder().method("POST").uri("/api/config")
            .header(header::AUTHORIZATION, "Bearer control")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&raw).unwrap())).unwrap();
        assert_eq!(app.oneshot(request).await.unwrap().status(), StatusCode::BAD_REQUEST);
        assert_eq!(engine.config_snapshot().device.instance_index, before);
    }

    #[tokio::test]
    async fn health_and_authenticated_state_endpoints_return_valid_json() {
        let engine = Arc::new(EngineService::new(AppConfig::default()));
        let sec = Arc::new(ServerSecurityConfig::with_token("ctrl-123"));
        let app = build_router_with_security(engine, sec);

        let health_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health_res.status(), StatusCode::OK);
        let h_body = health_res.into_body().collect().await.unwrap().to_bytes();
        let h_json: serde_json::Value = serde_json::from_slice(&h_body).unwrap();
        assert_eq!(h_json["ok"], true);

        let state_res = app
            .oneshot(
                Request::builder()
                    .uri("/api/state")
                    .header(header::AUTHORIZATION, "Bearer ctrl-123")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(state_res.status(), StatusCode::OK);
        let s_body = state_res.into_body().collect().await.unwrap().to_bytes();
        let s_json: serde_json::Value = serde_json::from_slice(&s_body).unwrap();
        assert_eq!(s_json["run_status"]["state"], "idle");
        assert_eq!(s_json["source_epoch"], 1);
    }
}
