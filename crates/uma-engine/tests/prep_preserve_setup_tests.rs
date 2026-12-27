//! Replay settled preparation pages through the public observer and router.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use uma_core::{SceneId::*, *};
use uma_engine::*;
use uma_vision::{ObservedDeckSlot, OcrTextBox};

const NEXT: (i32, i32) = (126, 286);

fn config(dormant: bool) -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.prep.preserve_current_parents_and_deck = true;
    if dormant {
        cfg.prep.trainee_id = Some(105302);
        cfg.prep.borrow_card_id = Some(30149);
        cfg.prep.fallback_borrow_card_ids = vec![30179];
        cfg.prep.deck_preset = Some(4);
        cfg.prep.legacy_friend_filter.blue_stats = vec![LegacyBlueStat::Speed];
        cfg.prep.require_mlb_friend = true;
        cfg.prep.prefer_friend_only = true;
    }
    cfg
}

fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(),
        confidence: 0.98,
        rect_px: StageRect {
            x: x - 15,
            y: y - 5,
            width: 30,
            height: 10,
        },
    }
}

fn page(scene: SceneId) -> ObservedControls {
    let mut c = ObservedControls {
        continue_button: Some(NEXT),
        ..Default::default()
    };
    match scene {
        PrepScenario => c.prep_ocr_boxes.push(label("U.A.F", 90, 60)),
        PrepTrainee => {
            c.observed_uma_id = Some(100101);
            c.prep_ocr_boxes.push(label("继续", 126, 286));
        }
        PrepLegacy => {
            c.prep_legacy_blue = Some([3, 0, 0, 0, 5]);
            c.prep_ocr_boxes = vec![
                label("更改", 45, 230),
                label("更改", 135, 230),
                label("推荐编成", 48, 286),
                label("继续", 126, 286),
            ];
        }
        PrepDeck => {
            c.deck_slots = Some(std::array::from_fn(|slot| ObservedDeckSlot {
                slot,
                card_id: Some(30001 + slot as u32),
                limit_break: None,
                live_vector: None,
            }));
            c.prep_ocr_boxes.push(label("开始养成！", 126, 286));
        }
        _ => {}
    }
    c
}

struct Replay {
    service: EngineService,
    id: u64,
    /// The green of the footer buttons.
    footer: [u8; 3],
}

const LIT: [u8; 3] = [100, 220, 30];
/// The colour the game gives a button it does not accept.
const DARK: [u8; 3] = [91, 125, 13];

impl Replay {
    fn new(cfg: AppConfig) -> Self {
        let service = EngineService::new(cfg);
        service.set_input_lease(InputLease::Auto);
        service.set_run_status(SessionRunStatus::Running);
        Self { service, id: 0, footer: LIT }
    }

    fn step(&mut self, scene: SceneId, controls: ObservedControls) -> ActionIntent {
        self.id += 1;
        let (width, height) = (180, 320);
        let mut seed = (scene as u32 + 1) * 173;
        // Distinct scene signatures above the UI, two green buttons in the footer.
        let mut bytes = vec![255; (width * height * 4) as usize];
        for (i, px) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % width as usize, i / width as usize);
            if y < 120 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                px[..3].fill((seed >> 24) as u8);
            } else if (274..298).contains(&y) && ((20..76).contains(&x) || (98..154).contains(&x)) {
                px[..3].copy_from_slice(&self.footer);
            }
        }
        let frame = Frame {
            frame_id: self.id,
            captured_at_ms: self.id * 1000,
            width,
            height,
            format: PixelFormat::Rgba8,
            bytes: bytes.into(),
        };
        let mapper = ViewportMapper::from_size(width, height).unwrap();
        let region = AnchoredRegion {
            zone: AnchorZone::Scale,
            corners: [0.0, 0.0, 1.0, 0.35],
        };
        self.service
            .register_vision_reference(scene, region, &frame, &mapper)
            .unwrap();
        assert_eq!(self.service.recognize_frame(&frame, &mapper), scene);
        self.service
            .set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
        self.service
            .step_observed_frame(&frame, &mapper, true, frame.captured_at_ms);
        self.service.snapshot().latest_flow_intent.unwrap()
    }
}

