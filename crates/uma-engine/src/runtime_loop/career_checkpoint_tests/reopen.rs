//! A game that closes or loses its connection while an action is pending.
use super::{resume::{SWAP, dispatch, pending, tap_at}, *};
use crate::SessionRunStatus;
use crate::runtime_loop::recovery::{PackageNotForeground, RecoveryDevice};
use uma_core::ConsumableKind::{self, CommitTraining, PurchaseSkill, UseAlarmClock, UseScenarioItem};

const TRAIN: &str = "turn-38-action-1";
const PENDING: [(ConsumableKind, &str, bool); 4] = [
    (CommitTraining, TRAIN, true),
    (UseScenarioItem, SWAP, true),
    (PurchaseSkill, "vision-skill-buy-r-38-r0-batch201902:180-sp500", false),
    (UseAlarmClock, "alarm-38-1", false),
];

/// A running session that has just sent this action.
fn running(dir: &Temp, action: Option<(ConsumableKind, &str)>) -> (EngineService, Arc<RecoveryDevice>) {
    let e = EngineService::new(AppConfig::default());
    let device = Arc::new(RecoveryDevice::default());
    e.attach_device(device.clone(), &dir.0.join("ledger.jsonl")).unwrap();
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    e.runtime.lock().unwrap().recovery.bind_app("org.example.game", 0);
    if let Some((kind, key)) = action {
        dispatch(&e, kind, key);
        device.taps.store(0, Ordering::Relaxed);
    }
    (e, device)
}

fn look(e: &EngineService, n: u64, scene: Option<SceneId>, controls: ObservedControls) {
    let frame = Frame {
        frame_id: n, captured_at_ms: n, width: 90, height: 160,
        format: PixelFormat::Rgba8, bytes: vec![242; 90 * 160 * 4].into(),
    };
    e.set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
    e.runtime_bridge().step_observation_with_hint(
        &frame, &ViewportMapper::from_size(90, 160).unwrap(), scene.is_some(), None, n * 1_000, scene.map(|s| (s, None)));
}

fn close_game(e: &EngineService, n: u64) {
    assert!(e.runtime.lock().unwrap().recovery.signal_fault(PackageNotForeground(n)));
    look(e, n, None, Default::default());
}

fn swap_page(turn: u16) -> ObservedControls {
    let mut page = hud(turn);
    page.uaf.lobby = Some(uma_vision::UafLobbyObservation { consultations_remaining: Some(2), ..Default::default() });
    page
}

#[test]
fn a_game_that_closes_after_a_training_or_swap_is_reopened() {
    for (kind, key, reopens) in PENDING {
        let dir = Temp::new();
        let (e, device) = running(&dir, Some((kind, key)));
        close_game(&e, 10);
        assert_eq!(device.launches.load(Ordering::Relaxed), usize::from(reopens), "{key}");
        let restart = &e.export_diagnostics()["career"]["last_restart"];
        assert_eq!(restart.is_object(), reopens);
        if reopens {
            assert_eq!(restart["reason_code"], "game_not_open");
            assert_eq!(restart["device_ok"], true);
        }
        assert_eq!(e.snapshot().run_status == SessionRunStatus::Running, reopens, "{key}");
        assert!(pending(&e), "{key}");
        // The reopened lobby tells whether the old tap counted.
        look(&e, 11, Some(SceneId::CultivationLobby), swap_page(38));
        assert_eq!(pending(&e), !reopens, "{key}");
    }
}

#[test]
fn a_failed_reopen_settles_nothing() {
    let dir = Temp::new();
    let (e, device) = running(&dir, Some((CommitTraining, TRAIN)));
    device.launch_fails.store(true, Ordering::Relaxed);
    close_game(&e, 10);
    look(&e, 11, Some(SceneId::CultivationLobby), hud(38));
    assert_eq!(e.export_diagnostics()["career"]["last_restart"]["device_ok"], false);
    assert!(pending(&e));
    assert_eq!(e.snapshot().run_status, SessionRunStatus::Running);
}

#[test]
fn an_unresolved_page_after_a_training_restarts_the_game() {
    for (kind, key, restarts) in PENDING {
        let dir = Temp::new();
        let (e, device) = running(&dir, Some((kind, key)));
        [10, 40, 71].into_iter().for_each(|n| look(&e, n, Some(SceneId::SystemModal), Default::default()));
        assert_eq!(device.launches.load(Ordering::Relaxed), usize::from(restarts), "{key}");
        assert_eq!(e.snapshot().run_status == SessionRunStatus::Running, restarts, "{key}");
    }
}

#[test]
fn a_lost_connection_is_retried_and_only_a_payment_keeps_the_title_closed() {
    for (kind, key, to_title) in PENDING {
        for (scene, tag, retries, settles) in [
            // 重试 repeats the open request, whatever was sent.
            (SceneId::ConnectionError, None, true, false),
            // Back at the title, the saved career may show the old date.
            (SceneId::SystemModal, Some(0xF807), to_title, true),
        ] {
            let dir = Temp::new();
            let (e, device) = running(&dir, Some((kind, key)));
            feed(&e, scene, tag, ObservedControls { continue_button: Some((7, 8)), ..Default::default() });
            assert_eq!(tap_at(&e), retries.then_some((7, 8)), "{key} {scene:?}");
            assert_eq!(device.taps.load(Ordering::Relaxed), usize::from(retries), "{key} {scene:?}");
            assert_eq!(e.snapshot().run_status == SessionRunStatus::Running, retries, "{key} {scene:?}");
            assert!(pending(&e), "{key} {scene:?}");
            feed(&e, SceneId::CultivationLobby, None, swap_page(38));
            assert_eq!(pending(&e), !(retries && settles), "{key} {scene:?}");
        }
    }
}

