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
use uma_core::AppConfig;
use uma_engine::EngineService;
use uma_server::{ServerSecurityConfig, build_router_with_security};

struct Api {
    router: Router,
    dir: PathBuf,
}

impl Api {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "uma-v011-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let engine = Arc::new(EngineService::new(AppConfig::default()));
        engine.set_config_path(dir.join("config.json"));
        let security = Arc::new(ServerSecurityConfig::with_token("control"));
        let router = build_router_with_security(engine, security);
        Self { router, dir }
    }

    async fn request(&self, role: &str, method: &str, uri: &str, payload: Value, expected: StatusCode) -> Value {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json");
        if !role.is_empty() {
            req = req.header("authorization", format!("Bearer {role}"));
        }
        let res = self.router.clone().oneshot(req.body(Body::from(payload.to_string())).unwrap()).await.unwrap();
        let status = res.status();
        let body = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(status, expected, "{method} {uri}: {}", String::from_utf8_lossy(&body));
        serde_json::from_slice(&body).unwrap()
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn new_v011_routes_require_auth() {
    let api = Api::new();
    for (method, path) in [
        ("POST", "/api/update/check"),
        ("GET", "/api/notices"),
        ("GET", "/api/profiles/demo/share"),
        ("GET", "/api/race-schedules"),
        ("POST", "/api/race-schedules/demo"),
        ("DELETE", "/api/race-schedules/demo"),
    ] {
        api.request("", method, path, Value::Null, StatusCode::UNAUTHORIZED).await;
    }
}

#[tokio::test]
async fn chinese_profiles_share_redaction_and_race_schedules_round_trip() {
    let api = Api::new();
    let encoded_profile = "/api/profiles/%E7%A7%8D%E9%A9%AC";
    let mut cfg = json!(AppConfig::default());
    cfg["ops"]["notifications"]["notify_3star_factor"] = json!(true);
    cfg["ops"]["notifications"]["pushplus_token"] = json!("tok-secret");
    cfg["ops"]["notifications"]["webhook_url"] = json!("https://hooks.example.com/x");
    cfg["device"]["mumu_root"] = json!("C:\\secret\\MuMu");
    cfg["device"]["instance_player_name"] = json!("PlayerSecret");
    cfg["races"]["target_races_by_turn"] = json!({"22": 1001});

    assert_eq!(
        api.request("control", "POST", encoded_profile, cfg, StatusCode::OK).await,
        json!({"saved": "种马", "profiles": ["种马"]})
    );
    let shared = api
        .request("control", "GET", &format!("{encoded_profile}/share"), Value::Null, StatusCode::OK)
        .await;
    assert_eq!(shared["name"], "种马");
    assert_eq!(shared["bundle"]["种马"]["ops"]["notifications"]["notify_3star_factor"], false);
    assert!(shared["bundle"]["种马"]["ops"]["notifications"]["pushplus_token"].is_null());
    assert!(shared["bundle"]["种马"]["ops"]["notifications"]["webhook_url"].is_null());
    assert_eq!(
        shared["bundle"]["种马"]["device"]["mumu_root"],
        uma_core::DeviceSettings::default().mumu_root
    );
    assert!(shared["bundle"]["种马"]["device"]["instance_player_name"].is_null());
    assert_eq!(shared["bundle"]["种马"]["races"]["target_races_by_turn"]["22"], 1001);

    let encoded_sched = "/api/race-schedules/%E4%B8%AD%E9%95%BFG1";
    assert_eq!(
        api.request("control", "GET", "/api/race-schedules", Value::Null, StatusCode::OK).await,
        json!({"schedules": {}})
    );
    let saved = api
        .request("control", "POST", encoded_sched, json!({"target_races_by_turn": {"22": 1001, "45": 1018}}), StatusCode::OK)
        .await;
    assert_eq!(saved["saved"], "中长G1");
    assert_eq!(saved["schedules"]["中长G1"]["45"], 1018);

    api.request("control", "POST", encoded_sched, json!({"target_races_by_turn": {}}), StatusCode::BAD_REQUEST).await;

    let deleted = api
        .request("control", "DELETE", encoded_sched, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(deleted, json!({"deleted": "中长G1", "schedules": {}}));
}
