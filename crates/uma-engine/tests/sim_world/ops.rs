use super::{harness::*, world::*};
use std::{fs, process::Command};
use uma_core::{SceneId::*, *};
use uma_engine::*;

fn relaunch(dir: &Scratch) {
    let exe = dir
        .0
        .join(format!("virtual-adb{}", std::env::consts::EXE_SUFFIX));
    let source = dir.0.join("fixture.rs");
    fs::write(&source,r#"
fn main(){
    let args:Vec<_>=std::env::args().skip(1).collect();
    assert_eq!(args,["-s","sim-device","shell","monkey","-p","sim.training","-c","android.intent.category.LAUNCHER","1"]);
    let path=std::env::current_exe().unwrap().with_extension("receipt");
    std::fs::write(path,b"launched").unwrap();
}"#).unwrap();
    let output = Command::new("rustc")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let session =
        uma_device::AdbDeviceSession::new(exe.clone(), "sim-device".into(), "sim.training".into())
            .unwrap();
    session.launch_game(ServerRegion::Jp).unwrap();
    assert_eq!(
        fs::read(exe.with_extension("receipt")).unwrap(),
        b"launched"
    );
}

async fn webhook() {
    use axum::{Json, Router, routing::post};
    use tokio::{
        net::TcpListener,
        sync::mpsc,
        time::{Duration, timeout},
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let (send, mut receive) = mpsc::channel(1);
    let app = Router::new().route(
        "/alert",
        post(move |Json(event): Json<EventAlert>| async move {
            send.send(event).await.unwrap();
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let cfg = NotificationConfig {
        webhook_url: Some(format!("http://{address}/alert")),
        notify_3star_factor: true,
        ..Default::default()
    };
    let notifier = WebhookNotifier::new(&cfg);
    let event = EventAlert {
        kind: AlertKind::ThreeStarFactor,
        title: "Factor result".into(),
        body: "Three-star blue factor".into(),
        timestamp_ms: 4001,
    };
    assert!(
        timeout(Duration::from_secs(5), notifier.send(&event))
            .await
            .unwrap()
            .unwrap()
    );
    assert_eq!(receive.try_recv().unwrap(), event);
    server.abort();
    let _ = server.await;
}

pub fn run(size: Size) -> Counts {
    use OpsDecision::*;
    let dir = Scratch::new();
    let cfg = OpsConfig {
        scheduled_break: ScheduledBreakConfig {
            enabled: true,
            start_hhmm: "23:30".into(),
            end_hhmm: "06:00".into(),
        },
        sleep_after_minutes: Some(1),
        network_retry_delay_secs: 4,
        auto_relaunch_game: true,
        ..Default::default()
    };
    let mut ops = OpsPolicyState::new(&cfg, 0);
    let mut steps = 0;
    for (clock, ms, scene, crash, expected) in [
        ("23:29", 0, Home, false, Continue),
        ("23:30", 1, Home, true, ScheduledBreak),
        ("00:00", 2, Home, true, ScheduledBreak),
        ("06:00", 3, Home, true, RelaunchGame),
        ("06:01", 4, Home, false, Continue),
        ("06:02", 5, DownloadPrompt, false, WaitForUpdate),
        (
            "06:03",
            100,
            ConnectionError,
            false,
            ReloginCooldown { remaining_ms: 4000 },
        ),
        (
            "06:03",
            4099,
            ConnectionError,
            false,
            ReloginCooldown { remaining_ms: 1 },
        ),
        ("06:03", 4100, ConnectionError, false, Relogin),
        ("06:05", 60003, Home, false, IdleSleep),
    ] {
        let decision = ops.decide(clock, ms, scene, crash).unwrap();
        assert_eq!(decision, expected);
        if decision == RelaunchGame {
            relaunch(&dir);
        }
        steps += 1;
    }
    ops.note_activity(60004);

    let profiles = ProfileStore::new(&dir.0);
    let mut profile = AppConfig {
        ops: cfg,
        ..Default::default()
    };
    profiles.save("morning", &profile).unwrap();
    assert_eq!(profiles.list().unwrap(), ["morning"]);
    profile.daily.free_gacha = true;
    profiles.save("morning", &profile).unwrap();
    assert!(profiles.load("morning").unwrap().daily.free_gacha);
    let bundle = profiles.export_bundle().unwrap();
    profiles.delete("morning").unwrap();
    assert!(profiles.list().unwrap().is_empty());
    profiles.import_bundle(&bundle).unwrap();
    assert_eq!(profiles.export_bundle().unwrap(), bundle);
    steps += 4;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(webhook());
    steps += 1;

    let mut s = Sim::new(size, ScenarioKind::Uaf, LimitedShop, &[("coins", 20)]);
    let v = s.view();
    let (x, y) = s.p(1);
    let a = ActionIntent::ConsumableTap {
        x,
        y,
        consumable: ConsumableKind::BuyShopItem,
        action_key: "sale".into(),
        reason: "buy book".into(),
    };
    s.world.state().encounter = Some(Encounter {
        hit: Gesture::Tap((x, y)),
        next: Home,
        navigation: None,
    });
    s.executor
        .execute(&s.authority, &v.game.identity, &v.screen, &a)
        .unwrap();
    assert!(matches!(
        s.executor
            .execute(&s.authority, &v.game.identity, &v.screen, &a),
        Err(ExecutionError::Ledger(LedgerError::PendingConflict { .. }))
    ));
    assert_eq!(
        s.world.state().trace,
        [RecordedInput {
            scene: LimitedShop,
            turn: 1,
            gesture: Gesture::Tap((x, y))
        }]
    );
    let tx = s.executor.ledger().active().unwrap().tx_id;
    assert!(matches!(
        s.executor
            .reconcile(&s.authority, &v.game.identity, tx, "unchanged"),
        Err(ExecutionError::UnverifiedReceipt)
    ));
    let old = s.proposal();
    let after = s.authority.commit(old.clone()).unwrap();
    assert_eq!((s.n("coins"), s.n("books")), (5, 1));
    s.executor
        .reconcile(&s.authority, &after.identity, tx, "5 coins and one book")
        .unwrap();
    s.authority.switch_source(StateSource::None);
    s.authority.switch_source(StateSource::Vision);
    assert!(matches!(
        s.authority.commit(old),
        Err(CommitError::StaleEpoch { .. })
    ));
    steps += 5;
    s.world.state().encounter = Some(Encounter {
        hit: Gesture::Key(4),
        next: TitleStart,
        navigation: Some(vec![]),
    });
    s.world.press_key(4).unwrap();
    assert_eq!(
        s.world.state().trace[1],
        RecordedInput {
            scene: Home,
            turn: 1,
            gesture: Gesture::Key(4)
        }
    );
    Counts {
        steps: steps + 1,
        gestures: s.counts().gestures,
    }
}
