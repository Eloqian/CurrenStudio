//! 24 December, replayed on picture time: the sound output of the emulator hung, the game closed,
//! and every new start of it stood still on its first picture until the emulator was restarted.
use super::{recovery::PackageNotForeground, *};
use crate::{ObservedControls, SessionRunStatus::Running};
use std::sync::{OnceLock, atomic::{AtomicBool, AtomicUsize}, mpsc};
use std::time::{Duration, Instant};
use uma_core::{ConsumableKind, DeviceError, DeviceInfo, DevicePort, PixelFormat};
use uma_vision::VisionTurnObservation;

type Act = fn(&EngineService);
type Restart = Box<dyn Fn(&dyn Fn() -> bool) -> Result<(), DeviceError> + Send + Sync>;

#[derive(Default)]
struct Vm {
    /// How this emulator restarts. Without it the device cannot restart one.
    restart: OnceLock<Restart>,
    restarts: AtomicUsize,
    launches: AtomicUsize,
    taps: AtomicUsize,
    /// Set once the launcher of the restarted emulator shows.
    up: AtomicBool,
    pictures: AtomicU64,
}

impl DevicePort for Vm {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo { backend: "mock".into(), instance_index: 2, display_id: 0, dll_path: None, dll_sha256: None }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        if !self.up.load(Ordering::Relaxed) { return Err(DeviceError::NotConnected); }
        Ok(picture(1 + self.pictures.fetch_add(1, Ordering::Relaxed), 1, 32))
    }
    fn capture_frame_with_trust(&self) -> Result<(Frame, bool), DeviceError> {
        self.capture_frame().map(|launcher| (launcher, false))
    }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> { unreachable!() }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> { unreachable!() }
    fn relaunch_app(&self, _: &str) -> Result<(), DeviceError> {
        self.launches.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn restarts_emulator(&self) -> bool { self.restart.get().is_some() }
    fn restart_emulator(&self, wanted: &dyn Fn() -> bool) -> Result<(), DeviceError> {
        self.restarts.fetch_add(1, Ordering::Relaxed);
        self.restart.get().expect("offered")(wanted)
    }
}

fn picture(frame_id: u64, now: u64, shade: u8) -> Frame {
    Frame {
        frame_id, captured_at_ms: now, width: 90, height: 160,
        format: PixelFormat::Rgba8, bytes: vec![shade; 90 * 160 * 4].into(),
    }
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

struct Game { svc: EngineService, vm: Arc<Vm>, dir: std::path::PathBuf, now: u64, id: u64 }

impl Drop for Game {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); }
}

impl Game {
    fn new(restart: Option<Restart>) -> Self { Self::with(restart, AppConfig::default()) }

