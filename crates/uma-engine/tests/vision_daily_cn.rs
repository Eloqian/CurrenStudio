//! Native daily captures are local only. Replay the actual desktop observer
//! and executor against an inert device, without touching a live game.
use std::{
    env, fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use uma_core::{
    AppConfig, DailyTaskConfig, DeviceError, DeviceInfo, DevicePort, Frame, InputLease,
    ViewportMapper,
};
use uma_engine::{EngineService, SessionRunStatus, RuntimeResourcePaths};

#[derive(Default)]
struct Sink(Mutex<Vec<(i32, i32)>>, Mutex<Vec<(i32, i32)>>);

impl DevicePort for Sink {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "replay".into(),
            instance_index: 2,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        Err(DeviceError::NotConnected)
    }
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.0.lock().unwrap().push((x, y));
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, from: i32, _: i32, to: i32, _: u32) -> Result<(), DeviceError> {
        self.1.lock().unwrap().push((from, to));
        Ok(())
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        panic!("unexpected keypress")
    }
}

struct Replay {
    service: EngineService,
    sink: Arc<Sink>,
    directory: PathBuf,
    seq: u64,
    ledger: PathBuf,
    /// Expected on each page.
    swipes: Vec<(i32, i32)>,
}

impl Replay {
    fn new(name: &str, daily: DailyTaskConfig) -> Self {
        let data = PathBuf::from(env::var_os("CURREN_DATA_DIR").unwrap());
        let directory = PathBuf::from(env::var_os("CURREN_DAILY_FRAMES").unwrap());
        let service = EngineService::new(AppConfig {
            daily,
            ..Default::default()
        });
        let refs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
        service.attach_runtime_resources(RuntimeResourcePaths {
            ort_dll: Some(data.join("sidecars/onnxruntime.dll")),
            ocr_models: Some(data.join("ocr"))
        });
        assert!(service.snapshot().sidecars_ready.ocr_engine);
        service.attach_verified_vision_bundle(&refs).unwrap();
        let ledger = env::temp_dir().join(format!("daily-cn-{name}-{}.jsonl", std::process::id()));
        let sink = Arc::new(Sink::default());
        service.attach_device(sink.clone(), &ledger).unwrap();
        service.set_input_lease(InputLease::Auto);
        service.start_daily_suite(None).unwrap();
        Self {
            service,
            sink,
            directory,
            seq: 0,
            ledger,
            swipes: Vec::new(),
        }
    }

    fn step(&mut self, name: &str, ms: u64, stable: bool, expect: Option<(i32, i32)>) {
        let mut frame =
            uma_device::load_frame_png(&self.directory.join(format!("{name}.png"))).unwrap();
        assert_eq!((frame.width, frame.height), (720, 1280));
        self.seq += 1;
        frame.frame_id = self.seq;
        frame.captured_at_ms = ms;
        let mapper =
            ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes).unwrap();
        self.service
            .step_observed_frame(&frame, &mapper, stable, ms);
        let snapshot = self.service.snapshot();
        let actual = std::mem::take(&mut *self.sink.0.lock().unwrap());
        assert_eq!(
            actual,
            expect.into_iter().collect::<Vec<_>>(),
            "{name} {:?} {:?} {:?}",
            snapshot.run_status,
            snapshot.daily_progress,
            snapshot.game.map(|g| g.scene)
        );
        assert!(snapshot.active_consumable.is_none(), "{name}");
        assert_eq!(std::mem::take(&mut *self.sink.1.lock().unwrap()), self.swipes, "{name}");
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.ledger);
    }
}

fn off() -> DailyTaskConfig {
    DailyTaskConfig {
        team_trials: false,
        daily_races: false,
        legend_race: false,
        club_shoes: false,
        claim_presents: false, claim_missions: false,
        ..Default::default()
    }
}

#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn an_arena_entry_without_a_match_receipt_cannot_complete_the_daily_batch() {
    let mut replay = Replay::new(
        "incomplete",
        DailyTaskConfig {
            team_trials: true,
            daily_races: true,
            legend_race: true,
            limited_shop: true,
            free_gacha: true,
            club_shoes: true,
            ..off()
        },
    );
    replay.step("001-races-pre", 1000, true, Some((524, 1248)));
    // The completed badge covers the daily schedule only. The selected task is Team Trials.
    replay.step("check-1", 2200, true, Some((213, 923)));
    replay.step("check-9", 3400, true, Some((360, 845)));
    // Replay the same settled lobby past the daily watchdog deadline: no match result arrived.
    replay.step("check-9", 34_000, true, None);
    let snapshot = replay.service.snapshot();
    use uma_engine::{DailyTaskKind as K, DailyTaskStatus as Status};
    assert_eq!(snapshot.daily_progress.len(), 6);
    for task in snapshot.daily_progress {
        assert_eq!(task.consumed_count, 0, "{task:?}");
        match task.kind {
            K::TeamTrials => {
                assert_eq!(task.attempts, 3);
                assert_eq!(task.status, Status::Paused { reason: "daily no progress".into() });
            }
            K::ClubShoes => assert_eq!(task.status, Status::SkippedNoWork),
            _ => {
                assert_eq!(task.status, Status::Pending);
                assert_eq!(task.attempts, 0);
            }
        }
    }
    assert_eq!(
        snapshot.run_status,
        SessionRunStatus::paused("daily no progress")
    );
}

