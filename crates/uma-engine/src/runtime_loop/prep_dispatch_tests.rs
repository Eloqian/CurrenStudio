//! Bundled portrait descriptors and button layouts, from settled pixels to device taps.
use super::{ScratchDir, hub_tests::session};
use crate::vision_prep::tests::{b, card_center, mk, paint_row, paint_signature};
use crate::{DefaultFrameObserver, EngineService};
use std::path::Path;
use std::sync::Arc;
use uma_core::{ActionIntent, AnchorZone, AppConfig, Frame, SceneId, ViewportMapper};
use uma_vision::{AnchoredRegion, OcrTextBox};

const W: u32 = 720;
const H: u32 = 1280;

fn observer() -> DefaultFrameObserver {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    DefaultFrameObserver::load_layouts_from_dir(&dir).unwrap()
}

fn step(svc: &EngineService, f: &Frame, page: &str, extra: Option<OcrTextBox>) -> ActionIntent {
    // Only OCR is supplied. Scene recognition reads the same immutable frame as the observer.
    let mut labels = vec![b(page, [0.3, 0.04, 0.7, 0.08], W, H)];
    labels.extend(extra);
    svc.runtime.lock().unwrap().cached_ocr_frame = Some((f.clone(), Arc::new(labels)));
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    svc.step_observed_frame(f, &mapper, true, f.frame_id * 100);
    svc.snapshot().latest_flow_intent.unwrap()
}

#[test]
fn a_session_that_never_read_the_wanted_name_starts_no_other_trainee() {
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    for confirmed in [100101, 100201] {
        let dir = ScratchDir::new();
        let mut cfg = AppConfig::default();
        cfg.prep.trainee_id = Some(100201);
        let (svc, dev) = session(cfg, &dir);
        let observer = observer();
        let index = observer.trainee_index.as_ref().unwrap();
        let mut grid = mk(W, H, &[]);
        let target = card_center(&mapper, 825.0, 4);
        paint_row(&mut grid, &mapper, 669.0, index, &[(0, 100101)]);
        paint_row(&mut grid, &mapper, 825.0, index, &[(4, 100201)]);

        let button = observer.layouts[&SceneId::PrepConfirm]
            .advance
            .as_ref()
            .unwrap();
        let launch = crate::vision_prep::rect_center(button.region.pixels(&mapper).unwrap());
        let label = [0.65, 0.915, 0.79, 0.930];
        let mut confirm = mk(
            W,
            H,
            &[
                (button.region.corners, [100, 220, 30, 255]),
                (label, [18, 18, 18, 255]),
            ],
        );
        confirm.frame_id = 2;
        let portrait = AnchoredRegion {
            corners: [0.055, 0.24, 0.215, 0.33],
            zone: AnchorZone::Scale,
        };
        paint_signature(&mut confirm, &mapper, portrait, index, confirmed);
        svc.set_frame_observer(Some(observer.attach(&svc)));
        // This session began on the list, so the last page has to name the trainee.
        let intent = step(&svc, &grid, "选择养成优俊少女", None);
        assert_eq!(*dev.tap_points.lock().unwrap(), [target], "{intent:?}");

        let intent = step(
            &svc,
            &confirm,
            "最终确认",
            Some(b("开始养成！", label, W, H)),
        );
        assert_eq!(
            svc.runtime.lock().unwrap().vision_tracker.uma_id,
            Some(confirmed as i32)
        );
        if confirmed == 100201 {
            assert_eq!(
                *dev.tap_points.lock().unwrap(),
                [target, launch],
                "{intent:?}"
            );
        } else {
            // Another one is no stop. The start is left, and home leads to the list again.
            assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}");
            assert_eq!(*dev.tap_points.lock().unwrap(), [target]);
        }
    }
}

#[test]
fn friend_picker_requires_all_four_diamonds_on_the_configured_portrait() {
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    let dir = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.prep.borrow_card_id = Some(30184);
    cfg.prep.require_mlb_friend = true;
    let (svc, dev) = session(cfg, &dir);
    let observer = observer();
    let index = observer.support_index.as_ref().unwrap();
    let cy = 0.2307 + 2.0 * 0.1366;
    let dy = cy + 0.0413;
    let portrait = AnchoredRegion {
        corners: [0.0712, cy - 0.0341, 0.1723, cy + 0.0209],
        zone: AnchorZone::Scale,
    };
    let marks: Vec<_> = (0..4)
        .map(|i| {
            let x = 0.0671 + f64::from(i) * 0.0157;
            ([x - 0.004, dy - 0.004, x + 0.004, dy + 0.004], [20, 226, 242, 255])
        })
        .collect();
    let render = |n| {
        let mut frame = mk(W, H, &marks[..n]);
        paint_signature(&mut frame, &mapper, portrait, index, 30184);
        frame
    };
    let partial = render(3);
    let mut full = render(4);
    full.frame_id = 2;
    svc.set_frame_observer(Some(observer.attach(&svc)));
    let intent = step(&svc, &partial, "选择好友协助卡", None);
    assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}");
    assert!(dev.tap_points.lock().unwrap().is_empty());
    let intent = step(&svc, &full, "选择好友协助卡", None);
    let taps = dev.tap_points.lock().unwrap();
    assert_eq!(taps.len(), 1, "{intent:?}");
    assert_eq!(taps[0].0, 324, "{intent:?}");
    assert!((642..=648).contains(&taps[0].1), "{intent:?} -> {:?}", taps[0]);
}

