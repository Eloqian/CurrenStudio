use super::{tests::frame_fill, *};
use uma_core::{ActionIntent, AppConfig, StateSource};

#[test]
fn hud_cannot_authorize_recovery() {
    let mut monitor = RecoveryMonitor::default();
    let mut committer = crate::StateCommitter::new("test", StateSource::Vision);
    committer.commit(crate::runtime_tests::proposal("daily")).unwrap();
    let frame = frame_fill(1, 7);
    for (lease, now, expected) in [
        (InputLease::Auto, 0, false),
        (InputLease::HudReadOnly, 1, false),
        (InputLease::HudReadOnly, 91_001, false),
        (InputLease::Auto, 91_002, false),
        (InputLease::Auto, 181_001, false),
        (InputLease::Auto, 181_002, true),
    ] {
        committer.switch_input_lease(lease);
        assert_eq!(
            monitor.observe_ops_frame(true, &frame, SceneId::Home, committer.latest(), false, now),
            expected
        );
    }
    assert!(!monitor.observe_ops_frame(false, &frame, SceneId::Home, committer.latest(), false, 181_003));
    assert!(!monitor.observe_ops_frame(true, &frame, SceneId::Home, None, false, 271_003));
    assert_eq!(monitor.consecutive_relaunches, 0);
}

#[test]
fn connected_target_only() {
    let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&AppConfig::default());
    for (package, clone) in [("", 0), ("org.example.app", 1)] {
        rt.recovery.bind_app(package, clone);
        let result = relaunch_outcome(&rt, 0);
        assert!(result.relaunch_package.is_none());
        assert!(matches!(result.intent, ActionIntent::Stop { .. }));
        assert_eq!(rt.recovery.consecutive_relaunches, 0);
    }
    rt.recovery.bind_app("org.example.app", 0);
    assert_eq!(relaunch_outcome(&rt, 0).relaunch_package, Some(""));
    assert_eq!(rt.recovery.consecutive_relaunches, 0);
    assert_eq!(rt.recovery.take_relaunch_allowed(0), Ok(true));
    // A forward wall clock jump cannot consume the monotonic cooldown.
    assert!(relaunch_outcome(&rt, u64::MAX).relaunch_package.is_none());
    assert_eq!(rt.recovery.consecutive_relaunches, 1);
}

#[test]
fn download_high_water_ignores_spinner() {
    let mut monitor = RecoveryMonitor::default();
    let scene = SceneId::Unknown;
    let frame = frame_fill(1, 2);
    assert!(!monitor.observe_frame(&frame, scene, true, 0));
    assert!(!monitor.note_download_progress(2_000, 1_000));
    assert!(monitor.note_download_progress(2_001, 80_000));
    assert!(!monitor.observe_frame(&frame, scene, true, 90_000));
    for shown in [2_001, 1_999] {
        assert!(!monitor.note_download_progress(shown, 160_000));
    }
    assert!(!monitor.observe_frame(&frame_fill(2, 3), scene, false, 169_999));
    assert!(monitor.observe_frame(&frame_fill(3, 4), scene, true, 170_000));
    assert!(!monitor.observe_frame(&frame, SceneId::DownloadPrompt, false, 260_000));
}

#[test]
fn time_offline_counts_for_no_page_and_the_rest_adds_up() {
    let mut monitor = RecoveryMonitor::default();
    let frame = frame_fill(1, 2);
    let mut at = 0;
    monitor.observe_frame(&frame, SceneId::Training, false, at);
    // The page fails again and again between dialogs of ten seconds each.
    for round in 1..=9 {
        at += 10_000;
        assert_eq!(monitor.observe_frame(&frame, SceneId::Training, false, at), round == 9, "{round}");
        at += 10_000;
        assert!(!monitor.observe_frame(&frame, SceneId::ConnectionError, false, at));
    }
}

