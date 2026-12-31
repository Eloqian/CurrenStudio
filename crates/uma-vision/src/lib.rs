//! Cold-observation computer vision primitives (zero side effects, zero input authority).

pub mod aptitude_status;
pub mod button_probe;
pub mod card_matcher;
mod career_end;
mod factor_order;
pub use career_end::{CareerEndCards, career_end_cards};
pub use factor_order::{FactorOrderPage, OrderPrice, OrderRow, factor_order_dialog};
mod color_probe;
pub mod chrome;
mod concert;
pub mod daily_cn;
mod dbnet;
pub mod event_panel;
mod modal_prescreen;
pub mod evo_scan;
mod factor_price;
pub mod factor_scan;
pub mod formation_modal;
pub mod legacy_factors;
pub mod list_scanner;
pub mod list_scroll;
pub mod ocr;
pub mod ocr_norm;
pub mod official_auto;
pub mod paddock_and_evo;
pub mod paddock_style;
pub mod race_jewels;
pub mod race_list_scan;
mod region;
pub mod scene;
mod screen_fallbacks;
pub mod skill_scan;
mod skill_scrollbar;
pub mod skip_probe;
pub mod structural_screen;
pub mod trainee_conditions;
mod tp_receipt;
pub use tp_receipt::{TpRecoveryItem, TpRecoveryResult, tp_recovery_result};
pub mod training_scan;
pub mod turn_reader;
pub mod uaf_vision;
pub mod universal_modal;
pub mod veteran_scan;
pub use button_probe::{
    ButtonHit, ButtonSpec, ConfirmCancelModal, probe_button, probe_button_with_ocr,
    probe_confirm_cancel_modal, probe_slot_grid,
};
pub use card_matcher::{
    BondBarSpec, CARD_SIG_SIDE, CardSignature, CardSignatureIndex, DeckGridLayout, DeckSlotSpec,
    ObservedDeckSlot, ObservedPartner, PartnerSlotLayout, match_slot_vectors, observe_deck_grid,
    observe_partner_slot,
};
pub use color_probe::{ColorMarker, HsvRange};
pub use factor_scan::{
    FactorResultLayout, ObservedFactorRow, ObservedFactorScreen, observe_factor_result,
};
pub use list_scanner::{RowBand, ScannedRow, ScrollDelta, detect_selected_training_slot, observe_row_selection, scan_rows, scroll_delta};
pub use list_scroll::{
    PixelScrollDelta, ScrollFeedback, ScrollTrackConfig, measure_strip_scroll,
    reverse_scroll_feedback,
};
pub use ocr::{OcrEngine, OcrError, OcrTextBox};
pub use ocr_norm::{
    normalize_cn_event_title_ocr, normalize_cn_skill_ocr, normalize_event_title_box_text,
    normalize_skill_box_text,
};
pub use evo_scan::{ObservedEvolutionOption, ObservedSkillEvolution, observe_skill_evolution};
pub use paddock_and_evo::{
    ObservedOutingModal, ObservedPaddock, SkillEvolutionHit, observe_paddock, probe_outing_modal,
    probe_skill_evolution,
};
pub use race_list_scan::{
    ObservedRaceCard, ObservedRaceGrade, ObservedRaceList, observe_goal_fan_urgency,
    observe_goal_fan_urgency_with_ocr, observe_race_list,
};
pub use region::AnchoredRegion;
pub use scene::{
    MAX_SCENE_TEMPLATES, RegionSignature, SCENE_SIG_FORMAT, SCENE_SIG_LEN,
    SCENE_SIG_SCHEMA_VERSION, SCENE_SIG_SIDE, SceneRecognizer, SceneSignature,
    SceneSignatureBundle, SceneSignatureTemplate, is_goal_report, is_race_rank_overlay, is_race_standings,
};
pub use skill_scan::{
    ObservedScrollbar, ObservedSkillShop, SkillPlusState, SkillShopCard, SkillShopLayout,
    observe_skill_shop, observe_skill_shop_with_ocr,
};
pub use skill_scrollbar::probe_skill_scrollbar;
pub use skip_probe::{ShortenState, SkipSpeedState, probe_in_race_skip_button};
pub use training_scan::{
    EnergyPreviewBar, ObservedTileDetail, SelectedTileLayout, TilePartnerRefs,
    observe_selected_tile,
};
pub use turn_reader::{
    EnergyBar, HudLayout, HudObservation, MoodIndicator, TrainingLayout, TrainingProjection,
    TurnLayout, VisionTurnObservation,
};
pub use uaf_vision::{uaf_badge_is_one, uaf_badge_shown, uaf_preview_landed, uaf_preview_still, uaf_selected_training, uaf_training_rows, uaf_training_tap,
    UAF_ASSET_SCHEMA_VERSION, UAF_SUBPAGE_CONCERT_PROMPT, UAF_SUBPAGE_CONSULT_CONFIRM,
    UAF_SUBPAGE_CONSULT_IDLE, UAF_SUBPAGE_HEAT_CUTIN, UAF_SUBPAGE_OVERVIEW_LEVELS,
    UAF_SUBPAGE_TOURNAMENT_CUTIN, UAF_SUBPAGE_TOURNAMENT_OPEN, UAF_SUBPAGE_TOURNAMENT_RESULT,
    UafColorClassifier, UafConsultationObservation, UafLexicon, UafLobbyObservation, UafRoiLayout,
    UafSportOverviewObservation, UafTournamentResultObservation, UafTrainingObservation,
    UafPrompt, observe_uaf_prompt, classify_uaf_color, observe_uaf_consultation, observe_uaf_lobby, observe_uaf_sport_overview,
    observe_uaf_tournament_result, observe_uaf_training, probe_uaf_scene_tag,
};
pub use universal_modal::{
    RerollCost, UniversalScreenHit, classify_universal_screen, is_disabled_green_button, is_green_button, is_white_button,
};
pub use veteran_scan::{ObservedVeteranRow, ObservedVeteranScreen, observe_veteran_screen};

