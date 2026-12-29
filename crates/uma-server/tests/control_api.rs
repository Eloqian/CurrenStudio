
use std::sync::Arc;

use axum::body::Body;
use axum::http::{ Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uma_core::AppConfig;
use uma_engine::EngineService;
use uma_server::{ServerSecurityConfig, build_router_with_security};

#[tokio::test]
async fn extended_control_routes_enforce_roles_and_update_engine_state() {
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    let sec = Arc::new(ServerSecurityConfig::with_token("ctrl-ext"));
    let app = build_router_with_security(engine, sec);

    for path in ["/api/config", "/api/diagnostics/export"] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .header(header::AUTHORIZATION, "Bearer ctrl-ext")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "GET {path}");
    }

    let partial_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/config")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, "Bearer ctrl-ext")
                .body(Body::from(r#"{"server":{"control_api_port":18936}}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(partial_res.status(), StatusCode::BAD_REQUEST);

    let mut next_cfg = AppConfig::default();
    next_cfg.policy.max_runs = 3;
    let cfg_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/config")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, "Bearer ctrl-ext")
                .body(Body::from(serde_json::to_vec(&next_cfg).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cfg_res.status(), StatusCode::OK);

    let redacted_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/config")
                .header(header::AUTHORIZATION, "Bearer ctrl-ext")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(redacted_res.status(), StatusCode::OK);
    let cfg_json: Value =
        serde_json::from_slice(&redacted_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(cfg_json, json!(next_cfg));

    let bad_daily = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/control/daily")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, "Bearer ctrl-ext")
                .body(Body::from(r#"{"action":"invalid"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_daily.status(), StatusCode::BAD_REQUEST);

    let daily = uma_core::DailyTaskConfig { team_trials: true, ..Default::default() };
    let ok_daily = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/control/daily")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, "Bearer ctrl-ext")
                .body(Body::from(json!({"action":"start","config":daily}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_daily.status(), StatusCode::OK);
    let daily_json: Value =
        serde_json::from_slice(&ok_daily.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(!daily_json["daily_progress"].as_array().unwrap().is_empty());

    let diag_res = app
        .oneshot(
            Request::builder()
                .uri("/api/diagnostics/export")
                .header(header::AUTHORIZATION, "Bearer ctrl-ext")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(diag_res.status(), StatusCode::OK);
    let diag_json: Value =
        serde_json::from_slice(&diag_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(diag_json["engine_snapshot"].is_object());
    assert!(diag_json["evicted_events"].is_number());
    assert!(diag_json["career"]["current"].is_object());
    assert!(diag_json["career"]["timeline"].is_array());
    assert!(!diag_json.to_string().contains("ctrl-ext"));
}

#[tokio::test]
async fn the_order_of_the_skills_is_saved_and_read_again() {
    let path = std::env::temp_dir().join(format!("curren-skill-order-{}.json", std::process::id()));
    let engine = std::sync::Arc::new(uma_engine::EngineService::new(uma_core::AppConfig::default()));
    engine.set_config_path(path.clone());
    let mut raw = serde_json::to_value(engine.config_snapshot()).unwrap();
    raw["skill_prefs"]["skill_priorities"] = serde_json::json!({"200511": 1, "200512": 1, "202682": 1});
    raw["skill_prefs"]["skill_order"] = serde_json::json!([202682, 200511, 200512]);
    let app = uma_server::build_router_with_security(engine, std::sync::Arc::new(uma_server::ServerSecurityConfig::with_token("control")));
    let request = axum::http::Request::post("/api/config")
        .header("authorization", "Bearer control").header("content-type", "application/json")
        .body(axum::body::Body::from(raw.to_string())).unwrap();
    assert_eq!(tower::ServiceExt::oneshot(app, request).await.unwrap().status(), 200);
    let saved = uma_engine::load_config_file(&path);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(saved.unwrap().skill_prefs.skill_order, [202682, 200511, 200512]);
}

#[tokio::test]
async fn the_picture_pack_is_in_the_snapshot_and_follows_its_setting() {
    let mut config = AppConfig::default();
    config.ops.download_pictures = false;
    let app = build_router_with_security(Arc::new(EngineService::new(config)), Arc::new(ServerSecurityConfig::with_token("control")));
    let mut answers = Vec::new();
    for (method, path, token) in [
        ("GET", "/api/state", "control"), ("POST", "/api/catalog/art-pack/retry", "control"), ("POST", "/api/catalog/art-pack/retry", "other"),
    ] {
        let request = Request::builder().method(method).uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}")).body(Body::empty()).unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        let status = answer.status().as_u16();
        let body: Value = serde_json::from_slice(&answer.into_body().collect().await.unwrap().to_bytes()).unwrap();
        answers.push((status, body["art_pack"].clone()));
    }
    let status = |state| json!({"state": state, "version": null, "received_bytes": 0, "total_bytes": 0, "reason_code": null});
    assert_eq!(answers, [(200, status("none")), (200, status("off")), (401, Value::Null)]);
}

#[tokio::test]
async fn a_copy_that_was_not_installed_is_updated_by_hand() {
    let app = build_router_with_security(Arc::new(EngineService::new(AppConfig::default())), Arc::new(ServerSecurityConfig::with_token("control")));
    let mut answers = Vec::new();
    for (path, body, token) in [
        ("download", r#"{"version":"99.0.0"}"#, "control"), ("download", r#"{"version":"x"}"#, "control"), ("download", "{}", "control"),
        ("install", "null", "control"), ("cancel", "null", "control"), ("install", "null", "other"),
    ] {
        let request = Request::post(format!("/api/update/{path}")).header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {token}")).body(Body::from(body)).unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        let status = answer.status().as_u16();
        let body: Value = serde_json::from_slice(&answer.into_body().collect().await.unwrap().to_bytes()).unwrap();
        answers.push((status, body["code"].as_str().unwrap_or_else(|| body["update"]["state"].as_str().unwrap()).to_owned()));
    }
    let expected = [(409, "update_manual_only"), (400, "invalid_request"), (400, "invalid_request"), (409, "update_not_ready"), (200, "none"), (401, "unauthorized")];
    assert_eq!(answers, expected.map(|(status, code)| (status, code.to_owned())));
}

#[tokio::test]
async fn pictures_come_from_the_folders_beside_the_settings() {
    let dir = std::env::temp_dir().join(format!("curren-skill-icon-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("skill_icons")).unwrap();
    std::fs::write(dir.join("skill_icons/20011.png"), b"picture").unwrap();
    std::fs::create_dir_all(dir.join("card_art/supports")).unwrap();
    std::fs::write(dir.join("card_art/supports/30183.webp"), b"picture").unwrap();
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    engine.set_config_path(dir.join("config.json"));
    let app = build_router_with_security(engine, Arc::new(ServerSecurityConfig::with_token("control")));
    let mut answers = Vec::new();
    for (path, token) in [
        ("skill-icon/20011", "control"), ("skill-icon/20012", "control"), ("skill-icon/..%2Fconfig", "control"), ("skill-icon/20011", "other"),
        ("art/supports/30183", "control"), ("art/trainees/30183", "control"), ("art/skills/30183", "control"), ("art/supports/30183", "other"),
    ] {
        let request = Request::get(format!("/api/catalog/{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {token}")).body(Body::empty()).unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        let kind = answer.headers().get(header::CONTENT_TYPE).cloned();
        answers.push((answer.status().as_u16(), kind.is_some_and(|kind| kind == "image/png" || kind == "image/webp")));
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let expected = [(200, true), (404, false), (400, false), (401, false)];
    assert_eq!(answers, [expected, expected].concat());
}