#[test]
fn the_page_behind_a_retried_swap_does_not_settle_it() {
    use uma_core::UafSportColor::{Blue, Red, Yellow};
    let mut page = hud(38);
    page.uaf.consultation = Some(uma_vision::UafConsultationObservation {
        modal_visible: true, remaining: Some(2), current_board: [Red, Yellow, Red, Blue, Blue].map(Some), ..Default::default()
    });
    for spinner in [false, true] {
        let dir = Temp::new();
        let (e, device) = running(&dir, Some((UseScenarioItem, SWAP)));
        let retry = ObservedControls { continue_button: Some((7, 8)), ..Default::default() };
        // The line was down for longer than an unanswered swap may take.
        look(&e, 100, Some(SceneId::ConnectionError), retry);
        assert_eq!(device.taps.load(Ordering::Relaxed), 1);
        let mut open = 100;
        if spinner {
            e.runtime.lock().unwrap().universal_loading = true;
            open = 200;
            look(&e, open, None, Default::default());
        }
        look(&e, open + 1, Some(SceneId::UafConsultation), page.clone());
        assert!(pending(&e), "the game may still send it, {spinner}");
        look(&e, open + 60, Some(SceneId::UafConsultation), page.clone());
        assert!(!pending(&e), "{spinner}");
    }
}

#[test]
fn an_outage_that_only_lets_the_title_open_is_limited() {
    let dir = Temp::new();
    let (e, device) = running(&dir, None);
    {
        let mut rt = e.runtime.lock().unwrap();
        rt.recovery.use_injected_time();
        rt.ops.use_injected_time();
    }
    look(&e, 1, Some(SceneId::CultivationLobby), hud(38));
    let dialog = ObservedControls { continue_button: Some((7, 8)), ..Default::default() };
    let round = |from: u64| {
        look(&e, from, Some(SceneId::ConnectionError), dialog.clone());
        look(&e, from + 57, Some(SceneId::ConnectionError), dialog.clone());
        look(&e, from + 59, Some(SceneId::TitleStart), Default::default());
        device.launches.load(Ordering::Relaxed)
    };
    for n in 1..=30 {
        assert_eq!(round(n * 60), 0, "{n}");
    }
    assert_eq!(round(31 * 60), 1);
}

#[test]
fn a_restart_that_failed_can_be_sent_again() {
    let dir = Temp::new();
    let (e, device) = running(&dir, None);
    device.launch_fails.store(true, Ordering::Relaxed);
    // A dialog without a readable button, until the watchdog has seen it for a minute.
    let hang = |from: u64| [0, 30, 61].into_iter().for_each(|n| look(&e, from + n, Some(SceneId::SystemModal), Default::default()));
    hang(10);
    assert_eq!(device.launches.load(Ordering::Relaxed), 0);
    device.launch_fails.store(false, Ordering::Relaxed);
    e.runtime.lock().unwrap().recovery.end_cooldown();
    hang(80);
    assert_eq!(device.launches.load(Ordering::Relaxed), 1);
    assert_eq!(e.snapshot().run_status, SessionRunStatus::Running);
    // This one reached the game, so the same page now needs a person.
    e.runtime.lock().unwrap().recovery.end_cooldown();
    hang(150);
    assert_eq!(device.launches.load(Ordering::Relaxed), 1);
    assert_eq!(e.snapshot().run_status, SessionRunStatus::paused("critical_stall_requires_restart_or_pause"));
}

#[test]
fn a_swap_that_counted_before_the_game_closed_voids_the_old_board() {
    let dir = Temp::new();
    let (e, _device) = running(&dir, Some((UseScenarioItem, SWAP)));
    look(&e, 9, Some(SceneId::CultivationLobby), hud(38));
    e.runtime.lock().unwrap().vision_tracker.uaf.history.training_colors = [Some(uma_core::UafSportColor::Red); 5];
    close_game(&e, 10);
    let mut lobby = swap_page(38);
    lobby.uaf.lobby.as_mut().unwrap().consultations_remaining = Some(1);
    look(&e, 11, Some(SceneId::CultivationLobby), lobby);
    assert!(!pending(&e));
    let rt = e.runtime.lock().unwrap();
    assert_eq!(rt.vision_tracker.uaf.history.training_colors, [None; 5]);
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 1);
}

#[test]
fn a_planned_swap_is_dropped_when_the_turn_reads_differently() {
    use uma_core::UafSportColor::{Blue, Red};
    let dir = Temp::new();
    let (e, _device) = running(&dir, None);
    look(&e, 10, Some(SceneId::CultivationLobby), swap_page(38));
    let run = e.snapshot().game.unwrap().identity.run_id;
    assert!(e.runtime.lock().unwrap().router.uaf.plan_consultation(
        &run, 38, uma_core::UafConsultationKind::RedToBlue, 2, [Red, Red, Blue, Blue, Blue], 0,
    ));
    look(&e, 11, Some(SceneId::CultivationLobby), swap_page(38));
    assert!(!e.runtime.lock().unwrap().router.uaf.has_pending());
}