pub use uma_assets::{
    AssetEntry, AssetError, AssetKind, AssetManifest, load_and_verify_manifest, load_and_verify_skill_manifest, read_catalog_members, sha256_file,
};
use uma_core::{AnchorZone, Frame, PixelFormat, SceneId, StageRect, ViewportMapper};

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenSnapshot {
    pub frame_id: u64,
    pub scene: SceneId,
    pub confidence: f32,
    pub stable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbMean {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HsvColor {
    pub h_deg: f32,
    pub s: f32,
    pub v: f32,
}

impl RgbMean {
    pub fn to_hsv(self) -> HsvColor {
        let r = self.r / 255.0;
        let g = self.g / 255.0;
        let b = self.b / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;

        let h_deg = if delta <= 1e-6 {
            0.0
        } else if (max - r).abs() < 1e-6 {
            60.0 * (((g - b) / delta).rem_euclid(6.0))
        } else if (max - g).abs() < 1e-6 {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        let s = if max <= 1e-6 { 0.0 } else { delta / max };
        HsvColor { h_deg, s, v: max }
    }
}

/// Computes mean RGB inside a canonical 720x1280 ROI mapped onto native pixels without resizing the full frame.
pub fn sample_region_mean_rgb(
    frame: &Frame,
    mapper: &ViewportMapper,
    canon_rect: (f64, f64, f64, f64),
    zone: AnchorZone,
) -> Option<RgbMean> {
    let expected = frame.expected_byte_len()?;
    if frame.bytes.len() < expected || frame.width == 0 || frame.height == 0 {
        return None;
    }
    let (x1, y1) = mapper.to_device(canon_rect.0, canon_rect.1, zone);
    let (x2, y2) = mapper.to_device(canon_rect.2, canon_rect.3, zone);
    let min_x = x1.min(x2).max(0) as u32;
    let max_x = (x1.max(x2) + 1).clamp(1, frame.width as i32) as u32;
    let min_y = y1.min(y2).max(0) as u32;
    let max_y = (y1.max(y2) + 1).clamp(1, frame.height as i32) as u32;

    let ch = frame.channels();
    let stride = frame.width as usize * ch;
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;

    for y in min_y..max_y {
        let row_off = y as usize * stride;
        for x in min_x..max_x {
            let idx = row_off + x as usize * ch;
            let (r, g, b) = match frame.format {
                PixelFormat::Rgba8 => (frame.bytes[idx], frame.bytes[idx + 1], frame.bytes[idx + 2]),
                PixelFormat::Bgr8 => (frame.bytes[idx + 2], frame.bytes[idx + 1], frame.bytes[idx]),
            };
            sum_r += r as u64;
            sum_g += g as u64;
            sum_b += b as u64;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    Some(RgbMean {
        r: sum_r as f32 / count as f32,
        g: sum_g as f32 / count as f32,
        b: sum_b as f32 / count as f32,
    })
}

/// Checks whether consecutive frames have settled inside a canonical ROI.
#[derive(Debug, Clone)]
pub struct StabilityGate {
    max_mean_diff: f32,
    required_settled_pairs: u32,
    settled_pairs: u32,
    last_frame_id: Option<u64>,
}

fn rect_mean_diff(prev: &Frame, curr: &Frame, rect: StageRect) -> Option<f32> {
    if rect.width == 0
        || rect.height == 0
        || rect.x.checked_add(rect.width)? > curr.width
        || rect.y.checked_add(rect.height)? > curr.height
    {
        return None;
    }
    let ch = curr.channels();
    let stride = curr.width as usize * ch;
    let area = u64::from(rect.width) * u64::from(rect.height);
    let step = if area > 65_536 {
        (((area as f64) / 32_768.0).sqrt().ceil() as usize).max(1)
    } else {
        1
    };
    let mut diff_sum = 0u64;
    let mut channels_counted = 0u64;
    for y in (rect.y..rect.y + rect.height).step_by(step) {
        let row_off = y as usize * stride;
        for x in (rect.x..rect.x + rect.width).step_by(step) {
            let idx = row_off + x as usize * ch;
            for c in 0..3 {
                diff_sum += prev.bytes[idx + c].abs_diff(curr.bytes[idx + c]) as u64;
                channels_counted += 1;
            }
        }
    }
    (channels_counted > 0).then(|| diff_sum as f32 / channels_counted as f32)
}

impl StabilityGate {
    pub fn new(max_mean_diff: f32, required_settled_pairs: u32) -> Self {
        Self {
            max_mean_diff,
            required_settled_pairs: required_settled_pairs.max(1),
            settled_pairs: 0,
            last_frame_id: None,
        }
    }

    /// Report explicit capture loss or a changed transform here. Frame IDs are
    /// globally assigned, so a numeric gap alone does not indicate an outage.
    pub fn reset(&mut self) {
        self.settled_pairs = 0;
        self.last_frame_id = None;
    }

    fn frames_compatible(&self, prev: &Frame, curr: &Frame) -> bool {
        if curr.frame_id <= prev.frame_id
            || self.last_frame_id.is_some_and(|last| curr.frame_id <= last)
            || prev.width != curr.width
            || prev.height != curr.height
            || prev.format != curr.format
        {
            return false;
        }
        curr.expected_byte_len()
            .is_some_and(|exp| prev.bytes.len() >= exp && curr.bytes.len() >= exp)
    }

    fn finish_diff(&mut self, frame_id: u64, diff: f32) -> (bool, f32) {
        self.last_frame_id = Some(frame_id);
        if diff <= self.max_mean_diff {
            self.settled_pairs = self.settled_pairs.saturating_add(1);
        } else {
            self.settled_pairs = 0;
        }
        (self.settled_pairs >= self.required_settled_pairs, diff)
    }

    pub fn update(
        &mut self,
        prev: &Frame,
        curr: &Frame,
        mapper: &ViewportMapper,
        canon_rect: (f64, f64, f64, f64),
        zone: AnchorZone,
    ) -> Option<(bool, f32)> {
        if !self.frames_compatible(prev, curr) {
            self.reset();
            return None;
        }
        let (x1, y1) = mapper.to_device(canon_rect.0, canon_rect.1, zone);
        let (x2, y2) = mapper.to_device(canon_rect.2, canon_rect.3, zone);
        let min_x = x1.min(x2).max(0) as u32;
        let max_x = (x1.max(x2) + 1).clamp(1, curr.width as i32) as u32;
        let min_y = y1.min(y2).max(0) as u32;
        let max_y = (y1.max(y2) + 1).clamp(1, curr.height as i32) as u32;
        let rect = StageRect {
            x: min_x,
            y: min_y,
            width: max_x.saturating_sub(min_x),
            height: max_y.saturating_sub(min_y),
        };
        let mean_diff = rect_mean_diff(prev, curr, rect)?;
        Some(self.finish_diff(curr.frame_id, mean_diff))
    }

    /// Evaluate consecutive stability across explicit scene-invariant ROIs using max-region MAD.
    pub fn update_regions(
        &mut self,
        prev: &Frame,
        curr: &Frame,
        mapper: &ViewportMapper,
        regions: &[AnchoredRegion],
    ) -> Option<(bool, f32)> {
        if regions.is_empty() {
            return self.update(prev, curr, mapper, (0.0, 0.0, 720.0, 1280.0), AnchorZone::Scale);
        }
        if !self.frames_compatible(prev, curr) {
            self.reset();
            return None;
        }
        let mut max_diff = 0.0f32;
        for region in regions {
            let Some(rect) = region.pixels(mapper) else {
                self.reset();
                return None;
            };
            let Some(diff) = rect_mean_diff(prev, curr, rect) else {
                self.reset();
                return None;
            };
            max_diff = max_diff.max(diff);
        }
        Some(self.finish_diff(curr.frame_id, max_diff))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn solid_frame(id: u64, w: u32, h: u32, rgb: (u8, u8, u8)) -> Frame {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let (chunks, _) = buf.as_chunks_mut::<4>();
        for px in chunks {
            px[0] = rgb.0;
            px[1] = rgb.1;
            px[2] = rgb.2;
            px[3] = 255;
        }
        Frame {
            frame_id: id,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: id * 33,
            bytes: Arc::from(buf),
        }
    }

    #[test]
    fn region_sampler_and_hsv_work_across_formats() {
        let mapper = ViewportMapper::from_size(1440, 2560).unwrap();
        let frame = solid_frame(1, 1440, 2560, (240, 60, 60));
        let mean = sample_region_mean_rgb(&frame, &mapper, (100.0, 100.0, 200.0, 200.0), AnchorZone::Scale).unwrap();
        assert!((mean.r - 240.0).abs() < 0.1);
        assert!((mean.g - 60.0).abs() < 0.1);
        let hsv = mean.to_hsv();
        assert!(hsv.h_deg < 1.0);
        assert!((hsv.s - 0.75).abs() < 0.01);
    }

    #[test]
    fn stability_gate_rejects_moving_frames_and_accepts_settled() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let f1 = solid_frame(1, 720, 1280, (10, 20, 30));
        let f2 = solid_frame(2, 720, 1280, (90, 90, 90));
        let f3 = solid_frame(3, 720, 1280, (91, 90, 90));

        let mut gate = StabilityGate::new(2.0, 1);
        let (ok12, diff12) = gate
            .update(&f1, &f2, &mapper, (200.0, 200.0, 400.0, 400.0), AnchorZone::Center)
            .unwrap();
        assert!(!ok12);
        assert!(diff12 > 50.0);

        let (ok23, diff23) = gate
            .update(&f2, &f3, &mapper, (200.0, 200.0, 400.0, 400.0), AnchorZone::Center)
            .unwrap();
        assert!(ok23);
        assert!(diff23 < 1.0);
    }

    #[test]
    fn stability_gate_requires_advancing_frame_id_and_resets_on_truncation() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let f1 = solid_frame(10, 720, 1280, (50, 50, 50));
        let f2 = solid_frame(11, 720, 1280, (50, 50, 50));
        let mut gate = StabilityGate::new(2.0, 2);

        // First settled pair (10 -> 11): settled_pairs = 1 (< 2)
        assert_eq!(
            gate.update(&f1, &f2, &mapper, (100.0, 100.0, 200.0, 200.0), AnchorZone::Center).map(|v| v.0),
            Some(false)
        );
        // Replaying same frame_id must reset rather than advance stability count
        assert!(gate.update(&f1, &f2, &mapper, (100.0, 100.0, 200.0, 200.0), AnchorZone::Center).is_none());

        let f3 = solid_frame(12, 720, 1280, (50, 50, 50));
        assert_eq!(
            gate.update(&f2, &f3, &mapper, (100.0, 100.0, 200.0, 200.0), AnchorZone::Center).map(|v| v.0),
            Some(false)
        );
        let mut truncated = solid_frame(13, 720, 1280, (50, 50, 50));
        truncated.bytes = Arc::from(vec![0u8; 16]);
        assert!(gate.update(&f3, &truncated, &mapper, (100.0, 100.0, 200.0, 200.0), AnchorZone::Center).is_none());

        let f4 = solid_frame(14, 720, 1280, (50, 50, 50));
        assert_eq!(
            gate.update(&f3, &f4, &mapper, (100.0, 100.0, 200.0, 200.0), AnchorZone::Center).map(|v| v.0),
            Some(false)
        );
        let later = Frame { frame_id: 29, ..f4.clone() };
        assert_eq!(gate.update_regions(&f4, &later, &mapper, &[]).map(|v| v.0), Some(true));
        gate.reset();
        let fresh = Frame { frame_id: 49, ..later.clone() };
        assert_eq!(gate.update_regions(&later, &fresh, &mapper, &[]).map(|v| v.0), Some(false));
    }

    #[test]
    fn stability_gate_regions_ignore_outside_motion_and_catch_single_region_change() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let paint_rect = |f: &mut Frame, y0: u32, y1: u32, rgb: [u8; 3]| {
            let bytes = Arc::make_mut(&mut f.bytes);
            for y in y0..y1 {
                for x in 0..720u32 {
                    let off = (y as usize * 720 + x as usize) * 4;
                    bytes[off..off + 3].copy_from_slice(&rgb);
                }
            }
        };
        let top = AnchoredRegion { corners: [0.05, 0.02, 0.95, 0.10], zone: AnchorZone::Top };
        let bot = AnchoredRegion { corners: [0.05, 0.85, 0.95, 0.95], zone: AnchorZone::Bottom };
        let f1 = solid_frame(1, 720, 1280, (40, 40, 40));
        let mut f2 = solid_frame(2, 720, 1280, (40, 40, 40));
        paint_rect(&mut f2, 300, 600, [200, 10, 10]); // outside motion (3D char)
        let mut f3 = solid_frame(3, 720, 1280, (40, 40, 40));
        paint_rect(&mut f3, 300, 600, [10, 200, 10]); // outside motion continues
        let mut f4 = solid_frame(4, 720, 1280, (40, 40, 40));
        paint_rect(&mut f4, 1100, 1200, [240, 240, 240]); // motion inside `bot`

        let mut gate = StabilityGate::new(2.0, 2);
        assert_eq!(gate.update_regions(&f1, &f2, &mapper, &[top, bot]).map(|v| v.0), Some(false));
        assert_eq!(gate.update_regions(&f2, &f3, &mapper, &[top, bot]).map(|v| v.0), Some(true));
        let (ok, diff) = gate.update_regions(&f3, &f4, &mapper, &[top, bot]).unwrap();
        assert!(!ok && diff > 50.0);
    }

    #[test]
    fn stability_gate_handles_large_full_frame_with_strided_sampling() {
        let mapper = ViewportMapper::from_size(1080, 1920).unwrap();
        let f1 = solid_frame(1, 1080, 1920, (40, 40, 40));
        let f2 = solid_frame(2, 1080, 1920, (40, 40, 40));
        let mut gate = StabilityGate::new(2.0, 1);
        assert_eq!(gate.update_regions(&f1, &f2, &mapper, &[]).map(|v| v.0), Some(true));
        let mut f3 = solid_frame(3, 1080, 1920, (40, 40, 40));
        let bytes = Arc::make_mut(&mut f3.bytes);
        for px in bytes.as_chunks_mut::<4>().0 {
            px[0] = 200;
        }
        let (settled, diff) = gate.update_regions(&f2, &f3, &mapper, &[]).unwrap();
        assert!(!settled && diff > 20.0);
    }
}
