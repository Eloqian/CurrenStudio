use std::fs;

use uma_core::*;
use uma_engine::*;

fn assert_tap(action: ActionIntent, point: (i32, i32)) {
    assert!(matches!(action, ActionIntent::Tap { x, y, .. } if (x,y) == point), "{action:?}");
}
fn assert_wait(action: ActionIntent) {
    assert!(matches!(action, ActionIntent::Wait { .. }), "{action:?}");
}
fn assert_stop(action: ActionIntent) {
    assert!(matches!(action, ActionIntent::Stop { .. }), "{action:?}");
}



#[test]
fn story_reader_waits_for_scene_and_finishes_after_skip_or_advance() {
    let mut flow =
        AutoStoryReadFlow::default();
    assert_wait(flow.decide(SceneId::Home, true, Some((1, 1)), None));
    assert_tap(flow.decide(SceneId::StoryReader, false, Some((1, 1)), None), (1, 1));
    assert_tap(flow.decide(SceneId::StoryReader, false, Some((1, 1)), Some((2, 2))), (2, 2));
    assert_stop(flow.decide(SceneId::StoryReader, true, None, None));
    assert_stop(flow.decide(SceneId::StoryReader, false, Some((1, 1)), None));
}

#[test]
fn fan_audit_merges_overlapping_pages_and_preserves_unknown_and_negative_deltas() {
    let scope = ClubAuditScope { account: "acct", club: "club", cn_day: 4 };
    let prior = [MemberFanDelta { member: "slot-A".into(), fans: 100, delta: None }];
    let mut audit = ClubFanAuditFlow::scoped(scope, Some((scope, &prior)));
    let scroll = Some(ScrollGesture { from: (3, 8), to: (3, 2), duration_ms: 200 });
    let rows = [("slot-A".into(), 94)];
    assert_wait(audit.decide(SceneId::Home, &rows, None, true));
    assert!(audit.members().is_empty());
    assert!(matches!(audit.decide(SceneId::ClubMembers, &rows, scroll, false), ActionIntent::Swipe { .. }));
    assert_stop(audit.decide(
        SceneId::ClubMembers,
        &[("slot-A".into(), 94), ("slot,\"B\"".into(), 80)],
        None,
        true,
    ));
    let rows: Vec<MemberFanDelta> = serde_json::from_str(&audit.to_json()).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().find(|m| m.member == "slot-A").unwrap().delta, Some(-6));
    assert!(rows.iter().any(|m| m.delta.is_none()));
    assert!(audit.to_csv().contains("\"slot,\"\"B\"\"\",80,\r\n"));
}


#[test]
fn break_windows_include_start_exclude_end_and_reject_invalid_clock_readings() {
    let mut window =
        ScheduledBreakConfig { enabled: true, start_hhmm: "23:30".into(), end_hhmm: "06:00".into() };
    for (t, inside) in [("23:29", false), ("23:30", true), ("00:00", true), ("05:59", true), ("06:00", false), ("06:01", false)]
    {
        assert_eq!(in_scheduled_break(&window, t), Ok(inside));
    }
    window.start_hhmm = "05:30".into();
    assert_eq!(in_scheduled_break(&window, "05:59"), Ok(true));
    assert_eq!(in_scheduled_break(&window, "04:59"), Ok(false));
    for invalid in ["6:00", "00:60", "24:00", "99:99", "aa:bb"] {
        assert!(in_scheduled_break(&window, invalid).is_err());
    }
}

#[test]
fn unattended_policy_prioritizes_breaks_receives_activity_and_pauses_on_reward_threshold() {
    use OpsDecision::*;
    let cfg = OpsConfig {
        scheduled_break: ScheduledBreakConfig {
            enabled: true,
            start_hhmm: "23:30".into(),
            end_hhmm: "06:00".into(),
        },
        sleep_after_minutes: Some(2),

        network_retry_delay_secs: 5,
        auto_relaunch_game: true,
        ..Default::default()
    };
    let mut ops = OpsPolicyState::new(&cfg, 50);
    assert_eq!(ops.decide("23:30", 50, SceneId::Home, true), Ok(ScheduledBreak));
    assert_eq!(ops.decide("08:00", 51, SceneId::Home, true), Ok(RelaunchGame));
    assert_eq!(ops.decide("08:00", 52, SceneId::DownloadPrompt, false), Ok(WaitForUpdate));
    for (now, expect) in [
        (100, ReloginCooldown { remaining_ms: 5000 }),
        (5000, ReloginCooldown { remaining_ms: 100 }),
        (5100, Relogin),
    ] {
        assert_eq!(ops.decide("08:00", now, SceneId::ConnectionError, false), Ok(expect));
    }
    assert_eq!(ops.decide("08:00", 120050, SceneId::Home, false), Ok(Continue));
    assert_eq!(ops.decide("08:00", 120051, SceneId::Home, false), Ok(IdleSleep));
    ops.note_activity(120052);
    assert_eq!(ops.decide("08:00", 120053, SceneId::Home, false), Ok(Continue));
    let no_restart = OpsConfig { auto_relaunch_game: false, ..Default::default() };
    assert_eq!(
        OpsPolicyState::new(&no_restart, 0).decide("08:00", 0, SceneId::Home, true),
        Ok(WaitForGame)
    );
}