#[test]
fn a_second_file_counts_again_and_no_download_runs_for_ever() {
    let mut monitor = RecoveryMonitor::default();
    let (scene, frame) = (SceneId::Unknown, frame_fill(1, 2));
    assert!(!monitor.observe_frame(&frame, scene, true, 0));
    // Two files, each rising for longer than the time allowed without a rise.
    for (at, shown, rose) in [
        (0, 100, false), (80_000, 9_990, true), (160_000, 20, false), (165_000, 30, true), (250_000, 40, true),
    ] {
        assert_eq!(monitor.note_download_progress(shown, at), rose, "{at}");
        assert!(!monitor.observe_frame(&frame, scene, true, at), "{at}");
    }
    let mut at = 250_000;
    for shown in 41..=130 {
        at += 80_000;
        monitor.note_download_progress(shown, at);
        assert_eq!(monitor.observe_frame(&frame, scene, true, at), at >= 2 * 60 * 60_000, "{at}");
    }
}

#[test]
fn tap_alarm_needs_verified_successor() {
    let mut monitor = RecoveryMonitor::default();
    let page = SceneId::Training;
    let frame = frame_fill(1, 2);

    let check = |m: &mut RecoveryMonitor, scene, now, revision| {
        m.observe_frame_semantic(&frame, scene, Some((2, revision)), false, now)
    };
    for (i, successor) in [SceneId::Training, SceneId::Home].into_iter().enumerate() {
        let rev = i as u64;
        let start = rev * 40_000;
        assert!(!check(&mut monitor, page, start, rev));
        for n in 1..=24 {
            monitor.note_tap(page, 10, 10, start + n);
        }
        assert!(!check(&mut monitor, page, start + 25, rev));
        monitor.note_tap(page, 10, 10, start + 26);
        assert!(check(&mut monitor, page, start + 27, rev));
        assert!(monitor.observe_frame_semantic(
            &frame_fill(2, 3), SceneId::Unknown, Some((2, rev)), false, start + 28,
        ));
        assert!(check(&mut monitor, page, start + 31_000, rev));
        let next = if successor == page { rev + 1 } else { rev };
        assert!(!check(&mut monitor, successor, start + 31_001, next));
        assert!(monitor.tap_history.is_empty());
    }
}

#[test]
fn the_wait_for_the_next_start_counts_again_once_it_is_over() {
    let mut monitor = RecoveryMonitor::default();
    let wait = ActionIntent::Wait { ms: 0, reason: crate::scenarios::WAIT_NATURAL_TP_REASON.into() };
    let still = frame_fill(1, 7);
    // Minutes can pass between two pictures as well.
    for (at, declared, stalled) in [
        (0, true, false), (200_000, true, false), (7_200_000, false, false),
        (7_289_999, false, false), (7_290_000, false, true),
    ] {
        assert_eq!(monitor.observe_frame_semantic(&still, SceneId::PrepDeck, Some((1, 0)), false, at), stalled, "{at}");
        if declared {
            assert!(monitor.note_wait(&wait, SceneId::PrepDeck));
        }
    }
}

#[test]
fn race_pixel_and_animation_deadlines() {
    let mut monitor = RecoveryMonitor::default();
    let scene = SceneId::RaceResult;
    for (now, fill, stalled) in [(0, 1, false), (89_999, 1, false), (90_000, 1, true)] {
        assert_eq!(
            monitor.observe_frame_semantic(&frame_fill(now, fill), scene, Some((1, 0)), false, now),
            stalled
        );
    }
    monitor.reset_freeze();
    for (now, fill, stalled) in [(0, 1, false), (239_999, 2, false), (240_000, 3, true)] {
        assert_eq!(
            monitor.observe_frame_semantic(&frame_fill(now, fill), scene, Some((1, 0)), false, now),
            stalled
        );
    }
}

#[test]
fn an_emulator_restart_covers_the_missing_pictures_but_not_for_ever() {
    use std::time::Duration;
    let mut monitor = RecoveryMonitor::default();
    let ticket = monitor.begin_emulator_restart();
    let start = Instant::now();
    let lost = |m: &mut RecoveryMonitor, minutes: u64| m.capture_unavailable(Some(CaptureLoss::Failed), start + Duration::from_secs(minutes * 60));
    assert!(!lost(&mut monitor, 1) && !lost(&mut monitor, 9));
    // A call that never returns. The usual time without a picture counts from here.
    assert!(!lost(&mut monitor, 11) && lost(&mut monitor, 13));
    monitor.drop_emulator_restart();
    assert!(!ticket.wanted() && !monitor.end_emulator_restart(&ticket));
    // An old thread cannot end the restart of a later stall.
    let next = monitor.begin_emulator_restart();
    assert!(!monitor.end_emulator_restart(&ticket) && next.wanted());
    assert!(monitor.end_emulator_restart(&next));
}

