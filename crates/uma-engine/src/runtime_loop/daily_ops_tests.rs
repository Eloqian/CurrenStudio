//! What the operations gate, the watchdog and the end of a run do to the daily tasks, on picture time.
use super::{recovery::PackageNotForeground, *};
use crate::{DailyTaskKind, DailyTaskStatus, ObservedControls, OwnedDailyObservation, daily_flow::WAIT_DAILY_DEFERRED};
use crate::SessionRunStatus::{Complete, Running};
use std::sync::atomic::AtomicUsize;
use uma_core::{DailyTaskConfig, DeviceError, DeviceInfo, DevicePort, PixelFormat, TerminalAction};

/// Eight in the morning in China, so no break of these tests crosses the day.
const START: u64 = 1_800_000_000_000 / 86_400_000 * 86_400_000;
const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;

#[derive(Default)]
struct App { taps: AtomicUsize, launches: AtomicUsize, closed: AtomicUsize, target: bool }

impl DevicePort for App {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo { backend: "mock".into(), instance_index: 2, display_id: 0, dll_path: None, dll_sha256: None }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> { Err(DeviceError::NotConnected) }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> { Ok(()) }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> { unreachable!() }
    fn relaunch_app(&self, _: &str) -> Result<(), DeviceError> {
        self.launches.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn verified_close_target(&self) -> Option<(i32, String, i32)> {
        self.target.then(|| (2, "org.example.game".into(), 0))
    }
    fn close_connected_app(&self) -> Result<(), DeviceError> {
        self.closed.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

struct Run { svc: EngineService, app: Arc<App>, dir: std::path::PathBuf, now: u64, id: u64 }

impl Drop for Run {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); }
}

fn config(auto: bool) -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.ops.auto_relaunch_game = auto;
    cfg
}

/// A rest of ten minutes that starts one minute after START.
fn resting(auto: bool) -> AppConfig {
    let mut cfg = config(auto);
    cfg.ops.scheduled_break = uma_core::ScheduledBreakConfig {
        enabled: true, start_hhmm: "08:01".into(), end_hhmm: "08:11".into(),
    };
    cfg
}

impl Run {
    fn new(cfg: AppConfig) -> Self { Self::with(cfg, false) }

    fn with(cfg: AppConfig, target: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir()
            .join(format!("uma-daily-ops-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let svc = EngineService::new(cfg);
        let app = Arc::new(App { target, ..Default::default() });
        svc.attach_device(app.clone(), &dir.join("ledger.jsonl")).unwrap();
        svc.set_input_lease(InputLease::Auto);
        svc.runtime.lock().unwrap().recovery.bind_app("org.example.game", 0);
        Self { svc, app, dir, now: START, id: 0 }
    }

    /// Recovery, the breaks and the watchdog run on picture time from here on.
    fn injected(self) -> Self {
        let mut rt = self.svc.runtime.lock().unwrap();
        rt.recovery.use_injected_time();
        rt.ops.use_injected_time();
        rt.router.resume(START);
        drop(rt);
        self
    }

    fn daily(cfg: AppConfig, tasks: DailyTaskConfig) -> Self {
        let run = Self::new(cfg);
        run.svc.start_daily_suite(Some(tasks)).unwrap();
        run.injected()
    }

    /// Every picture differs, as a page with a moving character does.
    fn show(&mut self, after_ms: u64, scene: SceneId, controls: ObservedControls) -> ActionIntent {
        self.show_part(after_ms, (scene, None), controls)
    }

    fn show_part(&mut self, after_ms: u64, scene: (SceneId, Option<u16>), controls: ObservedControls) -> ActionIntent {
        self.now += after_ms;
        self.id += 1;
        self.svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
        let mut bytes = vec![40u8; 90 * 160 * 4];
        bytes.iter_mut().enumerate().for_each(|(i, b)| *b = b.wrapping_add((self.id as usize * (1 + i / 4096)) as u8));
        let frame = Frame {
            frame_id: self.id, captured_at_ms: self.now, width: 90, height: 160, format: PixelFormat::Rgba8, bytes: bytes.into(),
        };
        self.svc.runtime_bridge().step_observation_with_hint(
            &frame, &ViewportMapper::from_size(90, 160).unwrap(), true, None, self.now, Some(scene));
        self.svc.snapshot().latest_flow_intent.unwrap()
    }

    fn page(&mut self, after_ms: u64, scene: SceneId, daily: OwnedDailyObservation) -> ActionIntent {
        let daily = Some(OwnedDailyObservation { scene, stable: true, ..daily });
        self.show(after_ms, scene, ObservedControls { daily, ..Default::default() })
    }

    /// Home with the way to the races.
    fn home(&mut self, after_ms: u64) -> ActionIntent {
        self.page(after_ms, SceneId::Home, OwnedDailyObservation { primary_action: Some((45, 150)), ..Default::default() })
    }

    /// A race page on which nothing can be read but its tickets.
    fn stuck(&mut self, after_ms: u64) -> ActionIntent {
        self.page(after_ms, SceneId::DailyRace, OwnedDailyObservation { tickets_remaining: Some(3), ..Default::default() })
    }

    fn lobby(&mut self, after_ms: u64) -> ActionIntent {
        self.show(after_ms, SceneId::CultivationLobby, ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation {
                turn: Some(30), vital_pct: Some(75.), mood: Some(3), skill_pt: Some(150),
                five_status: [180, 138, 204, 102, 117].map(Some), ..Default::default()
            }),
            illness: Some(false),
            training_entry: Some((20, 140)),
            ..Default::default()
        })
    }