#[test]
fn a_payment_dialog_with_only_a_green_button_is_never_answered() {
    let dir = ScratchDir::new();
    let (svc, dev) = session(AppConfig::default(), &dir);
    svc.set_frame_observer(Some(observer().attach(&svc)));
    let button = [0.58, 0.62, 0.83, 0.69];
    let frame = mk(W, H, &[([0.0, 0.0, 1.0, 1.0], [30, 30, 30, 255]), (button, [100, 220, 30, 255])]);
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    let title = b("购买宝石", [0.35, 0.29, 0.65, 0.34], W, H);
    assert!(!crate::vision_prep::payment_dialog(&frame, &mapper, std::slice::from_ref(&title)));
    let labels = vec![title, b("确定", button, W, H)];
    svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(labels)));
    svc.step_observed_frame(&frame, &mapper, true, 100);
    assert!(matches!(svc.snapshot().latest_flow_intent, Some(ActionIntent::Wait { .. })));
    assert!(dev.tap_points.lock().unwrap().is_empty());
}

/// Nobody offers the card, and an empty list needs no swipe. Only the refreshes say that the search moves on.
#[test]
fn a_long_search_through_refreshed_lists_is_no_stall() {
    let dir = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.prep.borrow_card_id = Some(30184);
    let (svc, dev) = session(cfg, &dir);
    svc.set_frame_observer(Some(observer().attach(&svc)));
    {
        let mut rt = svc.runtime.lock().unwrap();
        rt.recovery.bind_app("org.example.game", 0);
        rt.recovery.use_injected_time();
    }
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    let button = [0.56, 0.84, 0.86, 0.90];
    let mut stopped_at = None;
    for id in 1..=500u64 {
        // Another list after every refresh.
        let refreshed = dev.tap_points.lock().unwrap().len() as u8;
        let mut frame = mk(W, H, &[([0.3, 0.3, 0.6, 0.5], [refreshed, 90, 90, 255]), (button, [248, 248, 248, 255])]);
        (frame.frame_id, frame.captured_at_ms) = (id, id * 1_000);
        let labels = vec![b("选择好友协助卡", [0.35, 0.04, 0.65, 0.065], W, H),
            b("无符合筛选条件的好友", [0.25, 0.45, 0.75, 0.48], W, H), b("刷新列表", [0.60, 0.85, 0.82, 0.89], W, H)];
        svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(labels)));
        svc.step_observed_frame(&frame, &mapper, true, id * 1_000);
        if svc.snapshot().run_status != crate::SessionRunStatus::Running {
            stopped_at = Some((refreshed, serde_json::to_value(svc.snapshot().run_status).unwrap()["reason_code"].clone()));
            break;
        }
    }
    assert_eq!(stopped_at, Some((10, "borrow_card_missing".into())));
}

/// Pictures on which a start stood still or stopped although the game was ready to go on.
#[test]
#[ignore = "requires private CURREN_PREP_FRAMES and CURREN_DATA_DIR"]
fn recorded_pages_that_held_up_a_start_are_passed() {
    let data = std::path::PathBuf::from(std::env::var_os("CURREN_DATA_DIR").unwrap());
    let records = std::path::PathBuf::from(std::env::var_os("CURREN_PREP_FRAMES").unwrap());
    let refs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    for (picture, tier, expected) in [
        ("uaf-live-20261223/live/p03-prep/frames/214034-032", 0, "continue with current parents"),
        ("auto-20261225/live/ab-two/frames/232819-659", 0, "continue with current parents"),
        ("uaf-live-20261223/live/md-setup-trainee-top/frames/150519-027", 0, "recheck before stopping"),
        ("uaf-live-20261223/live/md-setup-trainee-top/frames/150531-038", 0, "keep the parents"),
        ("uaf-live-20261223/live/p04-prep/frames/214111-087", 0, "start with current deck"),
        ("uaf-live-20261223/live/p02-prep/frames/213600-254", 1, "confirm career mode"),
        ("uaf-live-20261223/live/p02-prep/frames/213600-254", 0, "select event difficulty"),
        ("uaf-live-20261223/live/yi-run/frames/134046-438", 0, "spend"),
    ] {
        let dir = ScratchDir::new();
        let mut cfg = AppConfig::default();
        cfg.prep.preserve_current_parents_and_deck = true;
        cfg.prep.event_difficulty_tier = tier;
        cfg.prep.tp_recovery = uma_core::TpRecoveryPolicy::DrinkOnly;
        let (svc, _) = session(cfg, &dir);
        svc.attach_runtime_resources(crate::RuntimeResourcePaths {
            ort_dll: Some(data.join("sidecars/onnxruntime.dll")), ocr_models: Some(data.join("ocr")),
        });
        svc.load_vision_references_from_dir(&refs).unwrap();
        svc.set_frame_observer(Some(observer().attach(&svc)));
        let mut frame = uma_device::load_frame_png(&records.join(format!("{picture}.png"))).unwrap();
        (frame.frame_id, frame.captured_at_ms) = (1, 1_000);
        svc.step_observed_frame(&frame, &mapper, true, 1_000);
        let reason = match svc.snapshot().latest_flow_intent.unwrap() {
            ActionIntent::Tap { reason, .. } | ActionIntent::Wait { reason, .. } | ActionIntent::Stop { reason } => reason,
            ActionIntent::ConsumableTap { action_key, .. } if action_key.starts_with("prep-tp-drink-1-tp30-") => "spend".into(),
            other => format!("{other:?}"),
        };
        assert_eq!(reason, expected, "{picture}");
    }
}
