use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use uma_core::{
    ActionIntent, AppConfig, DeviceError, DeviceInfo, DevicePort, Frame, InputLease, PixelFormat,
    ScenarioKind, SceneId, SourceEpoch,
    StateSource, ViewportMapper,
};

use super::ParityFrameControls;
use crate::{EngineService, ObservedControls, SessionRunStatus, StateProposal, VisionObservationValidity};

static NEXT_TMP_ID: AtomicU64 = AtomicU64::new(1);

pub(super) struct ScratchDir(pub(super) PathBuf);

impl ScratchDir {
    pub(super) fn new() -> Self {
        let id = NEXT_TMP_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "uma-parity-wiring-test-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
pub(super) struct CountingDevice {
    taps: AtomicUsize,
    swipes: AtomicUsize,
    keys: AtomicUsize,
    tap_points: Mutex<Vec<(i32, i32)>>,
    missing_touch_exports: bool,
    fail_after_tap: Option<usize>,
}



impl DevicePort for CountingDevice {
    fn device_info(&self) -> DeviceInfo {
        unreachable!()
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        if self.missing_touch_exports {
            return Err(DeviceError::PreContactRejected("missing touch exports".into()));
        }
        self.tap_points.lock().unwrap().push((x, y));
        let n = self.taps.fetch_add(1, Ordering::Relaxed) + 1;
        if self.fail_after_tap == Some(n) {
            return Err(DeviceError::Io("lost touch acknowledgement".into()));
        }
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        self.swipes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        self.keys.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

fn frame(id: u64) -> Frame {
    Frame {
        frame_id: id,
        width: 24,
        height: 24,
        format: PixelFormat::Rgba8,
        captured_at_ms: id * 100,
        bytes: vec![128u8; 24 * 24 * 4].into(),
    }
}

fn mapper() -> ViewportMapper {
    ViewportMapper::from_size(24, 24).unwrap()
}

fn uaf_proposal(run_id: &str) -> StateProposal {
    StateProposal {
        run_id: run_id.into(),
        source: StateSource::Vision,
        source_epoch: SourceEpoch(1),
        scenario: ScenarioKind::Uaf,
        scene: SceneId::RaceResult,
        turn: 78,
        max_turn: 78,
        input_rev: 1,
        vital: 50,
        mood: 4,
        skill_pt: 100,
        five_status: [1100, 900, 1000, 700, 850],
        has_illness: false,
        conversion_phase: "ok".into(),
        conversion_ready: true,
        validity: Some(VisionObservationValidity::ALL),
    }
}

fn summary_diag_count(svc: &EngineService) -> usize {
    svc.diagnostic_events()
        .0
        .iter()
        .filter(|e| e.action_summary == "run_summary")
        .count()
}

#[test]
fn return_home_advances_once_only_on_a_fresh_settled_home_frame() {
    verify_settled_return(ScenarioKind::Uaf);
}

/// The session ends for a target when its career is over, and again after it was resumed.
#[test]
fn a_kept_target_stops_the_session_at_home_and_not_before() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.policy.max_runs = 5;
    cfg.factor_targets.stop_on_target_3star = true;
    let svc = EngineService::new(cfg.clone());
    svc.attach_device(Arc::new(CountingDevice::default()), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        continue_button: Some((10, 10)), ..Default::default()
    })));
    let bridge = svc.runtime_bridge();
    let mut careers = std::collections::BTreeSet::new();
    for (run, target) in [(1, true), (2, false), (3, true)] {
        let (id, now) = (run * 10, run * 10_000);
        let see = |step: u64, scene| bridge.step_observation_with_hint(
            &frame(id + step), &mapper(), true, None, now + step * 1_000, Some(scene));
        see(0, (SceneId::PrepScenario, None));
        see(1, (SceneId::FactorResult, None));
        let game = svc.snapshot().game.unwrap();
        assert!(careers.insert(game.identity.run_id.clone()));
        let score = uma_brain::ScoredRoll {
            lottery_id: 0, qualified: true, target_three_star: target, score: 800.0,
            category_scores: [800.0, 0.0, 0.0, 0.0], factors: vec![], group_points: 0,
        };
        let page = crate::runtime_tests::screen(SceneId::FactorResult);
        let ctx = crate::ScenarioContext::new(&game, &page, &cfg, 0);
        let accepted = svc.runtime.lock().unwrap().router.review_vision_roll(&ctx, None, Some((10, 20)), 0, Some(&score));
        assert!(matches!(accepted, ActionIntent::Tap { x: 10, .. }), "{accepted:?}");
        see(2, (SceneId::RaceResult, Some(0xF001)));
        assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running);
        see(3, (SceneId::Home, None));
        assert_eq!(summary_diag_count(&svc) as u64, run);
        let stopped = matches!(svc.snapshot().run_status, SessionRunStatus::Paused { reason, .. }
            if reason == "target three-star factors reached");
        assert_eq!(stopped, target, "run {run}: {:?}", svc.snapshot().run_status);
        svc.set_run_status(SessionRunStatus::Running);
    }
}

