use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tower::ServiceExt;
use uma_core::{
    AppConfig, DailyTaskConfig, DeviceError, DeviceInfo, DevicePort, Frame,
    PixelFormat, SceneId, RpRecoveryPolicy, ViewportMapper,
};
use uma_engine::{
    EngineService,
};
use uma_server::{ServerSecurityConfig, build_router_with_security};

struct Api {
    router: Router,
    engine: Arc<EngineService>,
    dir: PathBuf,
}

impl Api {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "uma-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let engine = Arc::new(EngineService::new(AppConfig::default()));
        engine.set_config_path(dir.join("config.json"));
        let security = Arc::new(ServerSecurityConfig::with_token("control"));
        let router = build_router_with_security(engine.clone(), security);
        Self {
            router,
            engine,
            dir,
        }
    }

    async fn request(
        &self,
        role: &str,
        method: &str,
        uri: &str,
        payload: Value,
        expected: StatusCode,
    ) -> Value {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json");
        if !role.is_empty() {
            req = req.header("authorization", format!("Bearer {role}"));
        }
        let res = self
            .router
            .clone()
            .oneshot(req.body(Body::from(payload.to_string())).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let body = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            status,
            expected,
            "{method} {uri}: {}",
            String::from_utf8_lossy(&body)
        );
        let body: Value = serde_json::from_slice(&body).unwrap();
        if !status.is_success() {
            assert!(body["code"].as_str().is_some_and(|s| !s.is_empty()));
            assert!(body["detail"].as_str().is_some_and(|s| !s.is_empty()));
        }
        body
    }

    async fn get(&self, path: &str) -> Value {
        self.request("control", "GET", path, Value::Null, StatusCode::OK)
            .await
    }

    async fn post(&self, path: &str, data: Value) -> Value {
        self.request("control", "POST", path, data, StatusCode::OK)
            .await
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[tokio::test]
async fn every_route_authenticates_before_parsing_and_all_mutations_require_control() {
    let api = Api::new();
    for (method, path) in [
        ("GET", "/api/catalog/search"),
        ("GET", "/api/profiles"),
        ("GET", "/api/profiles/export"),
        ("GET", "/api/profiles/demo"),
        ("POST", "/api/profiles/demo"),
        ("DELETE", "/api/profiles/demo"),
        ("POST", "/api/profiles/import"),
        ("POST", "/api/control/daily/reset"),
        ("POST", "/api/control/tool"),
        ("GET", "/api/club-report"),
        ("POST", "/api/control/notify/test"),
    ] {
        api.request("", method, path, Value::Null, StatusCode::UNAUTHORIZED)
            .await;
        if method != "GET" {
            api.request("reader", method, path, Value::Null, StatusCode::UNAUTHORIZED)
                .await;
        }
    }
}

#[tokio::test]
async fn named_profiles_round_trip_and_apply_only_on_control_requests() {
    let api = Api::new();
    let path = "/api/profiles/demo";
    let mut config = json!(AppConfig::default());
    config["policy"]["max_runs"] = json!(999);
    assert_eq!(
        api.post(path, config).await,
        json!({"saved":"demo","profiles":["demo"]})
    );
    let stored = api.get(path).await;
    assert!(stored.get("lan").is_none());
    assert_eq!(
        api.get("/api/profiles").await,
        json!({"active":"default","profiles":["demo"]})
    );
    assert_eq!(stored["policy"]["max_runs"], 999);
    api.post(path, stored.clone()).await;
    assert_eq!(api.engine.config_snapshot().ops.active_profile, "demo");
    assert_eq!(
        uma_engine::load_config_file(&api.dir.join("config.json"))
            .unwrap()
            .policy
            .max_runs,
        999
    );
    let export = api.get("/api/profiles/export").await;
    let mut parsed: Value = serde_json::from_str(export["bundle"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["demo"], stored);
    assert_eq!(
        api.request("control", "DELETE", path, Value::Null, StatusCode::OK)
            .await,
        json!({"deleted":"demo","profiles":[]})
    );
    assert_eq!(
        api.post("/api/profiles/import", export).await,
        json!({"profiles":["demo"]})
    );
    parsed["demo"]["policy"]["max_runs"] = json!(4);
    api.post("/api/profiles/import", json!({"bundle":parsed}))
        .await;
    assert_eq!(api.engine.config_snapshot().policy.max_runs, 4);
    api.request(
        "control",
        "POST",
        "/api/profiles/import",
        json!({"bundle":{"../escape":stored}}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(api.get("/api/profiles").await["profiles"], json!(["demo"]));
}

#[tokio::test]
async fn catalog_search_uses_the_attached_catalog_and_honors_query_and_limit() {
    let api = Api::new();
    api.request(
        "control",
        "GET",
        "/api/catalog/search?kind=skills",
        Value::Null,
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data");
    api.engine.load_game_data(&root).unwrap();
    assert!(api.engine.snapshot().sidecars_ready.game_catalog);
    for kind in ["trainees", "supports", "skills", "courses", "factors"] {
        assert_eq!(
            api.get(&format!("/api/catalog/search?kind={kind}&limit=0")).await,
            json!({"kind":kind,"items":[]}),
        );
    }
    // 自由项目 and 逆时针
    for (query, item) in [
        ("%E8%87%AA%E7%94%B1%E9%A1%B9%E7%9B%AE", json!({"name":"U.A.F.剧本·自由项目","category":"scenario"})),
        ("%E9%80%86%E6%97%B6%E9%92%88", json!({"name":"逆时针○","category":"skill"})),
    ] {
        let found = api.get(&format!("/api/catalog/search?kind=factors&q={query}")).await;
        assert_eq!(found, json!({"kind":"factors","items":[item]}));
    }
    let result = api.get("/api/catalog/search?kind=trainees&q=%E7%89%B9%E5%88%AB%E5%91%A8&limit=1").await;
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    let id = result["items"][0]["id"].as_u64().unwrap();
    let exact = api.get(&format!("/api/catalog/search?kind=trainees&id={id}")).await;
    assert_eq!(exact["items"][0], result["items"][0]);
    assert_eq!(api.get("/api/catalog/search?kind=trainees&q=nomatch_xyz").await["items"], json!([]));
    api.request(
        "control",
        "GET",
        "/api/catalog/search?kind=other",
        Value::Null,
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn operation_controls_select_one_runner_and_return_public_snapshots() {
    let api = Api::new();
    let path = "/api/control/tool";
    for tool in ["story","club_audit"] {
        let snap = api
            .post(path, json!({"action":"start","tool":tool}))
            .await;
        assert_eq!(snap["run_status"]["state"], "running");
        assert_eq!(snap["active_tool"], tool);
        let stop = api.post(path, json!({"action":"stop"})).await;
        assert!(stop["active_tool"].is_null());
        assert_eq!(stop["run_status"]["state"], "idle");
    }
    api.request(
        "control",
        "POST",
        path,
        json!({"action":"start","tool":"invalid"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    api.post("/api/control/daily", json!({"action":"start"}))
        .await;
    api.request(
        "control",
        "POST",
        path,
        json!({"action":"start","tool":"story"}),
        StatusCode::CONFLICT,
    )
    .await;
    assert!(api.post("/api/control/daily/reset", Value::Null).await["daily_progress"].is_array());
    assert_eq!(
        api.get("/api/club-report").await,
        json!({"members":[],"csv":"member,fans,delta\r\n"})
    );
    assert_eq!(
        api.post("/api/control/notify/test", Value::Null).await,
        json!({"delivered":false})
    );
}

#[tokio::test]
async fn test_webhook_awaits_delivery() {
    let api = Api::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut cfg = json!(AppConfig::default());
    cfg["ops"]["notifications"]["webhook_url"] =
        json!(format!("http://{}/test", listener.local_addr().unwrap()));
    api.post("/api/config", cfg).await;
    let server = tokio::spawn(async {
        let handler = axum::routing::post(|axum::Json(payload): axum::Json<Value>| async move {
            assert_eq!(payload["title"], "Curren Studio 测试通知");
            StatusCode::NO_CONTENT
        });
        axum::serve(listener, Router::new().route("/test", handler))
            .await
            .unwrap();
    });
    assert_eq!(
        api.post("/api/control/notify/test", Value::Null).await,
        json!({"delivered":true})
    );
    server.abort();
}

#[tokio::test]
async fn training_edits_require_all_fields_and_accept_explicit_null() {
    let api = Api::new();
    let mut cfg = api.get("/api/config").await;
    cfg["training"]["skill_pt_scale_pct"] = json!(125);
    api.post("/api/config", cfg.clone()).await;
    let mut partial = cfg.clone();
    partial["training"].as_object_mut().unwrap().remove("skill_pt_scale_pct");
    api.request("control","POST","/api/config",partial,StatusCode::BAD_REQUEST).await;
    assert_eq!(api.get("/api/config").await["training"]["skill_pt_scale_pct"],125);
    cfg["training"]["skill_pt_scale_pct"] = Value::Null;
    api.post("/api/config", cfg).await;
    assert_eq!(api.get("/api/config").await["training"]["skill_pt_scale_pct"],Value::Null);
}

#[tokio::test]
async fn exported_profiles_preserve_local_callback_and_reject_reserved_names() {
    let api = Api::new();
    let mut cfg = json!(AppConfig::default());
    cfg["ops"]["notifications"]["webhook_url"] = json!("http://localhost:3080/hook");
    api.post("/api/config", cfg.clone()).await;
    api.post("/api/profiles/alpha", cfg.clone()).await;
    let exported = api.get("/api/profiles/export").await;
    let bundle: Value = serde_json::from_str(exported["bundle"].as_str().unwrap()).unwrap();
    assert_eq!(bundle["alpha"]["ops"]["notifications"]["webhook_url"],cfg["ops"]["notifications"]["webhook_url"]);
    for (method, path, payload, status) in [
        ("POST", "/api/profiles/export", cfg.clone(), StatusCode::METHOD_NOT_ALLOWED),
        ("DELETE", "/api/profiles/import", Value::Null, StatusCode::METHOD_NOT_ALLOWED),
        ("POST", "/api/profiles/import", json!({"bundle":{"import":cfg}}), StatusCode::BAD_REQUEST),
        ("POST", "/api/profiles/import", json!({"bundle":{"export":cfg}}), StatusCode::BAD_REQUEST),
    ] {
        api.request("control", method, path, payload, status).await;
    }
    assert!(api.engine.save_profile("import", AppConfig::default()).is_err());
    assert!(api.engine.save_profile("export", AppConfig::default()).is_err());
}

#[path = "parity_routes/errors.rs"]
mod errors;

#[path = "parity_routes/review.rs"]
mod review;

#[tokio::test]
async fn veteran_policy_normalizes_ranks_and_rejects_invalid_star_limits_before_save_or_start() {
    let api = Api::new();
    let mut cfg = AppConfig::default();
    cfg.veteran_retain.min_blue_stars = 0;
    cfg.veteran_retain.min_red_stars = 0;
    for (raw, expected) in [("   ", None), (" A+ ", Some("A+"))] {
        cfg.veteran_retain.min_eval_rank = Some(raw.into());
        api.post("/api/config", json!(cfg)).await;
        let stored = uma_engine::load_config_file(&api.dir.join("config.json")).unwrap();
        assert_eq!(stored.veteran_retain.min_eval_rank.as_deref(), expected);
        assert_eq!(api.engine.config_snapshot().veteran_retain, stored.veteran_retain);
    }
    for red in [false, true] {
        let mut invalid = cfg.clone();
        if red {
            invalid.veteran_retain.min_red_stars = 4;
        } else {
            invalid.veteran_retain.min_blue_stars = 4;
        }
        api.request("control", "POST", "/api/config", json!(invalid), StatusCode::BAD_REQUEST).await;
        assert_eq!(api.engine.snapshot().run_status, uma_engine::SessionRunStatus::Idle);
        let svc = EngineService::new(invalid);
        assert!(svc.try_set_run_status(uma_engine::SessionRunStatus::Running).unwrap_err().contains("veteran_retain"));
    }
}