    fn with(restart: Option<Restart>, cfg: AppConfig) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir()
            .join(format!("uma-emulator-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let svc = EngineService::new(cfg);
        let vm = Arc::new(Vm::default());
        if let Some(restart) = restart { let _ = vm.restart.set(restart); }
        svc.attach_device(vm.clone(), &dir.join("ledger.jsonl")).unwrap();
        svc.set_input_lease(InputLease::Auto);
        {
            let mut rt = svc.runtime.lock().unwrap();
            rt.recovery.bind_app("org.example.game", 0);
            rt.recovery.bind_emulator(vm.restarts_emulator());
        }
        let game = Self { svc, vm, dir, now: 0, id: 0 };
        game.start();
        game
    }

    /// Started or resumed by the player, on picture time.
    fn start(&self) {
        self.svc.try_set_run_status(Running).unwrap();
        let mut rt = self.svc.runtime.lock().unwrap();
        rt.recovery.use_injected_time();
        rt.ops.use_injected_time();
    }

    fn show(&mut self, after_ms: u64, scene: SceneId, stable: bool, controls: ObservedControls) {
        self.now += after_ms;
        self.id += 1;
        self.svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
        // Every page stands still, and every page looks different.
        let frame = picture(self.id, self.now, 40 + scene as u8);
        self.svc.runtime_bridge().step_observation_with_hint(
            &frame, &ViewportMapper::from_size(90, 160).unwrap(), stable, None, self.now, Some((scene, None)));
    }

    fn lobby(&mut self, turn: u16) {
        self.show(1_000, SceneId::CultivationLobby, true, ObservedControls {
            hud_turn: Some(VisionTurnObservation {
                turn: Some(turn), vital_pct: Some(75.), mood: Some(3), skill_pt: Some(150),
                five_status: [180, 138, 204, 102, 117].map(Some), ..Default::default()
            }),
            ..Default::default()
        });
    }

    /// The launcher shows instead of the game.
    fn closed(&mut self, after_ms: u64) {
        assert!(self.svc.runtime.lock().unwrap().recovery.signal_fault(PackageNotForeground(self.id + 1)));
        self.show(after_ms, SceneId::Unknown, false, Default::default());
    }

    /// The first picture of the game, which nothing on it names, until the watchdog has had enough.
    fn stands_still(&mut self) {
        let (launches, restarts, since) = (self.launches(), self.restarts(), self.now);
        loop {
            self.show(1_000, SceneId::Unknown, true, Default::default());
            let state = self.svc.snapshot();
            let emulator = matches!(&state.latest_flow_intent,
                Some(ActionIntent::Wait { reason, .. }) if reason == "restart the emulator");
            if emulator {
                wait_until("the restart starts", || self.restarts() == restarts + 1);
            }
            if emulator || self.launches() > launches || state.run_status != Running { break; }
        }
        let waited = self.now - since;
        assert!((88_000..=92_000).contains(&waited), "{waited}");
    }

    /// The game closes and does not start again, whatever is done with the app.
    fn hangs(&mut self) {
        let launches = self.launches();
        self.closed(50_000);
        assert_eq!(self.launches(), launches + 1);
        self.stands_still();
        assert_eq!((self.launches(), self.status()), (launches + 2, Running));
        self.stands_still();
        assert_eq!(self.launches(), launches + 2);
    }

    fn spend(&self, consumable: ConsumableKind, key: &str) {
        let authority = self.svc.committer.read().unwrap();
        let screen = ScreenSnapshot { frame_id: self.id, scene: SceneId::Training, confidence: 1., stable: true };
        let intent = ActionIntent::ConsumableTap { x: 1, y: 2, consumable, action_key: key.into(), reason: key.into() };
        self.svc.executor.lock().unwrap().as_mut().unwrap()
            .execute(&authority, &authority.latest().unwrap().identity, &screen, &intent).unwrap();
    }

    fn launches(&self) -> usize { self.vm.launches.load(Ordering::Relaxed) }
    fn restarts(&self) -> usize { self.vm.restarts.load(Ordering::Relaxed) }
    fn restarting(&self) -> bool { self.svc.runtime.lock().unwrap().recovery.emulator_restarting() }
    fn restarted(&self) { wait_until("the restart ends", || !self.restarting()); }
    // The state every client asks for. It needs the frame step.
    fn status(&self) -> SessionRunStatus { self.svc.snapshot().run_status }
    fn pause_code(&self) -> String {
        serde_json::to_value(self.status()).unwrap()["reason_code"].as_str().unwrap_or_default().into()
    }
}

/// Goes on once the test says how it ended.
fn gated() -> (mpsc::Sender<Result<(), DeviceError>>, Option<Restart>) {
    let (end, ended) = mpsc::channel();
    let ended = Mutex::new(ended);
    (end, Some(Box::new(move |wanted| { assert!(wanted()); ended.lock().unwrap().recv().unwrap() })))
}

#[test]
fn a_game_that_never_starts_gets_a_new_emulator_and_the_career_goes_on() {
    let (end, restart) = gated();
    let mut game = Game::new(restart);
    game.lobby(61);
    let run = game.svc.snapshot().game.unwrap().identity.run_id;
    game.spend(ConsumableKind::CommitTraining, "turn-61-action-0");
    game.hangs();
    assert_eq!((game.restarts(), game.status()), (1, Running));
    // The frame loop and the control interface answer while the emulator is away.
    assert!(game.restarting() && game.svc.frame_step.try_lock().is_ok());
    game.svc.update_config(game.svc.config_snapshot()).unwrap();
    assert!(game.restarting(), "saved settings change nothing");
    end.send(Ok(())).unwrap();
    game.restarted();
    assert_eq!((game.launches(), game.status()), (2, Running));

    // The emulator shows its launcher, and the game is opened like any closed game.
    game.closed(1_000);
    assert_eq!(game.launches(), 3);
    let taps = game.vm.taps.load(Ordering::Relaxed);
    game.show(8_000, SceneId::Unknown, true, Default::default());
    game.show(2_000, SceneId::TitleStart, true, ObservedControls { continue_button: Some((45, 120)), ..Default::default() });
    assert_eq!(game.vm.taps.load(Ordering::Relaxed), taps + 1, "{:?}", game.svc.snapshot().latest_flow_intent);
    assert!(game.svc.snapshot().active_consumable.is_some());
    game.lobby(61);
    let now = game.svc.snapshot();
    assert_eq!((now.run_status, now.game.unwrap().identity.run_id), (Running, run));
    assert!(now.active_consumable.is_none(), "the page settles the training");
    assert_eq!((game.launches(), game.restarts()), (3, 1));
}

#[test]
fn restart_recovery_detaches_the_shop_before_the_first_emulator_frame() {
    use crate::vision_skill_shop::SkillVisitPhase;
    let (end, restart) = gated();
    let mut game = Game::new(restart);
    game.lobby(60);
    game.show(1_000, SceneId::SkillPurchase, true, Default::default());
    let phase = || game.svc.runtime.lock().unwrap().vision_skill_shop.visit_phase();
    assert_eq!(phase(), SkillVisitPhase::MidCareer);

    // The emulator can reopen the game directly, without a launch from its desktop.
    assert!(game.svc.runtime_bridge().restart_lost_emulator(92_000));
    wait_until("emulator restart", || game.restarts() == 1);
    let during = phase();
    end.send(Ok(())).unwrap();
    game.restarted();
    assert_eq!(during, SkillVisitPhase::Unknown);
    assert_eq!(phase(), SkillVisitPhase::Unknown);
    assert_eq!((game.launches(), game.status()), (0, Running));
}

#[test]
fn one_stall_gets_one_emulator_restart() {
    let mut game = Game::new(Some(Box::new(|_| Ok(()))));
    game.lobby(61);
    game.hangs();
    game.restarted();
    assert_eq!(game.restarts(), 1);
    game.closed(1_000);
    game.stands_still();
    assert_eq!((game.restarts(), game.launches(), game.pause_code()), (1, 3, "watchdog_stall".into()));
}

#[test]
fn a_run_has_three_and_the_next_start_by_the_player_has_its_own() {
    let mut game = Game::new(Some(Box::new(|_| Ok(()))));
    for turn in 1..=4 {
        game.lobby(turn);
        game.hangs();
        game.restarted();
        assert_eq!((game.restarts(), game.status() == Running), (turn.min(3).into(), turn < 4), "{turn}");
    }
    assert_eq!(game.pause_code(), "watchdog_stall");
    game.start();
    game.lobby(5);
    game.hangs();
    assert_eq!((game.restarts(), game.status()), (4, Running));
}

#[test]
fn a_known_page_between_two_stalls_keeps_the_emulator() {
    let mut game = Game::new(Some(Box::new(|_| Ok(()))));
    game.lobby(61);
    game.closed(50_000);
    game.stands_still();
    game.show(1_000, SceneId::TitleStart, true, Default::default());
    // The same picture now follows a page, so it is another stall with its own restart of the game.
    game.stands_still();
    assert_eq!((game.launches(), game.restarts(), game.status()), (3, 0, Running));
    // The logos come before anything has started.
    game.show(1_000, SceneId::StartupLogo, true, Default::default());
    game.stands_still();
    assert_eq!((game.launches(), game.restarts()), (3, 1));
}

#[test]
fn a_tool_gets_the_same_help() {
    let mut game = Game::new(Some(Box::new(|_| Ok(()))));
    game.svc.try_set_run_status(SessionRunStatus::Idle).unwrap();
    game.svc.control_tool("story").unwrap();
    {
        let mut rt = game.svc.runtime.lock().unwrap();
        rt.recovery.use_injected_time();
        rt.ops.use_injected_time();
    }
    game.show(1_000, SceneId::Home, true, Default::default());
    game.hangs();
    assert_eq!((game.restarts(), game.status()), (1, Running));
}

#[test]
fn a_failed_restart_pauses_with_its_own_code() {
    let (end, restart) = gated();
    let mut game = Game::new(restart);
    game.lobby(61);
    game.hangs();
    end.send(Err(DeviceError::Io("shutdown not finished after 120s".into()))).unwrap();
    game.restarted();
    wait_until("the pause", || game.status() != Running);
    assert_eq!(game.pause_code(), "emulator_restart_failed");
    assert!(matches!(game.status(), SessionRunStatus::Paused { reason, .. } if reason.contains("shutdown not finished")));
    game.closed(60_000);
    assert_eq!((game.launches(), game.restarts()), (2, 1));
}

#[test]
fn the_player_wins_at_once_and_the_restart_ends() {
    let acts: [(&str, Act); 6] = [
        ("pause", |svc| svc.set_run_status(SessionRunStatus::paused("User paused"))),
        ("stop", |svc| svc.set_run_status(SessionRunStatus::Idle)),
        ("handoff", |svc| svc.set_input_lease(InputLease::HudReadOnly)),
        ("disconnect", |svc| svc.disconnect_capture()),
        ("exit", |svc| svc.shutdown_workers()),
        ("pause and resume", |svc| {
            svc.set_run_status(SessionRunStatus::paused("User paused"));
            svc.set_run_status(Running);
        }),
    ];
    for (name, act) in acts {
        let (step, steps) = mpsc::channel::<()>();
        let (answer, answers) = mpsc::channel();
        let steps = Mutex::new(steps);
        let mut game = Game::new(Some(Box::new(move |wanted| {
            steps.lock().unwrap().recv().unwrap();
            answer.send(wanted()).unwrap();
            Err(DeviceError::InputCancelled)
        })));
        game.lobby(61);
        game.hangs();
        // A step of the restart is still running, and nobody waits for it.
        act(&game.svc);
        let after = game.status();
        step.send(()).unwrap();
        assert!(!answers.recv_timeout(Duration::from_secs(10)).unwrap(), "{name}");
        game.restarted();
        assert_eq!((game.status(), game.launches(), game.restarts()), (after, 2, 1), "{name}");
        assert_ne!(game.pause_code(), "emulator_restart_failed", "{name}");
    }
}

#[test]
fn without_permission_or_with_open_spending_nothing_is_restarted() {
    // Switched off in the settings.
    let mut cfg = AppConfig::default();
    cfg.ops.auto_relaunch_game = false;
    let mut game = Game::with(Some(Box::new(|_| Ok(()))), cfg);
    game.lobby(61);
    game.stands_still();
    assert!(game.status() != Running && (game.launches(), game.restarts()) == (0, 0), "{:?}", game.status());

    // A purchase may have reached the server. It opens after the second start of the game here.
    let mut game = Game::new(Some(Box::new(|_| Ok(()))));
    game.lobby(61);
    game.closed(50_000);
    game.stands_still();
    game.spend(ConsumableKind::PurchaseSkill, "vision-skill-buy-r-61-r0-batch201902:180-sp500");
    game.stands_still();
    assert_eq!((game.launches(), game.restarts()), (2, 0));
    assert!(matches!(game.status(), SessionRunStatus::Paused { reason, .. } if reason.contains("pending receipt")));

    // A device without an emulator pauses as before.
    let mut game = Game::new(None);
    game.lobby(61);
    game.hangs();
    assert_eq!((game.restarts(), game.pause_code()), (0, "watchdog_stall".into()));
}

#[test]
fn a_purchase_that_opens_after_the_decision_keeps_the_emulator() {
    let mut game = Game::new(Some(Box::new(|_| Ok(()))));
    game.lobby(61);
    game.spend(ConsumableKind::PurchaseSkill, "vision-skill-buy-r-61-r0-batch201902:180-sp500");
    assert!(!game.svc.runtime_bridge().restart_emulator(game.now, None, SceneId::Unknown, "capture_disconnected"));
    assert!(!game.svc.runtime_bridge().restart_lost_emulator(game.now));
    assert!(!game.restarting() && game.restarts() == 0);
}

#[test]
fn the_capture_worker_waits_for_the_emulator_and_opens_the_game_on_its_launcher() {
    let (end, restart) = gated();
    let vm = Arc::new(Vm::default());
    let _ = vm.restart.set(restart.unwrap());
    let svc = EngineService::new(AppConfig::default());
    let dir = std::env::temp_dir().join(format!("uma-emulator-worker-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let _lifecycle = svc.reserve_device().unwrap();
        let settings = uma_core::DeviceSettings { instance_index: 2, app_package: "org.example.game".into(), ..Default::default() };
        svc.replace_capture_locked(&settings, "mumu-2".into(), vm.clone(), &dir.join("ledger.jsonl")).unwrap();
    }
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| Default::default())));
    svc.set_input_lease(InputLease::Auto);
    svc.try_set_run_status(Running).unwrap();
    assert!(svc.runtime_bridge().restart_emulator(1, None, SceneId::Unknown, "capture_disconnected"));
    let restarting = || svc.runtime.lock().unwrap().recovery.emulator_restarting();
    wait_until("the lost picture", || svc.snapshot().capture.last_error.is_some());
    assert!(restarting() && svc.snapshot().run_status == Running);
    assert_eq!(vm.launches.load(Ordering::Relaxed), 0);
    vm.up.store(true, Ordering::Relaxed);
    end.send(Ok(())).unwrap();
    wait_until("the game opens", || vm.launches.load(Ordering::Relaxed) == 1);
    assert!(!restarting() && svc.snapshot().run_status == Running);
    svc.shutdown_workers();
    drop(svc);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_lost_line_or_a_download_after_the_restarts_keeps_the_emulator() {
    let downloading = ObservedControls {
        daily: Some(crate::OwnedDailyObservation { downloading: true, ..Default::default() }), ..Default::default()
    };
    for (what, scene, controls, launches) in [
        ("line", SceneId::ConnectionError, ObservedControls::default(), 2),
        // A download that stands still is a cause of its own and restarts the game once.
        ("download", SceneId::Unknown, downloading, 3),
    ] {
        let mut game = Game::new(Some(Box::new(|_| Ok(()))));
        game.lobby(61);
        game.closed(50_000);
        game.stands_still();
        assert_eq!(game.launches(), 2);
        // The game got as far as its server. Another emulator would not bring it further.
        game.show(1_000, scene, true, controls);
        game.stands_still();
        assert_eq!((game.restarts(), game.launches()), (0, launches), "{what}");
    }
}

#[test]
fn a_game_out_of_starts_is_opened_again_in_the_new_emulator() {
    let mut game = Game::new(Some(Box::new(|_| Ok(()))));
    game.lobby(61);
    for _ in 0..3 { game.closed(50_000); }
    game.stands_still();
    game.restarted();
    assert_eq!((game.launches(), game.restarts(), game.status()), (3, 1, Running));
    game.closed(1_000);
    assert_eq!((game.launches(), game.status()), (4, Running));
}
