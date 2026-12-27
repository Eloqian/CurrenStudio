use super::*;
use axum::http::header;

#[tokio::test]
async fn framework_and_auth_failures_preserve_http_status_and_return_json() {
    let api = Api::new();
    let cases = [
        ("GET", "/api/state", header::AUTHORIZATION, "Bearer invalid", "", 401, "unauthorized"),
        ("GET", "/api/state", header::HOST, "other.example", "", 403, "host_forbidden"),
        ("GET", "/api/state", header::ORIGIN, "http://other.example", "", 403, "origin_forbidden"),
        ("GET", "/api/missing", header::CONTENT_TYPE, "application/json", "", 404, "not_found"),
        ("POST", "/api/state", header::CONTENT_TYPE, "application/json", "", 405, "method_not_allowed"),
        ("POST", "/api/config", header::CONTENT_TYPE, "text/plain", "{}", 415, "unsupported_media_type"),
        ("POST", "/api/config", header::CONTENT_TYPE, "application/json", "{", 400, "invalid_config"),
    ];
    for (method, path, name, value, body, status, code) in cases {
        let mut req = Request::builder().method(method).uri(path);
        if name != header::AUTHORIZATION {
            req = req.header(header::AUTHORIZATION, "Bearer control");
        }
        let response = api.router.clone().oneshot(req.header(name, value).body(Body::from(body)).unwrap()).await.unwrap();
        assert_eq!(response.status().as_u16(), status, "{method} {path}");
        if status == 405 {
            assert!(response.headers().get(header::ALLOW).unwrap().to_str().unwrap().contains("GET"));
        }
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let payload: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(payload["code"], code);
        assert!(payload["detail"].as_str().is_some_and(|s| !s.is_empty()));
    }
    let large = json!("x".repeat(2 * 1024 * 1024));
    assert_eq!(api.request("control", "POST", "/api/config", large, StatusCode::PAYLOAD_TOO_LARGE).await["code"], "payload_too_large");
}

#[tokio::test]
async fn operation_errors_report_the_domain_and_config_field() {
    let api = Api::new();
    let mut invalid = json!(AppConfig::default());
    invalid["policy"]["max_runs"] = json!("five");
    for (path, body) in [
        ("/api/config", invalid.clone()),
        ("/api/profiles/saved", invalid.clone()),
        ("/api/profiles/import", json!({"bundle":{"saved":invalid}})),
    ] {
        let err = api.request("control", "POST", path, body, StatusCode::BAD_REQUEST).await;
        assert_eq!(err["code"], "invalid_config");
        assert!(err["detail"].as_str().unwrap().contains("policy.max_runs"));
    }
    for (method, path, data, status, code) in [
        ("GET", "/api/profiles/absent", Value::Null, 404, "not_found"),
        ("DELETE", "/api/profiles/absent", Value::Null, 404, "not_found"),
        ("GET", "/api/profiles/AUX", Value::Null, 400, "invalid_profile"),
        ("POST", "/api/profiles/import", json!({"bundle":42}), 400, "invalid_profile"),
        ("GET", "/api/catalog/search?kind=skills", Value::Null, 503, "catalog_unavailable"),
        ("POST", "/api/control/run", json!({"action":"other"}), 400, "invalid_request"),
        ("POST", "/api/control/transactions/resolve", json!({}), 400, "invalid_transaction_review"),
    ] {
        assert_eq!(api.request("control",method,path,data,StatusCode::from_u16(status).unwrap()).await["code"],code);
    }
    api.post("/api/control/run", json!({"action":"start"})).await;
    assert_eq!(api.request("control", "POST", "/api/control/device", json!({"action":"connect"}), StatusCode::CONFLICT).await["code"], "device_busy");
    assert_eq!(api.post("/api/control/run", json!({"action":"pause"})).await["run_status"], json!({"state":"paused","reason_code":"user_paused","detail":"User paused","missing":[]}));
    assert_eq!(api.get("/api/veterans/candidates").await, json!({"frame_id":null,"items":[]}));
}

#[tokio::test]
async fn profile_and_config_io_failures_are_storage_errors() {
    let api = Api::new();
    fs::write(api.dir.join("profiles"), b"not a directory").unwrap();
    for (method, path, body) in [
        ("GET", "/api/profiles", Value::Null),
        ("POST", "/api/profiles/saved", json!(AppConfig::default())),
        ("DELETE", "/api/profiles/saved", Value::Null),
    ] {
        assert_eq!(api.request("control", method, path, body, StatusCode::INTERNAL_SERVER_ERROR).await["code"], "storage_error");
    }
    api.engine.set_config_path(api.dir.join("profiles").join("bad.json"));
    assert_eq!(api.request("control", "POST", "/api/config", json!(AppConfig::default()), StatusCode::INTERNAL_SERVER_ERROR).await["code"], "storage_error");
}

#[tokio::test]
async fn a_dated_schedule_without_race_data_is_not_a_running_task() {
    let api = Api::new();
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn.insert(29, 1018);
    api.post("/api/config", json!(cfg)).await;
    let refused = api.request("control", "POST", "/api/control/run", json!({"action":"start"}), StatusCode::CONFLICT).await;
    assert_eq!(refused["code"], "race_schedule_invalid");
}
