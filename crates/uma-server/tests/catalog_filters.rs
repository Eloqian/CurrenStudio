use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use tower::ServiceExt;
use uma_core::AppConfig;
use uma_engine::EngineService;
use uma_server::{ServerSecurityConfig, build_router_with_security};

#[tokio::test]
async fn packaged_catalog_supports_type_and_rarity_filters_and_exact_trainee_lookup() {
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    engine
        .load_game_data(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data"))
        .unwrap();
    let security = Arc::new(ServerSecurityConfig::with_token("ctrl"));
    let router = build_router_with_security(engine, security);
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/catalog/search?kind=supports&card_type=0&rarity=3&limit=2")
                .header("authorization", "Bearer ctrl")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let filtered: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let rows = filtered["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|card| card["card_type"] == 0 && card["rarity"] == 3)
    );
    let exact_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/catalog/search?kind=trainees&id=100101")
                .header("authorization", "Bearer ctrl")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let exact: Value =
        serde_json::from_slice(&exact_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(exact["items"][0]["id"], 100101);
}
