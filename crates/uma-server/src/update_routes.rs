//! Update check, static announcements, redacted profile sharing, and saved race schedules.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ServerState;

type Error = crate::ApiError;
type Reply = Result<Json<Value>, Error>;

pub(crate) fn router() -> Router<Arc<ServerState>> {
    Router::new()
        .route("/api/update/check", post(check_update))
        .route("/api/notices", get(notices))
        .route("/api/profiles/{name}/share", get(share_profile))
        .route("/api/race-schedules", get(list_schedules))
        .route("/api/race-schedules/{name}", post(save_schedule).delete(delete_schedule))
}

async fn blocking<T: Send + 'static>(
    op: impl FnOnce() -> Result<T, uma_engine::ControlError> + Send + 'static,
) -> Result<T, Error> {
    tokio::task::spawn_blocking(op)
        .await
        .map_err(|e| Error::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e.to_string()))?
        .map_err(Error::from)
}

async fn check_update() -> Reply {
    let result = uma_engine::parity_ops::check_latest_release()
        .await
        .map_err(|e| Error::new(StatusCode::BAD_GATEWAY, "update_check_failed", e))?;
    Ok(Json(json!(result)))
}

async fn notices() -> Reply {
    let items = uma_engine::parity_ops::fetch_notices()
        .await
        .map_err(|e| Error::new(StatusCode::BAD_GATEWAY, "notice_fetch_failed", e))?;
    Ok(Json(json!({ "items": items })))
}

async fn share_profile(State(s): State<Arc<ServerState>>, Path(name): Path<String>) -> Reply {
    blocking(move || {
        let cfg = s.engine.export_profile_for_share(&name)?;
        let mut bundle = BTreeMap::new();
        bundle.insert(name.clone(), cfg);
        Ok(Json(json!({ "name": name, "bundle": bundle })))
    })
    .await
}

async fn list_schedules(State(s): State<Arc<ServerState>>) -> Reply {
    blocking(move || Ok(Json(json!({ "schedules": s.engine.list_race_schedules()? })))).await
}

#[derive(Deserialize)]
struct SaveScheduleRequest {
    target_races_by_turn: BTreeMap<u16, u32>,
}

async fn save_schedule(
    State(s): State<Arc<ServerState>>,
    Path(name): Path<String>,
    Json(body): Json<SaveScheduleRequest>,
) -> Reply {
    blocking(move || {
        let schedules = s.engine.save_race_schedule(&name, body.target_races_by_turn)?;
        Ok(Json(json!({ "saved": name, "schedules": schedules })))
    })
    .await
}

async fn delete_schedule(State(s): State<Arc<ServerState>>, Path(name): Path<String>) -> Reply {
    blocking(move || {
        let schedules = s.engine.delete_race_schedule(&name)?;
        Ok(Json(json!({ "deleted": name, "schedules": schedules })))
    })
    .await
}