    fn status(&self) -> SessionRunStatus { self.svc.snapshot().run_status }
    fn code(&self) -> String {
        serde_json::to_value(self.status()).unwrap()["reason_code"].as_str().unwrap_or_default().into()
    }
    fn task(&self) -> DailyTaskStatus { self.svc.snapshot().daily_progress[0].status.clone() }
    fn taps(&self) -> usize { self.app.taps.load(Ordering::Relaxed) }
    fn launches(&self) -> usize { self.app.launches.load(Ordering::Relaxed) }
}

fn races() -> DailyTaskConfig { DailyTaskConfig { daily_races: true, ..Default::default() } }

#[test]
fn stopping_a_daily_task_keeps_its_progress_without_hiding_the_next_career() {
    for deferred in [false, true] {
        let mut run = Run::daily(config(true), if deferred { races() } else {
            DailyTaskConfig { club_shoes: true, club_request_shoes: true, club_request_shoe_type: Some(1), ..Default::default() }
        });
        if deferred {
            for _ in 0..12 {
                run.page(SECOND, SceneId::DailyRace, OwnedDailyObservation { home_button: Some((45, 150)), ..Default::default() });
            }
            assert!(matches!(run.task(), DailyTaskStatus::Deferred { .. }));
        } else {
            run.page(100, SceneId::Home, OwnedDailyObservation {
                task_entry: Some((DailyTaskKind::ClubShoes, (45, 101))), ..Default::default()
            });
            run.show(450, SceneId::ClubHall, ObservedControls {
                daily: Some(OwnedDailyObservation { scene: SceneId::ClubHall, stable: true, ..Default::default() }),
                daily_choices: Some(vec![
                    (crate::daily_flow::DailyChoice::Club(crate::ClubEvidence::Member { active_request: None, cooldown_ms: None }), (0, 0)),
                    (crate::daily_flow::DailyChoice::Club(crate::ClubEvidence::RequestMenu), (41, 110)),
                ]), ..Default::default()
            });
            assert_eq!(run.task(), DailyTaskStatus::Active);
        }
        let before = run.svc.snapshot();
        assert!(before.daily_active);
        run.svc.try_set_run_status(SessionRunStatus::Idle).unwrap();
        run.svc.try_set_run_status(Running).unwrap();
        run.lobby(SECOND);
        let next = run.svc.snapshot();
        assert!(!next.daily_active);
        assert_eq!(next.daily_progress, before.daily_progress);
        assert_eq!(next.game.unwrap().valid_turn(), Some(30));
    }
}

fn waits(intent: &ActionIntent, text: &str) -> bool {
    matches!(intent, ActionIntent::Wait { reason, .. } if reason == text)
}

