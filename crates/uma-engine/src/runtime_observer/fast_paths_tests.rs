use super::*;
use std::sync::Arc;
use uma_core::{AnchorZone, AppConfig, PixelFormat};
use uma_vision::{AnchoredRegion, ButtonSpec, HsvRange};

fn stripe_frame(w: u32, h: u32, paints: &[([f64; 4], [u8; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
    let mut bytes = vec![40u8; (w * h * 4) as usize];
    for (n, a, b) in paints {
        let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
        let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                let px = if (x + y) % 4 == 0 { *b } else { *a };
                bytes[i..i + 4].copy_from_slice(&px);
            }
        }
    }
    (
        Frame {
            frame_id: 42,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: 1000,
            bytes: Arc::from(bytes),
        },
        ViewportMapper::from_size(w, h).unwrap(),
    )
}

fn white_slot(corners: [f64; 4]) -> ButtonSpec {
    ButtonSpec {
        region: AnchoredRegion {
            corners,
            zone: AnchorZone::Scale,
        },
        background: HsvRange {
            hue_deg: [0.0, 360.0],
            saturation: [0.0, 0.20],
            value: [0.75, 1.0],
        },
        min_coverage: 0.45,
        min_contrast: 0.15,
        expected_label: None,
    }
}

#[test]
fn home_nav_fast_skips_when_modal_button_overlays_bottom_band_and_roi_hash_detects_change() {
    let (clean_frame, mapper) = stripe_frame(
        180,
        320,
        &[([0.50, 0.82, 0.88, 0.88], [100, 220, 40, 255], [250, 250, 250, 255])],
    );
    let (modal_frame, _) = stripe_frame(
        180,
        320,
        &[
            ([0.50, 0.82, 0.88, 0.88], [100, 220, 40, 255], [250, 250, 250, 255]),
            ([0.30, 0.89, 0.70, 0.955], [248, 248, 248, 255], [248, 248, 248, 255]),
        ],
    );
    let mut adv = white_slot([0.50, 0.82, 0.88, 0.88]);
    adv.background = HsvRange {
        hue_deg: [0.0, 360.0],
        saturation: [0.0, 1.0],
        value: [0.1, 1.0],
    };
    let layout = SceneControlLayout {
        advance: Some(adv),
        ..Default::default()
    };
    let rt = Mutex::new(crate::runtime_parity::state::RuntimeController::from_config(&AppConfig::default()));

    let c1 = try_observe_fast(
        SceneId::Home,
        &layout,
        &clean_frame,
        &mapper,
        FastObsCtx {
            runtime: &rt,
            boxes: &[],
        },
    );
    assert!(c1.is_some_and(|c| c.continue_button.is_some()));

    let c2 = try_observe_fast(
        SceneId::Home,
        &layout,
        &modal_frame,
        &mapper,
        FastObsCtx {
            runtime: &rt,
            boxes: &[],
        },
    );
    assert!(c2.is_none());

    // Local ROI gate unlocks early when pixels at the tapped coordinate change.
    let mut router = crate::ScenarioRouter::new(
        Default::default(),
        crate::Watchdog::new(5_000, 20_000, 60_000, 0),
    );
    let mut shifted_frame = clean_frame.clone();
    let buf = Arc::make_mut(&mut shifted_frame.bytes);
    buf.fill(250);
    let intent = uma_core::ActionIntent::Tap {
        x: 120,
        y: 272,
        reason: "tap test".into(),
    };
    router.note_nav_dispatched_with_roi(SceneId::Home, None, 1000, &intent, Some(&clean_frame));
    assert!(router.is_recent_nav_tap_with_frame(SceneId::Home, None, 120, 272, 1100, Some(&clean_frame)));
    assert!(!router.is_recent_nav_tap_with_frame(SceneId::Home, None, 120, 272, 1100, Some(&shifted_frame)));
}

fn region(corners: [f64; 4]) -> AnchoredRegion {
    AnchoredRegion { corners, zone: AnchorZone::Scale }
}

fn row(region: AnchoredRegion) -> uma_vision::RowBand {
    uma_vision::RowBand {
        region, badges: vec![], selected: None, selected_label_region: None, unselected_label_region: None,
    }
}


#[test]
fn attached_observer_releases_deck_portraits_on_source_and_capture_reset() {
    let portrait = region([0.1, 0.1, 0.4, 0.4]);
    let (frame, mapper) = stripe_frame(180, 320, &[
        ([0.1, 0.1, 0.25, 0.4], [100, 220, 40, 255], [250; 4]),
        ([0.1, 0.7, 0.3, 0.8], [250; 4], [250; 4]),
    ]);
    let mut selected = row(region([0.1, 0.7, 0.3, 0.8]));
    selected.selected = Some(uma_vision::ColorMarker {
        region: selected.region,
        present: white_slot(selected.region.corners).background,
        absent: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.20], value: [0.0, 0.2] },
    });
    let layout = SceneControlLayout {
        rows: vec![selected],
        selected_tile: Some(uma_vision::SelectedTileLayout {
            partners: vec![uma_vision::PartnerSlotLayout {
                portrait, bond_bar: None, type_badge: None, hint_badge: None, friendship_ring: None,
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    let cfg = AppConfig::default();
    let engine = EngineService::new(cfg.clone());
    let observe = DefaultFrameObserver {
        layouts: [(SceneId::Training, layout)].into(),
        ..Default::default()
    }.attach(&engine);
    let read = || observe(&frame, &mapper, true, SceneId::Training).selected_tile_detail.unwrap().partners;
    let seed = || {
        engine.runtime.lock().unwrap().vision_tracker.deck_vectors[2] =
            uma_vision::CardSignature::from_region(&frame, &mapper, portrait);
        assert_eq!(read()[0].deck_slot, Some(2));
    };
    seed();
    engine.switch_source(uma_core::StateSource::None);
    assert!(read().is_empty());
    seed();
    let _step = engine.frame_step.lock().unwrap();
    engine.reset_capture_instance(&cfg);
    assert!(read().is_empty());
}