#[test]
fn the_same_stall_restarts_once_per_turn() {
    use super::super::stop_proof::restart_stalled;
    let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&AppConfig::default());
    rt.recovery.bind_app("org.example.app", 0);
    rt.recovery.note_turn("run", 37);
    let stall = |rt: &mut crate::runtime_parity::state::RuntimeController, page| {
        rt.recovery.stall = Some(("still picture", Some(page)));
        rt.recovery.last_relaunch_ms = None;
        restart_stalled(rt, 0)
    };
    assert!(stall(&mut rt, SceneId::Training).relaunch_package.is_some());
    assert_eq!(rt.recovery.take_relaunch_allowed(0), Ok(true));
    rt.recovery.note_relaunched(true);
    // Reaching the lobby clears the consecutive count, not the cause.
    rt.recovery.consecutive_relaunches = 0;
    assert!(matches!(stall(&mut rt, SceneId::Training).intent, ActionIntent::Stop { .. }));
    assert!(stall(&mut rt, SceneId::RaceEntry).relaunch_package.is_some());
    // A game that closes by itself is opened again, whatever the turn.
    for _ in 0..2 {
        rt.recovery.stall = Some((NOT_OPEN, None));
        assert!(restart_stalled(&mut rt, 0).relaunch_package.is_some());
        rt.recovery.note_relaunched(true);
    }
    rt.recovery.note_turn("run", 38);
    assert!(stall(&mut rt, SceneId::Training).relaunch_package.is_some());
}

#[test]
fn another_career_gets_its_own_restarts() {
    use super::super::stop_proof::restart_stalled;
    let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&AppConfig::default());
    rt.recovery.bind_app("org.example.app", 0);
    let mut committer = crate::StateCommitter::new("test", StateSource::Vision);
    let mut stall = |run: &str, turn| {
        let mut page = crate::runtime_tests::proposal(run);
        page.turn = turn;
        let game = committer.commit(page).unwrap();
        rt.recovery.observe_ops_frame(true, &frame_fill(1, 7), SceneId::Training, Some(&game), false, 0);
        rt.recovery.stall = Some(("still picture", Some(SceneId::Training)));
        rt.recovery.end_cooldown();
        let sent = restart_stalled(&mut rt, 0).relaunch_package.is_some();
        rt.recovery.note_relaunched(sent);
        sent
    };
    // The setup pages of a new career have no turn yet.
    for (run, turn, restarts) in [
        ("first", 36, true), ("first", 36, false), ("second", 0, true), ("second", 0, false),
        ("second", 36, true), ("second", 36, false), ("third", 36, true),
    ] {
        assert_eq!(stall(run, turn), restarts, "{run} {turn}");
    }
}

#[test]
fn each_stalled_page_gets_its_own_restart() {
    use super::super::{dispatch::FrameOutcome, stop_proof::settle};
    use crate::{StallLevel, StallReport};
    const STALLED: &str = "critical_stall_requires_restart_or_pause";
    let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&AppConfig::default());
    rt.recovery.bind_app("org.example.app", 0);
    rt.recovery.note_turn("run", 37);
    for (scene, restarts) in [
        (SceneId::SkillPurchase, true), (SceneId::RaceEntry, true),
        (SceneId::SkillPurchase, false), (SceneId::RaceEntry, false),
    ] {
        let stall = StallReport { level: StallLevel::Critical, elapsed_ms: 60_000, scene, reason: STALLED.into() };
        let mut outcome = FrameOutcome::simple(None, ActionIntent::Stop { reason: STALLED.into() }, Some(stall));
        rt.recovery.end_cooldown();
        settle(&mut rt, &mut outcome, true, 0);
        assert_eq!(outcome.relaunch_package.is_some(), restarts, "{scene:?}");
        assert_eq!(outcome.intent == ActionIntent::Stop { reason: STALLED.into() }, !restarts, "{scene:?}");
        rt.recovery.note_relaunched(restarts);
    }
}