#[test]
fn retry_delay_accepts_u32_limit_and_rejects_overflow_before_save_or_start() {
    let mut cfg = AppConfig::default();
    cfg.ops.network_retry_delay_secs = u64::from(u32::MAX);
    let service = EngineService::new(cfg.clone());
    assert!(service.validate_start_run().is_ok());
    let mut ops = OpsPolicyState::new(&cfg.ops, 0);
    assert_eq!(
        ops.decide("08:00", 0, SceneId::ConnectionError, false),
        Ok(OpsDecision::ReloginCooldown { remaining_ms: u64::from(u32::MAX) * 1000 })
    );
    cfg.ops.network_retry_delay_secs += 1;
    assert!(service.update_config(cfg.clone()).is_err());
    assert_eq!(service.config_snapshot().ops.network_retry_delay_secs, u64::from(u32::MAX));
    let invalid = EngineService::new(cfg);
    assert!(invalid.try_set_run_status(SessionRunStatus::Running).is_err());
    assert_eq!(invalid.snapshot().run_status, SessionRunStatus::Idle);
}

#[test]
fn profiles_roundtrip_bundle_overwrite_and_reject_escape_before_import() {
    let dir = std::env::temp_dir().join(format!(
        "uma-profiles-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let store = ProfileStore::new(&dir);
    assert!(store.list().unwrap().is_empty());
    let mut cfg = AppConfig::default();
    store.save("night-2", &cfg).unwrap();
    cfg.daily.free_gacha = true;
    store.save("night-2", &cfg).unwrap();
    assert!(store.load("night-2").unwrap().daily.free_gacha);
    store.save("day_1", &AppConfig::default()).unwrap();
    assert_eq!(store.list().unwrap(), ["day_1", "night-2"]);
    let bundle = store.export_bundle().unwrap();
    assert!(bundle.contains('\n'));
    store.delete("night-2").unwrap();
    assert!(store.load("night-2").is_err());
    store.import_bundle(&bundle).unwrap();
    assert_eq!(bundle, store.export_bundle().unwrap());
    for name in ["", "..", "../escape", "a/b", "a\\b", "COM2", "a:stream", "ab..cd"] {
        assert!(store.save(name, &cfg).is_err());
        assert!(store.load(name).is_err());
        assert!(store.delete(name).is_err());
    }
    let bad = serde_json::json!({ "a-valid": cfg, "z/invalid": cfg }).to_string();
    assert!(store.import_bundle(&bad).is_err());
    assert_eq!(store.list().unwrap(), ["day_1", "night-2"]);
    store.delete("day_1").unwrap();
    store.delete("night-2").unwrap();
    fs::remove_dir(dir.join("profiles")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[tokio::test]
async fn webhook_posts_only_matching_alerts_with_exact_json_and_checks_status() {
    use axum::{
        Router,
        body::Bytes,
        extract::OriginalUri,
        http::{HeaderMap, StatusCode},
        routing::post,
    };
    use tokio::{net::TcpListener, sync::mpsc};
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let app = Router::new()
        .route(
            "/events",
            post(move |OriginalUri(uri): OriginalUri, headers: HeaderMap, body: Bytes| {
                let tx = tx.clone();
                async move {
                    assert_eq!(headers.get("content-type").unwrap(), "application/json");
                    assert_eq!(uri.query(), Some("source=test"));
                    let alert: EventAlert = serde_json::from_slice(&body).unwrap();
                    tx.send(alert).unwrap();
                    StatusCode::NO_CONTENT
                }
            }),
        )
        .route("/error", post(|| async { StatusCode::SERVICE_UNAVAILABLE }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut cfg = NotificationConfig::default();
    let mut alert = EventAlert {
        kind: AlertKind::ThreeStarFactor,
        title: "result".into(),
        body: "test ✨".into(),
        timestamp_ms: 17,
    };
    alert.kind = AlertKind::ThreeStarFactor;
    cfg.notify_3star_factor = true;
    cfg.webhook_url = None;
    assert!(!WebhookNotifier::new(&cfg).send(&alert).await.unwrap());
    cfg.webhook_url = Some(format!("http://{addr}/events?source=test"));
    cfg.notify_3star_factor = false;
    assert!(!WebhookNotifier::new(&cfg).send(&alert).await.unwrap());
    assert!(rx.try_recv().is_err());
    cfg.notify_3star_factor = true;
    assert!(WebhookNotifier::new(&cfg).send(&alert).await.unwrap());
    assert_eq!(rx.try_recv().unwrap(), alert);
    assert!(rx.try_recv().is_err());
    cfg.webhook_url = Some(format!("http://{addr}/error"));
    assert!(WebhookNotifier::new(&cfg).send(&alert).await.unwrap_err().contains("503"));
    server.abort();
}

#[test]
fn club_audit_csv_neutralizes_formula_injection() {
    let mut audit = ClubFanAuditFlow::default();
    let stop = audit.decide(
        SceneId::ClubMembers,
        &[
            ("=SUM(A1)".into(), 100),
            (" +cmd".into(), 200),
            ("NormalUser".into(), 300),
        ],
        None,
        true,
    );
    assert_stop(stop);
    let csv = audit.to_csv();
    assert!(csv.contains("\"'=SUM(A1)\",100,\r\n"), "{csv}");
    assert!(csv.contains("\"' +cmd\",200,\r\n"), "{csv}");
    assert!(csv.contains("\"NormalUser\",300,\r\n"), "{csv}");
}