#[test]
fn a_task_that_was_put_off_is_no_stall_and_is_tried_again_when_due() {
    for auto in [false, true] {
        let mut run = Run::daily(config(auto), races());
        // A career played before leaves its last state behind.
        run.svc.committer.write().unwrap().commit(vision_proposal()).unwrap();
        for _ in 0..12 {
            run.page(SECOND, SceneId::DailyRace, OwnedDailyObservation { home_button: Some((45, 150)), ..Default::default() });
        }
        let DailyTaskStatus::Deferred { due_ms, .. } = run.task() else { panic!("{:?}", run.task()) };
        assert!(due_ms > run.now + 19 * MINUTE);
        while run.now + 5 * SECOND < due_ms {
            let intent = run.home(5 * SECOND);
            assert!(waits(&intent, WAIT_DAILY_DEFERRED), "{auto} {intent:?}");
        }
        let taps = run.taps();
        assert!(matches!(run.home(5 * SECOND), ActionIntent::Tap { .. }));
        assert_eq!((run.taps(), run.launches(), run.status()), (taps + 1, 0, Running));
    }
}

fn vision_proposal() -> crate::StateProposal {
    crate::StateProposal { source_epoch: uma_core::SourceEpoch(1), ..crate::runtime_tests::proposal("earlier") }
}

#[test]
fn a_notice_over_home_is_closed_while_a_task_is_put_off() {
    let mut run = Run::daily(config(true), races());
    for _ in 0..12 {
        run.page(SECOND, SceneId::DailyRace, OwnedDailyObservation { home_button: Some((45, 150)), ..Default::default() });
    }
    assert!(waits(&run.home(SECOND), WAIT_DAILY_DEFERRED));
    let notice = run.page(SECOND, SceneId::SystemModal, OwnedDailyObservation { dismiss_modal: Some((45, 100)), ..Default::default() });
    assert!(matches!(notice, ActionIntent::Tap { x: 45, y: 100, .. }), "{notice:?}");
    assert!(waits(&run.home(SECOND), WAIT_DAILY_DEFERRED));
    assert!(run.svc.snapshot().daily_active);
}

#[test]
fn a_rest_in_the_middle_of_a_daily_task_ends_by_itself() {
    for auto in [false, true] {
        let mut run = Run::daily(resting(auto), races());
        assert!(matches!(run.home(50 * SECOND), ActionIntent::Tap { .. }));
        for _ in 0..60 {
            let intent = run.home(10 * SECOND);
            assert!(waits(&intent, "ScheduledBreak"), "{intent:?}");
        }
        let taps = run.taps();
        // The page answers the tap from before the rest a moment later.
        let intent = run.home(10 * SECOND);
        assert!(matches!(intent, ActionIntent::Tap { .. }), "{auto} {intent:?}");
        assert_eq!((run.taps(), run.launches(), run.status()), (taps + 1, 0, Running));
        // Only the time of the rest does not count.
        for _ in 0..4 { run.stuck(5 * SECOND); }
        assert_eq!(run.status(), Running);
    }
}

#[test]
fn a_periodic_rest_takes_nothing_from_the_time_of_the_daily_tasks() {
    let mut cfg = config(false);
    cfg.ops.periodic_break = uma_core::PeriodicBreakConfig { enabled: true, run_minutes: 1, rest_minutes: 40 };
    let mut run = Run::daily(cfg, races());
    run.svc.runtime.lock().unwrap().ops = crate::OpsPolicyState::new(&run.svc.config_snapshot().ops, START);
    run.stuck(45 * SECOND);
    run.stuck(10 * SECOND);
    for _ in 0..80 { assert!(waits(&run.stuck(30 * SECOND), "ScheduledBreak")); }
    run.stuck(6 * SECOND);
    assert_eq!(run.status(), Running, "{:?}", run.task());
}

#[test]
fn a_rest_on_a_career_page_is_no_stall() {
    for auto in [false, true] {
        let run = Run::new(resting(auto));
        run.svc.try_set_run_status(Running).unwrap();
        let mut run = run.injected();
        run.lobby(40 * SECOND);
        run.lobby(10 * SECOND);
        assert_eq!(run.status(), Running);
        for _ in 0..60 {
            let intent = run.lobby(10 * SECOND);
            assert!(waits(&intent, "ScheduledBreak"), "{intent:?}");
        }
        let taps = run.taps();
        for _ in 0..3 { run.lobby(5 * SECOND); }
        assert_eq!((run.launches(), run.status()), (0, Running), "{auto}");
        assert!(run.taps() > taps, "{:?}", run.svc.snapshot().latest_flow_intent);
    }
}