fn tap(intent: ActionIntent, point: (i32, i32)) {
    assert!(
        matches!(intent, ActionIntent::Tap { x, y, .. } if (x,y) == point),
        "{intent:?}"
    );
}

fn stopped(intent: ActionIntent, expected: &str) {
    assert!(
        matches!(&intent, ActionIntent::Stop { reason } if reason.contains(expected)),
        "{intent:?}"
    );
}

#[derive(Default)]
struct Inputs(AtomicUsize);

impl Inputs {
    fn sent(&self) -> Result<(), DeviceError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

impl DevicePort for Inputs {
    fn device_info(&self) -> DeviceInfo {
        unreachable!()
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.sent()
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        self.sent()
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        self.sent()
    }
}

/// The page stops only after five pictures over four seconds, with no input meanwhile.
fn stops_when_proven(mut run: Replay, scene: SceneId, c: ObservedControls, expected: &str) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let name = format!("preserve-{}-{}.jsonl", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let ledger = std::env::temp_dir().join(name);
    let inputs = Arc::new(Inputs::default());
    run.service.attach_device(inputs.clone(), &ledger).unwrap();
    for _ in 0..4 {
        let held = run.step(scene, c.clone());
        assert!(
            matches!(&held, ActionIntent::Wait { reason, .. } if reason == "recheck before stopping"),
            "{held:?}"
        );
    }
    stopped(run.step(scene, c), expected);
    assert_eq!(inputs.0.load(Ordering::Relaxed), 0);
    drop(run);
    let _ = std::fs::remove_file(ledger);
}

#[test]
fn home_to_confirmation_ignores_dormant_preferences() {
    for dormant in [false, true] {
        let mut run = Replay::new(config(dormant));
        for scene in [Home, PrepScenario, PrepTrainee, PrepLegacy, PrepDeck, PrepConfirm] {
            tap(run.step(scene, page(scene)), NEXT);
        }
    }
}

fn waits(intent: ActionIntent) {
    assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}");
}

#[test]
fn unread_parent_blue_factors_do_not_hold_up_the_start() {
    for preserve in [false, true] {
        let mut cfg = AppConfig::default();
        cfg.prep.preserve_current_parents_and_deck = preserve;
        cfg.prep.stop_before_start = true;
        let mut run = Replay::new(cfg);
        let mut summary = page(PrepLegacy);
        summary.prep_legacy_blue = None;
        tap(run.step(PrepLegacy, summary), NEXT);
    }
}

#[test]
fn official_auto_can_continue_through_the_parent_summary_without_a_blue_factor_reading() {
    let mut cfg = config(false);
    cfg.parity.official_auto = true;
    let mut summary = page(PrepLegacy);
    summary.prep_legacy_blue = None;
    tap(Replay::new(cfg).step(PrepLegacy, summary), NEXT);
}

#[test]
fn wrong_or_ambiguous_scenario_cannot_advance() {
    for title in ["URA", "URA U.A.F"] {
        let mut scenario = page(PrepScenario);
        scenario.prep_ocr_boxes[0].text = title.into();
        let intent = Replay::new(config(true)).step(PrepScenario, scenario);
        assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}");
    }
}

fn trainee_card(at: (i32, i32)) -> TraineeGrid {
    let later = ListSwipe { from: (3, 4), to: (3, 1), duration_ms: 250 };
    TraineeGrid { page: "grid".into(), top: 1, hits: vec![(0, at)], unread: false, later, page_limit: 9 }
}

#[test]
fn unreadable_trainee_is_optional_and_grid_controls_are_ignored() {
    let mut trainee = page(PrepTrainee);
    trainee.observed_uma_id = None;
    tap(Replay::new(config(true)).step(PrepTrainee, trainee), NEXT);
    let obs = PrepObservation {
        trainee_grid: Some(trainee_card((4, 5))),
        ..Default::default()
    };
    waits(PrepFlow::decide(PrepTrainee, &config(true).prep, &obs, 0));
}

/// 23 December, 21:40:34 and 25 December, 23:28:19: two parents and a lit 继续, but one label or
/// portrait was not read, and the start stopped or the game was restarted.
#[test]
fn a_lit_button_is_the_proof_of_two_parents_and_a_dark_one_that_one_is_missing() {
    for unread in [0, 1] {
        let mut c = page(PrepLegacy);
        c.prep_ocr_boxes[unread].text = "未识别".into();
        tap(Replay::new(config(true)).step(PrepLegacy, c), NEXT);
    }
    let mut run = Replay::new(config(true));
    run.footer = DARK;
    stops_when_proven(run, PrepLegacy, page(PrepLegacy), "preserve setup: parent slot empty");
}

