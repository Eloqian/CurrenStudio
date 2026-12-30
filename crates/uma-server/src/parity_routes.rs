//! Catalog, profile and operations endpoints share the control plane's bearer roles.
use crate::ServerState;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderName, StatusCode, header},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use uma_core::AppConfig;
use uma_engine::{ArtKind, CatalogKind, CatalogSearchFilter, EnginePublicSnapshot};

type Error = crate::ApiError;
type Reply = Result<Json<Value>, Error>;

pub(crate) fn router() -> Router<Arc<ServerState>> {
    Router::new()
        .merge(crate::update_routes::router())
        .route("/api/catalog/search", get(search))
        .route("/api/catalog/skill-icon/{icon}", get(skill_icon))
        .route("/api/catalog/art/{kind}/{id}", get(catalog_art))
        .route("/api/catalog/art-pack/retry", post(retry_art_pack))
        .route("/api/profiles", get(profiles))
        .route("/api/profiles/export", get(export))
        .route("/api/profiles/import", post(import))
        .route("/api/profiles/{name}", get(load).post(save).delete(delete))
        .route("/api/control/transactions/resolve", post(crate::control_routes::resolve_transaction))
        .route("/api/control/daily/reset", post(reset))
        .route("/api/control/tool", post(standalone))
        .route("/api/club-report", get(audit))
        .route("/api/veterans/candidates", get(candidates))
        .route("/api/control/notify/test", post(notify))
        .route("/api/logs", get(logs))
        .route("/api/logs/clear", post(clear_logs))
}

async fn blocking<T: Send + 'static>(
    op: impl FnOnce() -> Result<T, uma_engine::ControlError> + Send + 'static,
) -> Result<T, Error> {
    tokio::task::spawn_blocking(op).await
        .map_err(|e| Error::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e.to_string()))?
        .map_err(Error::from)
}

#[derive(Deserialize)]
struct Search {
    kind: CatalogKind,
    #[serde(default)]
    q: String,
    #[serde(default)]
    id: Option<u32>,
    #[serde(default)]
    card_type: Option<u32>,
    #[serde(default)]
    rarity: Option<u8>,
    #[serde(default)]
    category: Option<i32>,
    limit: Option<usize>,
}

async fn search(State(s): State<Arc<ServerState>>, Query(q): Query<Search>) -> Reply {
    blocking(move || {
        let items = s.engine.search_catalog_filtered(
            q.kind,
            &q.q,
            CatalogSearchFilter {
                id: q.id,
                card_type: q.card_type,
                rarity: q.rarity,
                category: q.category,
            },
            q.limit.unwrap_or(50),
        )?;
        Ok(Json(json!({"kind":q.kind,"items":items})))
    })
    .await
}

type Picture = Result<([(HeaderName, &'static str); 1], Vec<u8>), Error>;

async fn skill_icon(State(s): State<Arc<ServerState>>, Path(icon): Path<u32>) -> Picture {
    let picture = blocking(move || Ok(s.engine.skill_icon(icon))).await?;
    let picture = picture.ok_or_else(|| Error::new(StatusCode::NOT_FOUND, "skill_icon_missing", icon.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "image/png")], picture))
}

async fn catalog_art(State(s): State<Arc<ServerState>>, Path((kind, id)): Path<(ArtKind, u32)>) -> Picture {
    let picture = blocking(move || Ok(s.engine.catalog_art(kind, id))).await?;
    let picture = picture.ok_or_else(|| Error::new(StatusCode::NOT_FOUND, "catalog_art_missing", id.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "image/webp")], picture))
}

async fn retry_art_pack(State(s): State<Arc<ServerState>>) -> Json<EnginePublicSnapshot> {
    s.engine.fetch_art_pack();
    Json(s.engine.snapshot())
}

async fn profiles(State(s): State<Arc<ServerState>>) -> Reply {
    blocking(move || Ok(Json(json!({"active":s.engine.config_snapshot().ops.active_profile,"profiles":s.engine.list_profiles()?})))).await
}