#[test]
fn a_training_shown_before_a_rest_is_looked_at_anew() {
    let run = Run::new(resting(false));
    run.svc.try_set_run_status(Running).unwrap();
    let mut run = run.injected();
    run.lobby(59 * SECOND);
    let slot = |run: &Run| run.svc.runtime.lock().unwrap().vision_sweeper.pending_target_slot();
    let game = run.svc.snapshot().game.unwrap();
    let preview = crate::scenarios::tap((20, 130), "preview training slot 1");
    run.svc.runtime.lock().unwrap().vision_sweeper.note_dispatched(run.id, run.now, &game, &preview);
    assert_eq!(slot(&run), Some(1));
    assert!(waits(&run.lobby(SECOND), "ScheduledBreak"));
    assert_eq!(slot(&run), None);
}

#[test]
fn a_stuck_daily_page_restarts_the_game_once_for_each_task() {
    let mut run = Run::daily(config(true), races());
    for _ in 0..7 { run.stuck(5 * SECOND); }
    assert_eq!((run.launches(), run.status()), (1, Running));
    // The recorded start of the game: first logo after 16 s, title 9 s later, Home 29 s after that.
    run.show(8 * SECOND, SceneId::Unknown, Default::default());
    for (after, scene) in [(8, SceneId::StartupLogo), (9, SceneId::TitleStart), (15, SceneId::TitleStart), (14, SceneId::TitleStart)] {
        let start = OwnedDailyObservation { primary_action: Some((45, 80)), ..Default::default() };
        assert!(matches!(run.page(after * SECOND, scene, start), ActionIntent::Tap { .. }), "{scene:?}");
    }
    assert!(matches!(run.home(SECOND), ActionIntent::Tap { .. }));
    assert_eq!((run.launches(), run.status()), (1, Running));
    for _ in 0..8 { run.stuck(5 * SECOND); }
    assert_eq!((run.launches(), run.code()), (1, "daily_no_progress".into()));
}

#[test]
fn a_maintenance_of_hours_takes_nothing_from_the_daily_tasks() {
    const DOWN: u16 = 0xF800 + uma_vision::universal_modal::SERVER_DOWN_TAG;
    for auto in [false, true] {
        let mut run = Run::daily(config(auto), races());
        run.home(SECOND);
        let dialog = || ObservedControls { continue_button: Some((45, 104)), ..Default::default() };
        for round in 0..12 * 6 {
            let logins = run.taps();
            while run.taps() == logins {
                let intent = run.show_part(30 * SECOND, (SceneId::ConnectionError, Some(DOWN)), dialog());
                assert!(waits(&intent, crate::WAIT_SERVER_MAINTENANCE) || run.taps() > logins, "{round} {intent:?} {:?}", run.task());
            }
            // The recorded times of a start, and the title page can swallow a touch.
            for after in [9, 15, 14] {
                let start = OwnedDailyObservation { primary_action: Some((45, 80)), ..Default::default() };
                let tap = run.page(after * SECOND, SceneId::TitleStart, start);
                assert!(matches!(tap, ActionIntent::Tap { .. }), "{round} {tap:?} {:?}", run.task());
            }
            run.show(10 * SECOND, SceneId::Unknown, Default::default());
            assert_eq!((run.status(), run.launches()), (Running, 0), "{round} {:?}", run.task());
        }
        // The servers are back, and the same task goes on with its own time.
        run.home(10 * SECOND);
        let tap = run.home(3 * SECOND);
        assert!(matches!(tap, ActionIntent::Tap { x: 45, y: 150, .. }), "{tap:?}");
        assert_eq!((run.status(), run.launches()), (Running, 0));
    }
}

#[test]
fn a_stuck_daily_page_pauses_when_nothing_may_be_restarted() {
    let mut run = Run::daily(config(false), races());
    for _ in 0..7 { run.stuck(5 * SECOND); }
    assert_eq!((run.launches(), run.code()), (0, "daily_no_progress".into()));
}

#[test]
fn a_choice_made_before_the_game_was_reopened_is_made_again() {
    use crate::daily_flow::{DailyChoice, DailyControls};
    let mut runner = crate::DailyRunner::new(&races());
    let obs = DailyObservation { scene: SceneId::DailyRace, stable: true, tickets_remaining: Some(3), ..Default::default() };
    let choices = [(DailyChoice::Race(uma_core::DailyRaceKind::Money), (310, 660))];
    let controls = DailyControls { choices: Some(&choices), ..Default::default() };
    let tap = runner.decide_at(1, &obs, &controls, &Default::default());
    runner.note_dispatched(&tap);
    assert!(matches!(runner.decide_at(2, &obs, &controls, &Default::default()), ActionIntent::Wait { .. }));
    runner.note_relaunched();
    assert_eq!(runner.decide_at(3, &obs, &controls, &Default::default()), tap);
    assert_eq!(runner.active_task(), Some(DailyTaskKind::DailyRaces));
}

