//! Wave 3B calibration regression tests: CN vocabulary, scoped paid guards, 2-step StoryReader skip,
//! and shipped `control_layouts.json` deserialization + ROI invariants.

use std::path::PathBuf;
use std::sync::Arc;

use uma_core::{AnchorZone, PixelFormat, SceneId, StageRect, ViewportMapper};
use uma_vision::{AnchoredRegion, ButtonSpec, HsvRange, OcrTextBox};

use super::daily_bind::{DailySceneLayout, ShopRowSpec, populate_daily};
use super::standalone_bind::{StandaloneBindCtx, StandaloneSceneLayout, populate_standalone};
use super::{DefaultFrameObserver, ObservedControls};

const ANY: HsvRange = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 1.0], value: [0.0, 1.0] };
const WHITE: HsvRange = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.28], value: [0.70, 1.0] };

fn reg(corners: [f64; 4], zone: AnchorZone) -> AnchoredRegion {
    AnchoredRegion { corners, zone }
}

fn ocr(text: &str, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    OcrTextBox {
        text: text.into(),
        confidence: 0.99,
        rect_px: StageRect { x: x0, y: y0, width: x1.saturating_sub(x0).max(1), height: y1.saturating_sub(y0).max(1) },
    }
}

fn contrast_frame(w: u32, h: u32) -> (uma_core::Frame, ViewportMapper) {
    let mut buf = vec![240u8; (w * h * 4) as usize];
    for y in (0..h).step_by(8) {
        for x in 0..w {
            buf[(y * w + x) as usize * 4..][..4].copy_from_slice(&[20, 20, 20, 255]);
        }
    }
    (
        uma_core::Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) },
        ViewportMapper::from_size(w, h).unwrap(),
    )
}

#[test]
fn gacha_header_paid_strip_is_excluded_and_button_band_and_cm_paid_are_caught() {
    let (w, h) = (360, 640);
    let (frame, mapper) = contrast_frame(w, h);

    // Permanent top-right "付费" strip at y=0.01 must NOT poison a free-draw GachaMain screen.
    let header_only = vec![
        ocr("付费", [0.48, 0.01, 0.52, 0.03], w, h),
        ocr("9,999", [0.85, 0.01, 0.96, 0.03], w, h),
        ocr("1日1次免费", [0.40, 0.77, 0.60, 0.81], w, h),
    ];
    let mut c_free = ObservedControls::default();
    let amb = populate_daily(SceneId::GachaMain, true, None, None, &frame, &mapper, &header_only, 0.9, &mut c_free);
    assert!(!amb);
    assert!(!c_free.daily.as_ref().unwrap().paid_retry_required);

    // Button-band "付费" + "1500" (live CN guaranteed banner) triggers paid_retry_required.
    let btn_paid = vec![
        ocr("付费", [0.425, 0.809, 0.469, 0.822], w, h),
        ocr("1500", [0.494, 0.800, 0.585, 0.819], w, h),
    ];
    let mut c_paid = ObservedControls::default();
    let amb_paid = populate_daily(SceneId::GachaMain, true, None, None, &frame, &mapper, &btn_paid, 0.9, &mut c_paid);
    assert!(!amb_paid);
    assert!(c_paid.daily.as_ref().unwrap().paid_retry_required);

}