#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn paid_banner_never_becomes_a_free_claim() {
    use uma_core::SceneId;
    use uma_engine::DefaultFrameObserver;
    let data = PathBuf::from(env::var_os("CURREN_DATA_DIR").unwrap());
    let frames = PathBuf::from(env::var_os("CURREN_DAILY_FRAMES").unwrap());
    let service = EngineService::new(AppConfig::default());
    service.attach_runtime_resources(RuntimeResourcePaths {
        ort_dll: Some(data.join("sidecars/onnxruntime.dll")),
        ocr_models: Some(data.join("ocr"))
    });
    let refs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    service.load_vision_references_from_dir(&refs).unwrap();
    let observe = DefaultFrameObserver::load_layouts_from_dir(&refs)
        .unwrap()
        .attach(&service);
    {
        let (name, expected) = ("old-12", SceneId::GachaMain);
        let f = uma_device::load_frame_png(&frames.join(format!("{name}.png"))).unwrap();
        let map = ViewportMapper::from_size(f.width, f.height).unwrap();
        let scene = service.recognize_frame(&f, &map);
        assert_eq!(scene, expected);
        let c = observe(&f, &map, true, scene);
        let daily = c.daily.unwrap();
        assert!(daily.paid_retry_required, "{name} {daily:?}");
        assert!(daily.confirm_button.is_none() && c.parity.free_gacha.is_none());
        assert!(
            !c.daily_choices
                .iter()
                .flatten()
                .any(|(choice, _)| matches!(choice, uma_engine::daily_flow::DailyChoice::FreeDraw))
        );
    }
}

#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn menu_replay_through_runtime_stops_on_login_conflict() {
    let mut replay = Replay::new(
        "menu",
        DailyTaskConfig {
            daily_races: true,
            ..off()
        },
    );
    replay.step("001-races-pre", 1000, true, Some((524, 1248)));
    replay.step("001-races-01", 1450, false, None);
    replay.step("001-races-post", 4888, true, Some((204, 1078)));
    // Both pre-action captures still show the previous entry after its resend interval.
    replay.step("002-schedule-pre", 17383, true, Some((204, 1078)));
    replay.step("002-schedule-post", 21322, true, Some((214, 1003)));
    replay.step("003-daily-pre", 34759, true, Some((214, 1003)));
    replay.step("003-daily-post", 37554, true, None);
    assert_eq!(
        replay.service.snapshot().run_status,
        SessionRunStatus::paused("AccountTakeoverPaused")
    );
}

#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn empty_gift_box_does_not_complete_the_mission_check() {
    let mut replay = Replay::new(
        "missions",
        DailyTaskConfig {
            claim_presents: true, claim_missions: true,
            ..off()
        },
    );
    replay.step("001-races-pre", 1000, true, Some((652, 917)));
    replay.step("old-10", 2400, true, Some((202, 1183)));
    replay.step("old-10", 3900, true, None);
    replay.step("001-races-pre", 5200, true, Some((652, 816)));
    replay.step("old-11", 6600, true, Some((357, 1084)));
    replay.step("old-11", 8100, true, None);
}

#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn finished_schedule_requires_no_entry_or_tickets() {
    let mut replay = Replay::new(
        "empty",
        DailyTaskConfig {
            daily_races: true,
            ..off()
        },
    );
    replay.step("001-races-pre", 1000, true, Some((524, 1248)));
    replay.step("check-1", 1800, true, Some((204, 1078)));
    replay.step("check-2", 2400, true, Some((360, 1250)));
    replay.step("check-2", 3600, true, None);
    replay.step("check-4", 5200, true, None);
    let snapshot = replay.service.snapshot();
    assert_eq!(
        snapshot.daily_progress[0].status,
        uma_engine::DailyTaskStatus::SkippedNoTickets
    );
    assert_eq!(snapshot.run_status, SessionRunStatus::Complete);
}

#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn missions_only_skips_gift_box_on_three_tab_layout() {
    let mut replay = Replay::new(
        "main",
        DailyTaskConfig {
            claim_presents: false,
            claim_missions: true,
            ..off()
        },
    );
    replay.step("check-4", 1000, true, Some((652, 816)));
    replay.step("check-7", 2200, true, Some((357, 1084)));
    replay.step("check-7", 3300, true, None);
}

#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn choose_money_or_skill_points_on_the_same_ticket_page() {
    use uma_core::DailyRaceKind::{Money, Sp};
    for (kind, y, key) in [(Money, 660, "money"), (Sp, 802, "sp")] {
        let mut replay = Replay::new(
            key,
            DailyTaskConfig {
                daily_races: true,
                daily_race_kind: kind,
                ..off()
            },
        );
        replay.step("001-races-pre", 1000, true, Some((524, 1248)));
        replay.step("old-13", 2300, true, Some((204, 1078)));
        replay.step("old-15", 3700, true, Some((214, 1003)));
        replay.step("old-16", 4900, true, Some((310, y)));
        replay.step("old-16", 6100, true, None);
    }
}

/// The list as it opens: 高难 and 困难 in full, 普通 cut off at its ribbon, 简单 below the edge.
#[test]
#[ignore = "requires private CURREN_DAILY_FRAMES and CURREN_DATA_DIR"]
fn an_easier_race_is_looked_for_further_down_the_list() {
    for (difficulty, tap, swipes) in [
        (None, Some((146, 694)), vec![]),
        (Some(4), Some((146, 694)), vec![]),
        (Some(3), Some((146, 840)), vec![]),
        (Some(2), None, vec![(999, 640)]),
        (Some(1), None, vec![(999, 640)]),
    ] {
        let name = format!("level-{difficulty:?}");
        let mut replay = Replay::new(&name, DailyTaskConfig { daily_races: true, difficulty, ..off() });
        replay.swipes = swipes;
        replay.step("../live/r04-difficulty/frames/150610-289", 1000, true, tap);
    }
}
