//! Integration tests for Origin/role auth, `/ws/control`, and atomic `drop-stale` `/ws/frames`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use tower::ServiceExt;
use uma_core::{AppConfig, DeviceError, DeviceInfo, DevicePort, Frame, PixelFormat};
use uma_engine::{EngineService, decode_atomic_ws_payload};
use uma_server::{ServerSecurityConfig, build_router_with_security, serve_with_security, validate_listener_addr};

fn make_frame(frame_id: u64) -> Arc<Frame> {
    let w = 24u32;
    let h = 24u32;
    let mut bytes = vec![0u8; (w * h * 4) as usize];
    for px in bytes.as_chunks_mut::<4>().0 {
        *px = [(frame_id * 37) as u8, 80, 160, 255];
    }
    Arc::new(Frame {
        frame_id,
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        captured_at_ms: frame_id * 16,
        bytes: Arc::from(bytes),
    })
}

#[tokio::test]
async fn rest_auth_roles_and_origin_enforcement() {
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    let sec = Arc::new(ServerSecurityConfig::with_token("ctrl-token"));
    let app = build_router_with_security(engine, sec);

    // 1. Missing token -> 401
    let unauth = app
        .clone()
        .oneshot(Request::builder().uri("/api/state").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. Bad Origin -> 403
    let bad_orig = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/state")
                .header(header::ORIGIN, "https://untrusted.example")
                .header(header::AUTHORIZATION, "Bearer ctrl-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_orig.status(), StatusCode::FORBIDDEN);

    // 5. CORS preflight OPTIONS for allowed Tauri origin & disallowed origin/Host
    let preflight_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/control/run")
                .header(header::ORIGIN, "http://tauri.localhost")
                .header(header::HOST, "127.0.0.1:14695")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "Authorization, Content-Type")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preflight_ok.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        preflight_ok.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
        "http://tauri.localhost"
    );

    let preflight_evil = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/control/run")
                .header(header::ORIGIN, "https://evil.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preflight_evil.status(), StatusCode::FORBIDDEN);

    let bad_host = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/state")
                .header(header::HOST, "192.168.1.55:14695")
                .header(header::AUTHORIZATION, "Bearer ctrl-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_host.status(), StatusCode::FORBIDDEN);

    let run_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/control/run")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, "Bearer ctrl-token")
                .body(Body::from(r#"{"action":"start"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(run_res.status(), StatusCode::OK);


}

struct MockLiveDevice(std::sync::atomic::AtomicU64);
impl DevicePort for MockLiveDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "mock_nx".into(),
            instance_index: 2,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        let next = self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        Ok((*make_frame(next)).clone())
    }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        Ok(())
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        Ok(())
    }
}

#[tokio::test]
async fn live_capture_worker_delivers_frames_over_ws_endpoint() {

    let engine = Arc::new(EngineService::new(AppConfig::default()));
    let sec = Arc::new(ServerSecurityConfig::with_token("ctrl-live"));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(serve_with_security(listener, Arc::clone(&engine), sec));

    let (mut frame_ws, _) = connect_async(format!("ws://{addr}/ws/frames")).await.unwrap();
    frame_ws
        .send(WsMsg::Text(r#"{"type":"auth","token":"ctrl-live"}"#.into()))
        .await
        .unwrap();
    let _ = frame_ws.next().await.unwrap().unwrap();

    engine.start_capture_with_device(2, Arc::new(MockLiveDevice(Default::default())));
    let bin = tokio::time::timeout(Duration::from_secs(2), frame_ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data();
    let (hdr, jpeg) = decode_atomic_ws_payload(&bin).unwrap();
    assert_eq!(hdr.instance_id, "mumu-2");
    assert!(hdr.viewport_ver >= 1);
    assert!(jpeg.starts_with(&[0xFF, 0xD8]));

    engine.disconnect_capture();
    srv_handle.abort();
}

#[tokio::test]
async fn follow_control_is_authenticated_idempotent_and_exclusive_with_automatic_sessions() {
    use http_body_util::BodyExt;
    use uma_engine::SessionRunStatus;

    let engine = Arc::new(EngineService::new(AppConfig::default()));
    let security = Arc::new(ServerSecurityConfig::with_token("ctrl-follow"));
    let app = build_router_with_security(engine.clone(), security);
    let post = |body: Value, authorized: bool| {
        let app = app.clone();
        async move {
            let mut req = Request::post("/api/control/follow").header(header::CONTENT_TYPE, "application/json");
            if authorized { req = req.header(header::AUTHORIZATION, "Bearer ctrl-follow"); }
            let reply = app.oneshot(req.body(Body::from(body.to_string())).unwrap()).await.unwrap();
            let status = reply.status();
            let value: Value = serde_json::from_slice(&reply.into_body().collect().await.unwrap().to_bytes()).unwrap();
            (status, value)
        }
    };
    let on = json!({"enabled": true});
    let off = json!({"enabled": false});
    assert_eq!(post(on.clone(), false).await.0, StatusCode::UNAUTHORIZED);
    for invalid in [json!({}), json!({"enabled": "true"}), json!({"enabled": true, "extra": 1})] {
        let (code, body) = post(invalid, true).await;
        assert_eq!((code, &body["code"]), (StatusCode::BAD_REQUEST, &json!("invalid_request")));
    }
    let (code, body) = post(on.clone(), true).await;
    assert_eq!((code, &body["code"]), (StatusCode::BAD_GATEWAY, &json!("device_unavailable")));
    engine.start_capture_with_device(2, Arc::new(MockLiveDevice(Default::default())));
    engine.try_set_run_status(SessionRunStatus::Complete).unwrap();
    for _ in 0..2 {
        let (code, state) = post(on.clone(), true).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(state["run_status"]["state"], "idle");
        assert_eq!(state["follow"], json!({"phase":"waiting","turn":null,"advice":null,"next":null,
            "missing":[],"event":null,"goal":null,"goal_due":null,"infirmary":false,"board":null}));
        assert_eq!(state["latest_ai_advice"], Value::Null);
    }
    for _ in 0..2 {
        let (code, state) = post(off.clone(), true).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(state["follow"], Value::Null);
    }
    for mode in ["career", "daily", "tool"] {
        assert_eq!(post(on.clone(), true).await.0, StatusCode::OK);
        match mode {
            "career" => engine.try_set_run_status(SessionRunStatus::Running).unwrap(),
            "daily" => engine.start_daily_suite(None).unwrap(),
            _ => engine.control_tool("story").unwrap(),
        }
        assert!(engine.snapshot().follow.is_none());
        let (code, body) = post(on.clone(), true).await;
        assert_eq!((code, &body["code"]), (StatusCode::CONFLICT, &json!("session_conflict")));
        engine.try_set_run_status(SessionRunStatus::paused("User paused")).unwrap();
        let (code, body) = post(on.clone(), true).await;
        assert_eq!((code, &body["code"]), (StatusCode::CONFLICT, &json!("session_conflict")));
        engine.try_set_run_status(SessionRunStatus::Idle).unwrap();
    }
    assert_eq!(post(on, true).await.0, StatusCode::OK);
    engine.try_disconnect_capture().unwrap();
    let snapshot = engine.snapshot();
    assert!(snapshot.follow.is_none() && snapshot.latest_ai_advice.is_none());
}

#[test]
fn non_loopback_listener_rejected_when_lan_disabled() {
    for addr in ["127.0.0.1:18936", "[::1]:18936"] {
        validate_listener_addr(addr.parse().unwrap()).unwrap();
    }
    for addr in ["0.0.0.0:18936", "[::]:18936", "192.168.1.10:18936"] {
        let addr = addr.parse().unwrap();
        let err = validate_listener_addr(addr).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    }
}

#[tokio::test]
async fn websocket_first_frame_auth_control_sync_and_atomic_drop_stale_frames() {
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    let sec = Arc::new(ServerSecurityConfig::with_token("ctrl-ws-secret"));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(serve_with_security(
        listener,
        Arc::clone(&engine),
        Arc::clone(&sec),
    ));

    // Reject unauthenticated first frame on /ws/control
    let (mut bad_ws, _) = connect_async(format!("ws://{addr}/ws/control"))
        .await
        .unwrap();
    bad_ws
        .send(WsMsg::Text(r#"{"type":"auth","token":"wrong"}"#.into()))
        .await
        .unwrap();
    let err_msg = bad_ws.next().await.unwrap().unwrap().into_text().unwrap();
    let err_json: Value = serde_json::from_str(&err_msg).unwrap();
    assert_eq!(err_json["type"], "auth_error");
    assert_eq!(err_json["code"], "unauthorized");

    // Connect authenticated /ws/control client
    let (mut ctrl_ws, _) = connect_async(format!("ws://{addr}/ws/control"))
        .await
        .unwrap();
    ctrl_ws
        .send(WsMsg::Text(
            json!({"type": "auth", "token": "ctrl-ws-secret"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let auth_ok: Value =
        serde_json::from_str(&ctrl_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(auth_ok["type"], "auth_ok");
    let init_snap: Value =
        serde_json::from_str(&ctrl_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(init_snap["type"], "snapshot");
    assert_eq!(init_snap["data"]["source_epoch"], 1);

    // Connect /ws/frames and verify single-encode atomic binary header + JPEG bytes
    let (mut frame_ws, _) = connect_async(format!("ws://{addr}/ws/frames"))
        .await
        .unwrap();
    frame_ws
        .send(WsMsg::Text(
            json!({"type": "auth", "token": "ctrl-ws-secret"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let f_auth: Value =
        serde_json::from_str(&frame_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(f_auth["type"], "auth_ok");

    // Publish frame 1, verify receipt; then burst frames 2..=6 and ensure latest frame 6 arrives
    engine
        .frame_broadcaster()
        .publish_frame("mumu-2", 3, make_frame(1), 80)
        .unwrap();
    let bin1 = frame_ws.next().await.unwrap().unwrap().into_data();
    let (hdr1, jpeg1) = decode_atomic_ws_payload(&bin1).unwrap();
    assert_eq!(hdr1.frame_id, 1);
    assert_eq!(hdr1.viewport_ver, 3);
    assert!(jpeg1.starts_with(&[0xFF, 0xD8]));

    for id in 2..=6u64 {
        engine
            .frame_broadcaster()
            .publish_frame("mumu-2", 3, make_frame(id), 80)
            .unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut saw_latest = false;
    while Instant::now() < deadline {
        if let Ok(Some(Ok(msg))) = tokio::time::timeout(Duration::from_millis(200), frame_ws.next()).await
            && let WsMsg::Binary(bin) = msg
        {
            let (hdr, jpeg) = decode_atomic_ws_payload(&bin).unwrap();
            assert!(jpeg.starts_with(&[0xFF, 0xD8]));
            if hdr.frame_id == 6 {
                saw_latest = true;
                break;
            }
        }
    }
    assert!(saw_latest, "expected latest frame #6 on /ws/frames");

    // Control WS also observes engine mutation immediately
    engine.try_set_run_status(uma_engine::SessionRunStatus::Running).unwrap();
    let upd: Value =
        serde_json::from_str(&ctrl_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(upd["data"]["run_status"]["state"], "running");

    srv_handle.abort();
}

#[tokio::test]
async fn frame_subscriptions_skip_the_previous_capture_latch_even_when_ids_repeat() {
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    let sec = Arc::new(ServerSecurityConfig::with_token("ctrl-preview"));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(serve_with_security(listener, engine.clone(), sec));
    let broadcaster = engine.frame_broadcaster();
    broadcaster.publish_frame("prior", 9, make_frame(1), 80).unwrap();

    for (id, viewport, next_frame) in [("next", 1, 2), ("next", 2, 3), ("next", 2, 4)] {
        engine.switch_source(uma_core::StateSource::None);
        engine.switch_source(uma_core::StateSource::Vision);
        let (mut ws, _) = connect_async(format!("ws://{addr}/ws/frames")).await.unwrap();
        ws.send(WsMsg::text(r#"{"type":"auth","token":"ctrl-preview"}"#)).await.unwrap();
        let auth = ws.next().await.unwrap().unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&auth.into_data()).unwrap()["type"], "auth_ok");
        let fresh = broadcaster.publish_frame(id, viewport, make_frame(next_frame), 80).unwrap();
        let first = tokio::time::timeout(Duration::from_secs(2), ws.next())
            .await.unwrap().unwrap().unwrap().into_data();
        assert_eq!(first, fresh.ws_payload);
    }
    task.abort();
}