async fn load(
    State(s): State<Arc<ServerState>>,
    Path(name): Path<String>,
) -> Result<Json<AppConfig>, Error> {
    blocking(move || {
        Ok(Json(s.engine.load_profile(&name)?))
    })
    .await
}

async fn save(
    State(s): State<Arc<ServerState>>,
    Path(name): Path<String>,
    Query(base): Query<crate::control_routes::SettingsBase>,
    Json(raw): Json<Value>,
) -> Reply {
    let config = AppConfig::from_value(raw).map_err(|e| Error::bad("invalid_config", e))?;
    blocking(move || {
        s.engine.save_profile_since(&name, config, base.rev)?;
        Ok(Json(
            json!({"saved":name, "profiles":s.engine.list_profiles()?}),
        ))
    })
    .await
}

async fn delete(State(s): State<Arc<ServerState>>, Path(name): Path<String>) -> Reply {
    blocking(move || {
        s.engine.delete_profile(&name)?;
        Ok(Json(
            json!({"deleted":name, "profiles":s.engine.list_profiles()?}),
        ))
    })
    .await
}

async fn export(State(s): State<Arc<ServerState>>) -> Reply {
    blocking(move || {
        Ok(Json(
            json!({"bundle": s.engine.export_profiles()?}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct Import {
    bundle: Value,
}

async fn import(State(s): State<Arc<ServerState>>, Json(input): Json<Import>) -> Reply {
    blocking(move || {
        let bundle = match input.bundle {
            Value::String(text) => text,
            object @ Value::Object(_) => object.to_string(),
            _ => return Err(uma_engine::ControlError::InvalidProfile("Expected a serialized or JSON profile bundle".into())),
        };
        Ok(Json(json!({"profiles":s.engine.import_profiles(&bundle)?})))
    })
    .await
}

async fn reset(State(s): State<Arc<ServerState>>) -> Result<Json<EnginePublicSnapshot>, Error> {
    s.engine
        .reset_daily_suite()
        .map_err(|e| crate::admission_error(e, StatusCode::BAD_REQUEST))?;
    Ok(Json(s.engine.snapshot()))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum ToolCommand {
    Start { tool: Tool },
    Stop,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tool {
    Story,
    ClubAudit,
}

async fn standalone(
    State(s): State<Arc<ServerState>>,
    Json(raw): Json<Value>,
) -> Result<Json<EnginePublicSnapshot>, Error> {
    let request = serde_json::from_value::<ToolCommand>(raw).map_err(|e| Error::bad("invalid_request", e.to_string()))?;
    let action = match request {
        ToolCommand::Start { tool: Tool::Story } => "story",
        ToolCommand::Start { tool: Tool::ClubAudit } => "club_audit",
        ToolCommand::Stop => "stop",
    };
    s.engine.control_tool(action).map_err(|e| crate::admission_error(e, StatusCode::BAD_REQUEST))?;
    Ok(Json(s.engine.snapshot()))
}

async fn candidates(State(s): State<Arc<ServerState>>) -> Json<uma_engine::VeteranCandidatePage> {
    Json(s.engine.veteran_candidates())
}

async fn audit(State(s): State<Arc<ServerState>>) -> Json<Value> {
    Json(match s.engine.club_audit_report() {
        Some(report) => json!(*report),
        None => json!({"members":[],"csv":"member,fans,delta\r\n"}),
    })
}

async fn notify(State(s): State<Arc<ServerState>>, Query(base): Query<crate::control_routes::SettingsBase>) -> Reply {
    let delivered = s.engine.test_webhook_since(base.rev).await?;
    Ok(Json(json!({"delivered":delivered})))
}

async fn logs(State(s): State<Arc<ServerState>>) -> Json<Value> {
    let (events, dropped_events) = s.engine.diagnostic_events();
    Json(json!({ "events": events, "dropped_events": dropped_events }))
}

async fn clear_logs(State(s): State<Arc<ServerState>>) -> Json<Value> {
    s.engine.clear_diagnostic_events();
    Json(json!({ "ok": true }))
}