#[test]
fn shop_sold_out_recognizes_cn_exchanged_token_and_story_reader_two_step_skip() {
    let (w, h) = (360, 640);
    let (frame, mapper) = contrast_frame(w, h);
    let shop_layout = DailySceneLayout {
        shop_rows: vec![ShopRowSpec {
            name_region: reg([0.20, 0.42, 0.50, 0.50], AnchorZone::Scale),
            price_region: reg([0.52, 0.42, 0.70, 0.50], AnchorZone::Scale),
            buy_button: ButtonSpec { region: reg([0.75, 0.43, 0.92, 0.49], AnchorZone::Scale), background: ANY, min_coverage: 0.3, min_contrast: 0.2, expected_label: None },
            sold_out_marker: None,
            sold_out_button: None,
        }],
        ..Default::default()
    };
    let shop_boxes = vec![ocr("梦想光辉 已兑换", [0.22, 0.44, 0.46, 0.48], w, h), ocr("1,000", [0.54, 0.44, 0.66, 0.48], w, h)];
    let mut sc = ObservedControls::default();
    populate_daily(SceneId::LimitedShop, true, Some(&shop_layout), None, &frame, &mapper, &shop_boxes, 0.9, &mut sc);
    assert!(sc.daily.as_ref().unwrap().shop_offers[0].purchased);

    // Vertical StoryReader: step 1 closed -> returns menu toggle; step 2 open -> returns "跳过";
    // step 3 open with missing "跳过" -> does NOT toggle-loop.
    let st_layout = StandaloneSceneLayout {
        skip_menu_toggle: Some(ButtonSpec { region: reg([0.855, 0.922, 0.958, 0.984], AnchorZone::Bottom), background: WHITE, min_coverage: 0.4, min_contrast: 0.3, expected_label: None }),
        ..Default::default()
    };
    let run_sr = |boxes: &[OcrTextBox]| {
        let mut c = ObservedControls::default();
        populate_standalone(&StandaloneBindCtx {
            scene: SceneId::StoryReader, layout: Some(&st_layout), end_of_roster: None,
            expected_legacy_rows: 0, scanned_rows: &[],
            frame: &frame, mapper: &mapper, boxes, confidence: 0.9,
        }, &mut c);
        c.standalone.skip_story
    };
    let closed_boxes = vec![ocr("自动", [0.74, 0.94, 0.82, 0.97], w, h)];
    let toggle_pt = run_sr(&closed_boxes).expect("step 1 should tap hamburger toggle");
    assert!(toggle_pt.1 > 580);
    let open_boxes = vec![ocr("跳过", [0.88, 0.65, 0.94, 0.67], w, h), ocr("记录", [0.88, 0.88, 0.94, 0.90], w, h)];
    let skip_pt = run_sr(&open_boxes).expect("step 2 should tap expanded 跳过");
    assert!(skip_pt.1 < 460);
    let open_no_skip = vec![ocr("记录", [0.88, 0.88, 0.94, 0.90], w, h)];
    assert_eq!(run_sr(&open_no_skip), None, "must not toggle-loop when menu is already open");
}

#[test]
fn shipped_control_layouts_include_wave3b_daily_and_standalone_scenes() {
    let refs_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let loaded = DefaultFrameObserver::load_layouts_from_dir(&refs_dir).expect("load calibrated control_layouts.json");
    for scene in [
        SceneId::Home, SceneId::DailyMenu, SceneId::TeamTrials, SceneId::DailyRace, SceneId::LegendRace,
        SceneId::ClubHall, SceneId::PresentsMissions, SceneId::GachaMain,
        SceneId::ClubMembers, SceneId::StoryReader,
    ] {
        assert!(loaded.layouts.contains_key(&scene), "missing calibrated layout for {scene:?}");
    }
    let home_rp = loaded.layouts[&SceneId::Home].daily.as_ref().unwrap().rp_region.unwrap();
    assert_eq!(home_rp.corners, [0.735, 0.024, 0.800, 0.050]);
    assert_eq!(home_rp.zone, AnchorZone::Top);

    // Merged countdown+RP OCR boxes overlapping the tight rp_region strip H:MM:SS cleanly.
    let (w, h) = (360, 640);
    let (frame, mapper) = contrast_frame(w, h);
    let rp_layout = DailySceneLayout { rp_region: Some(home_rp), ..Default::default() };
    for (raw, want) in [("剩余0:00:005/5", Some(5)), ("剩余0：04:324/5", Some(4)), ("3/5", Some(3)), ("剩余0:00:00", None)] {
        let mut c = ObservedControls::default();
        let bx = if raw == "3/5" { ocr(raw, [0.74, 0.026, 0.79, 0.048], w, h) } else { ocr(raw, [0.615, 0.027, 0.799, 0.048], w, h) };
        populate_daily(SceneId::Home, true, Some(&rp_layout), None, &frame, &mapper, &[bx], 0.9, &mut c);
        assert_eq!(c.daily.as_ref().unwrap().rp_remaining, want, "raw={raw}");
    }
}

#[test]
fn a_compulsory_race_day_has_its_own_skill_button() {
    let layouts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs/control_layouts.json");
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(layouts).unwrap()).unwrap();
    let lobby = &json["cultivation_lobby"];
    let normal: uma_vision::ButtonSpec = serde_json::from_value(lobby["skill_open"].clone()).unwrap();
    let race_day: Vec<uma_vision::ButtonSpec> = serde_json::from_value(lobby["skill_open_variants"].clone()).unwrap();
    // 24 December, turn 31: the label stood at (209, 1110), and the usual place was bare.
    let holds = |spec: &uma_vision::ButtonSpec, x: f64, y: f64| {
        let [left, top, right, bottom] = spec.region.corners;
        (left..right).contains(&(x / 720.)) && (top..bottom).contains(&(y / 1280.))
    };
    assert!(holds(&normal, 600., 1020.) && !holds(&normal, 209., 1110.));
    assert_eq!(race_day.iter().filter(|spec| holds(spec, 209., 1110.)).count(), 1);
    assert!(race_day.iter().all(|spec| !holds(spec, 600., 1020.)));
}