#[test]
fn a_closed_game_does_not_use_up_the_restart_of_a_stuck_page() {
    let mut run = Run::daily(config(true), races());
    run.stuck(5 * SECOND);
    assert!(run.svc.runtime.lock().unwrap().recovery.signal_fault(PackageNotForeground(run.id + 1)));
    run.show(SECOND, SceneId::Unknown, Default::default());
    assert_eq!((run.launches(), run.status()), (1, Running));
    run.page(50 * SECOND, SceneId::StartupLogo, Default::default());
    run.home(SECOND);
    for _ in 0..7 { run.stuck(5 * SECOND); }
    assert_eq!((run.launches(), run.status()), (2, Running));
}

/// Everything is done as soon as the race page shows no ticket.
fn finish(run: &mut Run) -> ActionIntent {
    run.page(SECOND, SceneId::DailyRace, OwnedDailyObservation { tickets_remaining: Some(0), ..Default::default() });
    run.home(SECOND)
}

#[test]
fn the_game_is_closed_after_the_daily_tasks_too() {
    for (action, target, closed, status) in [
        (TerminalAction::CloseApp, true, 1, Complete),
        (TerminalAction::KeepOpen, true, 0, Complete),
        (TerminalAction::CloseApp, false, 0, SessionRunStatus::paused("post-run pause (CloseUnauthorized)")),
    ] {
        let mut cfg = config(true);
        cfg.ops.post_run.action = action;
        let mut run = Run::with(cfg, target);
        // A second run on the same day ends the same way.
        for round in 1..=2 {
            if status != Complete && round == 2 { break; }
            run.svc.reset_daily_suite().unwrap();
            run.svc.start_daily_suite(Some(races())).unwrap();
            let end = finish(&mut run);
            assert!(matches!(&end, ActionIntent::Stop { reason } if status != Complete || reason == "daily suite complete"), "{end:?}");
            assert_eq!((run.app.closed.load(Ordering::Relaxed), run.status()), (closed * round, status.clone()));
        }
    }
}

#[test]
fn a_closed_arena_does_not_hold_up_the_career_that_follows() {
    use crate::{ArenaEvidence, daily_flow::DailyChoice};
    let mut run = Run::new(config(true));
    let arena = DailyTaskConfig { team_trials: true, daily_races: false, ..races() };
    run.svc.start_daily_then_career(Some(arena)).unwrap();
    let daily = OwnedDailyObservation { scene: SceneId::TeamTrials, stable: true, rp_remaining: Some(5), ..Default::default() };
    run.show(SECOND, SceneId::TeamTrials, ObservedControls {
        daily: Some(daily),
        daily_choices: Some(vec![(DailyChoice::Arena(ArenaEvidence::Closed), (0, 0))]),
        ..Default::default()
    });
    assert_eq!(run.svc.snapshot().daily_progress[0].status, DailyTaskStatus::SkippedClosed);
    let handover = run.home(SECOND);
    assert!(waits(&handover, "daily suite complete, reobserve Home for career"), "{handover:?}");
    assert_eq!(run.status(), Running);
}

#[test]
fn careers_after_the_daily_tasks_are_a_new_batch() {
    let mut cfg = config(true);
    cfg.policy.max_runs = 1;
    let mut run = Run::new(cfg);
    // An earlier batch of this session that ended by itself.
    run.svc.try_set_run_status(Running).unwrap();
    let next = || ObservedControls { continue_button: Some((45, 120)), ..Default::default() };
    run.show_part(SECOND, (SceneId::RaceResult, Some(0xF001)), next());
    run.show(SECOND, SceneId::Home, Default::default());
    assert_eq!(run.status(), Complete, "{:?}", run.svc.snapshot().latest_flow_intent);
    run.svc.start_daily_then_career(Some(races())).unwrap();
    let handover = finish(&mut run);
    assert!(waits(&handover, "daily suite complete, reobserve Home for career"), "{handover:?}");
    let next = run.show(SECOND, SceneId::Home, next());
    assert!(matches!(next, ActionIntent::Tap { x: 45, y: 120, .. }), "{next:?}");
    assert_eq!(run.status(), Running);
}