/// 23 December, 21:41:11: six cards and a lit 开始养成！, but one card had no known picture.
#[test]
fn a_card_that_is_not_recognised_does_not_hold_up_a_complete_deck() {
    let mut unread = vec![page(PrepDeck)];
    unread[0].deck_slots = None;
    for i in 0..6 {
        let mut c = page(PrepDeck);
        c.deck_slots.as_mut().unwrap()[i].card_id = None;
        unread.push(c);
    }
    for c in unread {
        tap(Replay::new(config(true)).step(PrepDeck, c), NEXT);
    }
    let mut run = Replay::new(config(true));
    run.footer = DARK;
    waits(run.step(PrepDeck, page(PrepDeck)));
}

#[test]
fn an_open_picker_or_filter_is_looked_at_again() {
    for boxes in [vec![label("好友", 130, 163)], vec![label("显示设置", 90, 18)]] {
        let mut c = page(PrepLegacy);
        c.prep_ocr_boxes = boxes;
        waits(Replay::new(config(false)).step(PrepLegacy, c));
    }
}

#[test]
fn disabled_ambiguous_or_unrelated_footer_never_advances() {
    for scene in [PrepTrainee, PrepLegacy, PrepDeck] {
        for kind in ["disabled", "duplicate", "unrelated"] {
            let mut c = page(scene);
            let button = c.prep_ocr_boxes.last_mut().unwrap();
            match kind {
                "disabled" => button.rect_px.y = 256,
                "duplicate" => {
                    let other = label(&button.text, 48, 286);
                    c.prep_ocr_boxes.push(other);
                }
                _ => button.text = "决定".into(),
            }
            waits(Replay::new(config(true)).step(scene, c));
        }
    }
}

#[test]
fn a_page_that_asks_for_money_is_closed_and_the_time_saver_still_applies() {
    let mut cfg = config(false).prep;
    cfg.tp_recovery = TpRecoveryPolicy::DrinkOnly;
    let mut obs = PrepObservation { confirm_button: Some(NEXT), carrot_item_present: true, ..Default::default() };
    tap(PrepFlow::decide(StaminaRecovery, &cfg, &obs, 0), NEXT);
    cfg.time_saver_mode = true;
    obs.time_saver = Some(PrepToggle { enabled: false, button: (9, 4) });
    tap(PrepFlow::decide(PrepConfirm, &cfg, &obs, 0), (9, 4));
}

#[test]
fn default_still_selects_trainee_recommends_parents_and_switches_deck() {
    let mut cfg = AppConfig::default();
    assert!(!cfg.prep.preserve_current_parents_and_deck);
    cfg.prep.trainee_id = Some(105302);
    cfg.prep.deck_preset = Some(2);
    cfg.prep.borrow_card_id = Some(30149);
    let mut obs = PrepObservation {
        observed_trainee_id: Some(100101),
        trainee_grid: Some(trainee_card((1, 1))),
        deck_preset_button: Some((2, 2)),
        friend_slot_button: Some((3, 3)),
        legacy_summary: Some(LegacySummary {
            openers: [None, Some((4, 4))],
            recommend: Some((5, 5)),
            incomplete: true,
            ..Default::default()
        }),
        confirm_button: Some(NEXT),
        ..Default::default()
    };
    tap(PrepFlow::decide(PrepTrainee, &cfg.prep, &obs, 0), (1, 1));
    tap(PrepFlow::decide(PrepLegacy, &cfg.prep, &obs, 0), (5, 5));
    tap(PrepFlow::decide(PrepDeck, &cfg.prep, &obs, 0), (2, 2));
    obs.observed_deck_preset = Some(2);
    tap(PrepFlow::decide(PrepDeck, &cfg.prep, &obs, 0), (3, 3));
    cfg.prep.legacy_friend_filter.blue_stats = vec![LegacyBlueStat::Speed];
    tap(PrepFlow::decide(PrepLegacy, &cfg.prep, &obs, 0), (4, 4));
}