fn verify_settled_return(scenario: ScenarioKind) {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.policy.max_runs = 5;
    let svc = EngineService::new(cfg);
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.commit_vision(StateProposal {
        scenario, turn: scenario.max_turn(), max_turn: scenario.max_turn(), ..uaf_proposal("run-dup")
    }).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        continue_button: Some((10, 10)),
        parity: ParityFrameControls { account_id: Some("test".into()), ..Default::default() },
        ..Default::default()
    })));
    let bridge = svc.runtime_bridge();
    let hint = Some((SceneId::RaceResult, Some(0xF001)));

    bridge.step_observation_with_hint(&frame(1), &mapper(), true, None, 1_000, hint);
    assert!(matches!(
        svc.snapshot().latest_flow_intent,
        Some(ActionIntent::Tap { ref reason, .. }) if reason == "return home after career"
    ));
    assert_eq!(dev.taps.load(Ordering::Relaxed), 1);
    assert_eq!(summary_diag_count(&svc), 0);
    assert!(svc.runtime.lock().unwrap().parity.pending_return.is_some());

    bridge.step_observation_with_hint(&frame(2), &mapper(), true, None, 1_300, hint);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 1);
    let home = Some((SceneId::Home, None));
    bridge.step_observation_with_hint(&frame(1), &mapper(), true, None, 2_100, home);
    bridge.step_observation_with_hint(&frame(3), &mapper(), false, None, 2_200, home);
    assert_eq!(summary_diag_count(&svc), 0);
    for id in 4..=5 {
        bridge.step_observation_with_hint(&frame(id), &mapper(), true, None, 2_000 + 100 * id, home);
        assert_eq!(summary_diag_count(&svc), 1);
    }
}

use crate::capture_loop::FrameStability;
const PROBE: FrameStability = FrameStability { settled: false, animation_probe: true, chrome: None };
const SETTLED: FrameStability = FrameStability { settled: true, animation_probe: false, chrome: None };

#[test]
fn animation_probe_updates_hud_without_commit_or_dispatch() {
    let tmp = ScratchDir::new();
    let svc = EngineService::new(AppConfig::default());
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.commit_vision(uaf_proposal("animation")).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        continue_button: Some((10, 10)),
        ..Default::default()
    })));
    let hint = Some((SceneId::RaceResult, Some(0xF001)));
    let hook = svc.settled_hook_with_hint();
    hook(&frame(1), &mapper(), PROBE, hint, svc.handoff_generation());
    assert_eq!(svc.capture_state.read().unwrap().last_scene, SceneId::RaceResult);
    assert!(svc.snapshot().latest_flow_intent.is_none());
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    hook(&frame(2), &mapper(), SETTLED, hint, svc.handoff_generation());
    assert_eq!(dev.taps.load(Ordering::Relaxed), 1);
}

#[test]
fn handoff_during_training_observation_drops_the_frame_even_after_return_to_auto() {
    let tmp = ScratchDir::new();
    let svc = Arc::new(EngineService::new(AppConfig::default()));
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.set_run_status(SessionRunStatus::Running);
    let before = svc.commit_vision(uaf_proposal("handoff")).unwrap();
    let generation = svc.handoff_generation();
    let weak = Arc::downgrade(&svc);
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| {
        let service = weak.upgrade().unwrap();
        service.set_input_lease(InputLease::HudReadOnly);
        service.set_input_lease(InputLease::Auto);
        ObservedControls {
            selected_training: Some(0),
            turn_options: vec![crate::flow::TurnOption {
                train: 0, target: (10, 10), visual_score: Some(100), consumes: None,
            }],
            ..Default::default()
        }
    })));
    let hook = svc.settled_hook_with_hint();
    let training = Some((SceneId::Training, None));
    hook(&frame(8), &mapper(), SETTLED, training, svc.handoff_generation());
    assert_eq!(svc.handoff_generation(), generation + 2);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls::default())));
    for id in [7, 8] {
        hook(&frame(id), &mapper(), SETTLED, training, svc.handoff_generation());
    }
    assert_eq!(svc.snapshot().game.unwrap().identity, before.identity);
    assert!(svc.snapshot().latest_flow_intent.is_none());
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    hook(&frame(9), &mapper(), SETTLED, training, svc.handoff_generation());
    assert_eq!(svc.snapshot().game.unwrap().scene, SceneId::Training);
}

#[path = "runtime_regressions.rs"]
mod regressions;

#[path = "hub_integration.rs"]
mod hub_integration;
#[path = "hub_tests.rs"]
mod hub_tests;
#[path = "prep_dispatch_tests.rs"]
mod prep_dispatch_tests;
#[path = "skill_dispatch_tests.rs"]
mod skill_dispatch_tests;
#[path = "operator_answer_tests.rs"]
mod operator_answer_tests;
#[path = "review_tests.rs"]
mod review_tests;


#[path = "career_regressions.rs"]
mod career_regressions;
#[path = "playback_tests.rs"]
mod playback_tests;

#[path = "natural_tp_tests.rs"]
mod natural_tp_tests;
#[path = "career_mode_tests.rs"]
mod career_mode_tests;

#[path = "follow_tests.rs"]
mod follow_tests;

#[path = "race_turn_tests.rs"]
mod race_turn_tests;
