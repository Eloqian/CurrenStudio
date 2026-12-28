use super::*;
use std::sync::Arc;
use uma_core::{AnchorZone, PixelFormat, StageRect};

pub(super) fn rows(count: usize) -> Vec<crate::RowBand> {
    let (start, step) = if count == 6 { (0.012, 0.163) } else { (0.056, 0.178) };
    (0..count).map(|i| {
        let left = start + i as f64 * step;
        crate::RowBand {
            region: AnchoredRegion {
                corners: [left, 0.76, left + step - 0.004, 0.90],
                zone: AnchorZone::Bottom,
            },
            badges: vec![],
            selected: None,
            selected_label_region: None,
            unselected_label_region: None,
        }
    }).collect()
}

fn blank(w: u32, h: u32) -> Frame {
    Frame {
        frame_id: 1,
        width: w,
        height: h,
        captured_at_ms: 0,
        format: PixelFormat::Rgba8,
        bytes: Arc::from(vec![30u8; (w * h * 4) as usize]),
    }
}

fn paint_bar(frame: &mut Frame, mapper: &ViewportMapper, region: AnchoredRegion, split1: f32, split2: f32, preview_rgb: [u8; 3]) {
    let rect = region.pixels(mapper).unwrap();
    let w = frame.width as usize;
    let bytes = Arc::make_mut(&mut frame.bytes);
    for y in 0..rect.height {
        for x in 0..rect.width {
            let frac = x as f32 / rect.width as f32;
            let rgb = if frac < split1 {
                [20, 170, 250] // cyan remaining
            } else if frac < split2 {
                preview_rgb
            } else {
                [50, 50, 50] // track
            };
            let off = ((rect.y + y) as usize * w + (rect.x + x) as usize) * 4;
            bytes[off..off + 3].copy_from_slice(&rgb);
        }
    }
}


#[test]
fn selected_tile_reads_energy_delta_and_ocr_fields_across_resolutions() {
    let bar_region = AnchoredRegion { corners: [0.25, 0.08, 0.75, 0.10], zone: AnchorZone::Top };
    let gain0 = AnchoredRegion { corners: [0.10, 0.65, 0.18, 0.69], zone: AnchorZone::Bottom };
    let fail_r = AnchoredRegion { corners: [0.10, 0.71, 0.19, 0.75], zone: AnchorZone::Bottom };
    let lv_r = AnchoredRegion { corners: [0.05, 0.60, 0.12, 0.64], zone: AnchorZone::Bottom };
    let layout = SelectedTileLayout {
        stat_gains: [Some(gain0), None, None, None, None],
        fail_rate: Some(fail_r),
        facility_level: Some(lv_r),
        energy_preview: Some(EnergyPreviewBar {
            region: bar_region,
            remaining: HsvRange { hue_deg: [190.0, 215.0], saturation: [0.6, 1.0], value: [0.6, 1.0] },
            consume_preview: HsvRange { hue_deg: [340.0, 20.0], saturation: [0.6, 1.0], value: [0.6, 1.0] },
            gain_preview: HsvRange { hue_deg: [100.0, 140.0], saturation: [0.6, 1.0], value: [0.6, 1.0] },
            track: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.15], value: [0.1, 0.35] },
        }),
        ..Default::default()
    };

    for (w, h) in [(720, 1280), (2160, 3840)] {
        let mut frame = blank(w, h);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        paint_bar(&mut frame, &mapper, bar_region, 0.50, 0.70, [240, 30, 30]);
        let box_for = |r: AnchoredRegion, txt: &str| {
            let px = r.pixels(&mapper).unwrap();
            OcrTextBox {
                text: txt.into(),
                confidence: 0.96,
                rect_px: StageRect {
                    x: px.x + 2,
                    y: px.y + 2,
                    width: px.width.saturating_sub(4).max(1),
                    height: px.height.saturating_sub(4).max(1),
                },
            }
        };
        let boxes = vec![box_for(gain0, "+24"), box_for(fail_r, "12%"), box_for(lv_r, "Lv.4")];
        let obs = observe_selected_tile(
            0, &frame, &mapper, &layout, &boxes, 0.9,
            TilePartnerRefs {
                rows: &rows(5),
                deck_vectors: &Default::default(),
                npc_vectors: &Default::default(),
                ocr: None,
                five_status: [None; 5],
            },
        );
        assert_eq!(obs.stat_gains[0], Some(24));
        assert_eq!(obs.fail_rate, Some(12));
        assert_eq!(obs.facility_level, Some(4));
        assert!((obs.vital_delta_pct.unwrap() - (-20.0)).abs() < 1.5);
    }
}

#[test]
fn unique_parsed_handles_split_fail_rate_cn_level_and_gain_ink() {
    let mut frame = blank(720, 1280);
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let g0 = AnchoredRegion { corners: [0.05, 0.62, 0.19, 0.65], zone: AnchorZone::Scale };
    let g1 = AnchoredRegion { corners: [0.21, 0.62, 0.35, 0.65], zone: AnchorZone::Scale };
    let fail_r = AnchoredRegion { corners: [0.03, 0.71, 0.97, 0.75], zone: AnchorZone::Bottom };
    let lv_r = AnchoredRegion { corners: [0.08, 0.82, 0.92, 0.85], zone: AnchorZone::Bottom };
    // Paint orange ink into g0 so g0 is NOT blank while g1 remains blank.
    let r0 = g0.pixels(&mapper).unwrap();
    let bytes = Arc::make_mut(&mut frame.bytes);
    for y in r0.y..r0.y + r0.height {
        for x in r0.x..r0.x + r0.width {
            let off = (y as usize * 720 + x as usize) * 4;
            bytes[off..off + 3].copy_from_slice(&[255, 130, 10]);
        }
    }
    let mk_box = |x, y, w, h, txt: &str| OcrTextBox {
        text: txt.into(),
        confidence: 0.95,
        rect_px: StageRect { x, y, width: w, height: h },
    };
    let boxes = vec![
        mk_box(40, 920, 60, 20, "失败率"),
        mk_box(110, 920, 40, 20, "0%"),
        mk_box(60, 1060, 60, 20, "等级1"),
    ];
    let layout = SelectedTileLayout {
        stat_gains: [Some(g0), Some(g1), None, None, None],
        gain_ink: Some(HsvRange {
            hue_deg: [10.0, 50.0],
            saturation: [0.55, 1.0],
            value: [0.80, 1.0],
        }),
        fail_rate: Some(fail_r),
        facility_level: Some(lv_r),
        ..Default::default()
    };
    let obs = observe_selected_tile(
        0, &frame, &mapper, &layout, &boxes, 0.9,
        TilePartnerRefs { rows: &rows(5), deck_vectors: &Default::default(),
            npc_vectors: &Default::default(), ocr: None, five_status: [None; 5],
        },
    );
    // g0 has ink but unreadable OCR -> None (never fabricated 0); g1 has 0 ink & panel_rendered -> Some(0)
    assert_eq!(obs.stat_gains, [None, Some(0), None, None, None]);
    assert_eq!(obs.fail_rate, Some(0));
    assert_eq!(obs.facility_level, Some(1));
}

#[test]
fn a_blue_background_is_no_number_and_stacked_bonus_sums() {
    let mut frame = blank(720, 1280);
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let g0 = AnchoredRegion { corners: [0.05, 0.62, 0.19, 0.65], zone: AnchorZone::Scale };
    let g1 = AnchoredRegion { corners: [0.21, 0.62, 0.35, 0.65], zone: AnchorZone::Scale };
    let fail_r = AnchoredRegion { corners: [0.03, 0.71, 0.97, 0.75], zone: AnchorZone::Bottom };
    let r0 = g0.pixels(&mapper).unwrap();
    let bytes = Arc::make_mut(&mut frame.bytes);
    for y in r0.y..r0.y + r0.height {
        for x in r0.x..r0.x + r0.width {
            let off = (y as usize * 720 + x as usize) * 4;
            bytes[off..off + 3].copy_from_slice(&[20, 210, 245]);
        }
    }
    let boxes_empty = vec![OcrTextBox {
        text: "0%".into(),
        confidence: 0.95,
        rect_px: StageRect { x: 110, y: 920, width: 40, height: 20 },
    }];
    let layout = SelectedTileLayout {
        stat_gains: [Some(g0), Some(g1), None, None, None],
        gain_ink: Some(HsvRange { hue_deg: [10.0, 50.0], saturation: [0.55, 1.0], value: [0.80, 1.0] }),
        fail_rate: Some(fail_r),
        ..Default::default()
    };
    let refs_low = TilePartnerRefs {
        rows: &rows(5),
        deck_vectors: &Default::default(),
        npc_vectors: &Default::default(),
        ocr: None,
        five_status: [Some(139), Some(150), None, None, None],
    };
    // The heading below the gains can be blue. No number stands here.
    let obs_pool = observe_selected_tile(0, &frame, &mapper, &layout, &boxes_empty, 0.9, refs_low);
    assert_eq!(obs_pool.stat_gains[0], Some(0));
    assert_eq!(obs_pool.stat_gains[1], Some(0));

    // 28 December, a player's three careers: with a blue heading one dark blue pixel of the hair, the
    // clothes or the pool passed for a number from 1000 on, so no training was ever read.
    let bytes = Arc::make_mut(&mut frame.bytes);
    for x in r0.x..r0.x + 12 {
        let off = (r0.y as usize * 720 + x as usize) * 4;
        bytes[off..off + 3].copy_from_slice(&[0, 85, 140]);
    }
    let refs_over = TilePartnerRefs {
        five_status: [Some(1250), Some(150), None, None, None],
        ..refs_low
    };
    let obs = observe_selected_tile(0, &frame, &mapper, &layout, &boxes_empty, 0.9, refs_over);
    assert_eq!(obs.stat_gains[0], Some(0));
    assert_eq!(obs.stat_gains[1], Some(0));

    let r1 = g1.pixels(&mapper).unwrap();
    let stacked = vec![
        boxes_empty[0].clone(),
        OcrTextBox { text: "+12".into(), confidence: 0.96, rect_px: StageRect { x: r1.x + 10, y: r1.y + 4, width: 40, height: 14 } },
        OcrTextBox { text: "+4".into(), confidence: 0.95, rect_px: StageRect { x: r1.x + 12, y: r1.y + 18, width: 32, height: 14 } },
    ];
    let obs2 = observe_selected_tile(0, &frame, &mapper, &layout, &stacked, 0.9, refs_over);
    assert_eq!(obs2.stat_gains[1], Some(16));
}

#[test]
fn a_warm_recovery_band_is_not_the_antialiased_end_of_a_spend() {
    let layouts: serde_json::Value = serde_json::from_str(include_str!(
        "../../../resources/vision_refs/control_layouts.json"
    )).unwrap();
    let bar: EnergyPreviewBar = serde_json::from_value(
        layouts["training"]["selected_tile"]["energy_preview"].clone()
    ).unwrap();
    for (w, h) in [(720, 1280), (1080, 1920), (2160, 3840)] {
        let m = ViewportMapper::from_size(w, h).unwrap();
        let mut frame = blank(w, h);
        paint_bar(&mut frame, &m, bar.region, 0.97, 1.0, [255, 212, 161]);
        assert_eq!(bar.observe_delta_pct(&frame, &m).unwrap().round(), 3.);
        paint_bar(&mut frame, &m, bar.region, 0.80, 1.0, [153, 68, 24]);
        let r = bar.region.pixels(&m).unwrap();
        let end = ((r.y + r.height / 2) * w + r.x + r.width) as usize * 4;
        // Below half vitality the lit end of the bar shines yellow, not cyan.
        let mut lit = frame.clone();
        let seam = ((r.y + r.height / 2) * w + r.x + r.width * 4 / 5) as usize * 4;
        Arc::make_mut(&mut lit.bytes)[seam..seam + 3].copy_from_slice(&[255, 255, 135]);
        assert_eq!(bar.observe_delta_pct(&lit, &m).unwrap().round(), -20.);
        for n in 1..=8 {
            let i = end - 4 * n;
            Arc::make_mut(&mut frame.bytes)[i..i+3].copy_from_slice(&[206, 157, 147]);
            if n == 1 {
                assert_eq!(bar.observe_delta_pct(&frame, &m).unwrap().round(), -20.);
            }
        }
        assert_eq!(bar.observe_delta_pct(&frame, &m), None, "mixed spend and gain");
    }
}

#[test]
fn energy_preview_allows_thin_aa_seam_and_rejects_occlusion() {
    let bar_region = AnchoredRegion { corners: [0.25, 0.08, 0.75, 0.10], zone: AnchorZone::Top };
    let bar = EnergyPreviewBar {
        region: bar_region,
        remaining: HsvRange { hue_deg: [190.0, 215.0], saturation: [0.6, 1.0], value: [0.6, 1.0] },
        consume_preview: HsvRange { hue_deg: [340.0, 20.0], saturation: [0.6, 1.0], value: [0.6, 1.0] },
        gain_preview: HsvRange { hue_deg: [100.0, 140.0], saturation: [0.6, 1.0], value: [0.6, 1.0] },
        track: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.15], value: [0.1, 0.35] },
    };
    let mapper = ViewportMapper::from_size(400, 200).unwrap();
    let rect = bar_region.pixels(&mapper).unwrap();
    let mut frame = blank(400, 200);
    paint_bar(&mut frame, &mapper, bar_region, 0.50, 0.70, [240, 30, 30]);
    let w = frame.width as usize;
    {
        let bytes = Arc::make_mut(&mut frame.bytes);
        for dx in 0..2 {
            let off = ((rect.y + rect.height / 2) as usize * w + (rect.x + rect.width * 7 / 10 + dx) as usize) * 4;
            bytes[off..off + 3].copy_from_slice(&[140, 200, 140]);
        }
    }
    assert!((bar.observe_delta_pct(&frame, &mapper).unwrap() - (-20.0)).abs() < 2.0);
    let bytes = Arc::make_mut(&mut frame.bytes);
    for dx in 0..12 {
        let off = ((rect.y + rect.height / 2) as usize * w + (rect.x + 20 + dx) as usize) * 4;
        bytes[off..off + 3].copy_from_slice(&[140, 200, 140]);
    }
    assert_eq!(bar.observe_delta_pct(&frame, &mapper), None);
}

#[test]
fn ink_bounds_keeps_multi_digit_and_drops_distant_specks() {
    let mut cols = vec![(0u32, 130u32, 0u32); 324];
    cols[102..140].fill((18, 25, 95));
    cols[158..217].fill((20, 23, 97));
    cols[305] = (1, 80, 80);
    cols[312] = (1, 82, 82);
    let total: u32 = cols.iter().map(|c| c.0).sum();
    assert_eq!(ink_bounds(&cols, total, 131), Some((102, 23, 216, 97)));
}

/// The plus of a number in the lower row, with its white rim.
fn draw_plus(frame: &mut Frame, gains: StageRect) {
    let (x0, y0) = (gains.x + 29, gains.y + gains.height * 58 / 100 + 8);
    for (x, y, w, h, rgb) in [(8, 0, 12, 28, [255; 3]), (0, 8, 28, 12, [255; 3]), (11, 3, 6, 22, [250, 170, 60]), (3, 11, 22, 6, [250, 170, 60])] {
        for at in (y0 + y..y0 + y + h).flat_map(|y| (x0 + x..x0 + x + w).map(move |x| (y * 720 + x) as usize * 4)) {
            Arc::make_mut(&mut frame.bytes)[at..at + 3].copy_from_slice(&rgb);
        }
    }
}

#[test]
fn dual_pill_uaf_gains_sum_both_bands_and_never_drop_unread_pill() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let g_both = AnchoredRegion { corners: [0.20, 0.574, 0.35, 0.656], zone: AnchorZone::Scale };
    let g_unread_pill = AnchoredRegion { corners: [0.36, 0.574, 0.51, 0.656], zone: AnchorZone::Scale };
    let g_bonus_only = AnchoredRegion { corners: [0.52, 0.574, 0.67, 0.656], zone: AnchorZone::Scale };
    let g_empty = AnchoredRegion { corners: [0.68, 0.574, 0.82, 0.656], zone: AnchorZone::Scale };
    let fail_r = AnchoredRegion { corners: [0.03, 0.71, 0.97, 0.75], zone: AnchorZone::Bottom };

    let mut frame = blank(720, 1280);
    let paint_band = |f: &mut Frame, reg: AnchoredRegion, y0_frac: f32, y1_frac: f32, rgb: [u8; 3]| {
        let r = reg.pixels(&mapper).unwrap();
        let bytes = Arc::make_mut(&mut f.bytes);
        let sy0 = r.y + ((r.height as f32) * y0_frac) as u32;
        let sy1 = r.y + ((r.height as f32) * y1_frac) as u32;
        for y in sy0..sy1 {
            for x in r.x + 8..r.x + r.width.saturating_sub(8) {
                let off = (y as usize * 720 + x as usize) * 4;
                bytes[off..off + 3].copy_from_slice(&rgb);
            }
        }
    };
    // g_both: glowing orange-pink upper pill (y=0.10..0.48) + base orange lower (y=0.58..0.92)
    paint_band(&mut frame, g_both, 0.10, 0.48, [255, 85, 95]);
    paint_band(&mut frame, g_both, 0.58, 0.92, [255, 130, 10]);
    // g_unread_pill: same visual bands, but upper pill OCR box is missing!
    paint_band(&mut frame, g_unread_pill, 0.10, 0.48, [255, 85, 95]);
    paint_band(&mut frame, g_unread_pill, 0.58, 0.92, [255, 130, 10]);
    // 29 December: an orange heading below the gains is no number.
    paint_band(&mut frame, g_bonus_only, 0.88, 1.0, [252, 156, 90]);
    paint_band(&mut frame, g_empty, 0.88, 1.0, [252, 156, 90]);
    // g_bonus_only: upper pill only (+1 secondary stat)
    paint_band(&mut frame, g_bonus_only, 0.10, 0.48, [255, 90, 105]);
    [g_both, g_unread_pill, g_bonus_only].iter().for_each(|&region| paint_band(&mut frame, region, 0.20, 0.38, [255; 3]));
    [g_both, g_unread_pill].iter().for_each(|region| draw_plus(&mut frame, region.pixels(&mapper).unwrap()));

    let r_both = g_both.pixels(&mapper).unwrap();
    let r_unread = g_unread_pill.pixels(&mapper).unwrap();
    let r_bonus = g_bonus_only.pixels(&mapper).unwrap();
    let boxes = vec![
        OcrTextBox { text: "0%".into(), confidence: 0.98, rect_px: StageRect { x: 110, y: 920, width: 40, height: 20 } },
        OcrTextBox { text: "+9".into(), confidence: 0.96, rect_px: StageRect { x: r_both.x + 12, y: r_both.y + 10, width: 32, height: 18 } },
        OcrTextBox { text: "+14".into(), confidence: 0.96, rect_px: StageRect { x: r_both.x + 12, y: r_both.y + r_both.height * 65 / 100, width: 38, height: 18 } },
        // Only lower base box present on g_unread_pill -> MUST return None rather than dropping upper pill!
        OcrTextBox { text: "+14".into(), confidence: 0.96, rect_px: StageRect { x: r_unread.x + 12, y: r_unread.y + r_unread.height * 65 / 100, width: 38, height: 18 } },
        OcrTextBox { text: "+1".into(), confidence: 0.96, rect_px: StageRect { x: r_bonus.x + 12, y: r_bonus.y + 10, width: 32, height: 18 } },
    ];
    let layout = SelectedTileLayout {
        stat_gains: [None, Some(g_both), Some(g_unread_pill), Some(g_bonus_only), Some(g_empty)],
        gain_ink: Some(HsvRange { hue_deg: [10.0, 38.0], saturation: [0.65, 1.0], value: [0.85, 1.0] }),
        fail_rate: Some(fail_r),
        ..Default::default()
    };
    let gains = |boxes: &[OcrTextBox]| observe_selected_tile(0, &frame, &mapper, &layout, boxes, 0.9, TilePartnerRefs {
        rows: &rows(5), deck_vectors: &Default::default(), npc_vectors: &Default::default(), ocr: None, five_status: [None; 5],
    }).stat_gains;
    assert_eq!(gains(&boxes), [None, Some(23), None, Some(1), Some(0)]);
    // An unsure "+1" where nothing is seen gives no value, but the place is not empty.
    let at = g_empty.pixels(&mapper).unwrap();
    let unsure = OcrTextBox { text: "+1".into(), confidence: 0.48, rect_px: StageRect { x: at.x + 30, y: at.y + 70, width: 32, height: 18 } };
    assert_eq!(gains(&[boxes, vec![unsure]].concat()), [None, Some(23), None, Some(1), None]);
}

#[test]
fn slot_band_rect_isolates_selected_slot_and_clips_bounds() {
    let full = StageRect { x: 80, y: 826, width: 840, height: 28 };
    let column = |x| StageRect { x, width: 260, y: 920, height: 134 };
    let s0 = slot_band_rect(column(15), full).unwrap();
    assert_eq!((s0.x, s0.width, s0.y, s0.height), (80, 195, 826, 28));
    let s4 = slot_band_rect(column(728), full).unwrap();
    assert_eq!((s4.x, s4.width, s4.y, s4.height), (728, 192, 826, 28));
    assert_eq!(slot_band_rect(column(920), full), None);
}

#[test]
fn stray_split_fragment_rejects_truncated_full_frame_gain() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let g_split = AnchoredRegion { corners: [0.515, 0.574, 0.665, 0.656], zone: AnchorZone::Scale };
    let fail_r = AnchoredRegion { corners: [0.03, 0.71, 0.97, 0.75], zone: AnchorZone::Bottom };
    let mut frame = blank(720, 1280);
    let r = g_split.pixels(&mapper).unwrap();
    let bytes = Arc::make_mut(&mut frame.bytes);
    for y in (r.y + r.height * 64 / 100)..(r.y + r.height * 90 / 100) {
        for x in (r.x + 10)..(r.x + r.width.saturating_sub(10)) {
            let off = (y as usize * 720 + x as usize) * 4;
            bytes[off..off + 3].copy_from_slice(&[255, 135, 15]);
        }
    }
    draw_plus(&mut frame, r);
    let boxes = vec![
        OcrTextBox { text: "0%".into(), confidence: 0.99, rect_px: StageRect { x: 110, y: 920, width: 40, height: 20 } },
        OcrTextBox { text: "+1".into(), confidence: 0.99, rect_px: StageRect { x: r.x + 10, y: r.y + r.height * 66 / 100, width: 32, height: 20 } },
        OcrTextBox { text: "o".into(), confidence: 0.56, rect_px: StageRect { x: r.x + 44, y: r.y + r.height * 68 / 100, width: 16, height: 14 } },
    ];
    let layout = SelectedTileLayout {
        stat_gains: [None, None, None, Some(g_split), None],
        gain_ink: Some(HsvRange { hue_deg: [10.0, 38.0], saturation: [0.65, 1.0], value: [0.85, 1.0] }),
        fail_rate: Some(fail_r),
        ..Default::default()
    };
    let obs = observe_selected_tile(
        0, &frame, &mapper, &layout, &boxes, 0.85,
        TilePartnerRefs { rows: &rows(5), deck_vectors: &Default::default(),
            npc_vectors: &Default::default(), ocr: None, five_status: [None; 5],
        },
    );
    assert_eq!(obs.stat_gains[3], None);
}

#[test]
fn over1200_gold_rois_isolates_plus_digits_and_rejects_tall_brown_background() {
    let mut frame = blank(324, 133);
    let band = StageRect { x: 0, y: 0, width: 324, height: 133 };
    let paint = |f: &mut Frame, x0: u32, y0: u32, x1: u32, y1: u32, rgb: [u8; 3]| {
        let bytes = Arc::make_mut(&mut f.bytes);
        for y in y0..y1 {
            for x in x0..x1 {
                let off = (y as usize * 324 + x as usize) * 4;
                bytes[off..off + 3].copy_from_slice(&rgb);
            }
        }
    };
    // Tall dark-brown furniture touching y=0 without gold fill must be rejected.
    paint(&mut frame, 30, 0, 70, 95, [90, 50, 20]);
    paint(&mut frame, 120, 0, 160, 95, [90, 50, 20]);
    assert_eq!(over1200_gold_rois(&frame, band, false), None);

    // Real over-1200 glyphs: [^^] [+] [5] with golden-yellow fill above/inside dark-brown outline.
    let mut frame2 = blank(324, 133);
    for (x0, x1) in [(36, 103), (122, 186), (204, 262)] {
        paint(&mut frame2, x0, 20, x1, 60, [245, 220, 70]);
        paint(&mut frame2, x0, 52, x1, 96, [110, 62, 18]);
    }
    let [plus_only, full] = over1200_gold_rois(&frame2, band, false).expect("isolated over-1200 ROIs");
    assert!(plus_only.x > 103, "primary ROI must exclude leading double-chevron: {plus_only:?}");
    assert!(plus_only.x + plus_only.width >= 262, "primary ROI must cover digit: {plus_only:?}");
    assert!(full.x <= 36, "fallback ROI starts at first component: {full:?}");
}

/// Career 24 Dec, turn 50: a speed gain printed "+100" over "+62" reached the search as more than 500.
#[test]
fn a_sparkle_read_as_a_fourth_digit_never_becomes_a_gain() {
    let rect = StageRect { x: 20, y: 756, width: 124, height: 36 };
    let read = |text: &str| gain::sum_gain_boxes(rect, &[crate::OcrTextBox {
        text: text.into(), confidence: 0.99, rect_px: StageRect { x: 28, y: 757, width: 116, height: 34 },
    }], 0.90);
    assert_eq!(read("+100"), Some(100));
    assert_eq!(read("+1004"), None);
    // Career 24 Dec, turn 73: "+24" with a sparkle over "+20" became 269.
    assert_eq!(read("+249"), None);
    assert_eq!(parse_gain("101"), None);
}

/// Recorded on 25 December: the hint mark of the second card had jumped over the bond bar of the
/// scenario friend above it. She was left out, and the network was asked about a training without her.
#[test]
fn a_jumping_hint_mark_hides_neither_the_portrait_above_nor_itself() {
    let layouts: serde_json::Value =
        serde_json::from_str(include_str!("../../../resources/vision_refs/control_layouts.json")).unwrap();
    let slots: Vec<PartnerSlotLayout> =
        serde_json::from_value(layouts["training"]["selected_tile"]["partners"].clone()).unwrap();
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let look = |bars: &[usize], mark: Option<f64>| {
        let mut frame = blank(720, 1280);
        for &slot in bars {
            let region = slots[slot].bond_bar.as_ref().unwrap().region;
            paint_bar(&mut frame, &mapper, region, 0.4, 1.0, [109, 108, 117]);
            // The bar has five parts.
            let [left, top, right, bottom] = region.corners;
            for part in 1..5 {
                let x = left + (right - left) * f64::from(part) / 5.0;
                let line = AnchoredRegion { corners: [x - 0.0015, top, x + 0.0015, bottom], ..region };
                paint_bar(&mut frame, &mapper, line, 0.0, 1.0, [72; 3]);
            }
        }
        if let Some(raised) = mark {
            // The real mark is 32 pixels wide and high.
            let mut region = slots[1].hint_badge.unwrap().region;
            let top = region.corners[1] - 0.004 - raised;
            region.corners = [0.9222, top, 0.9667, top + 0.025];
            paint_bar(&mut frame, &mapper, region, 0.0, 1.0, [255, 60, 110]);
        }
        let refs = TilePartnerRefs {
            rows: &[], deck_vectors: &Default::default(), npc_vectors: &Default::default(), ocr: None, five_status: [None; 5],
        };
        observe_partners(&frame, &mapper, &slots, refs).iter().map(|p| (p.bond_pct.is_some(), p.has_hint)).collect::<Vec<_>>()
    };
    assert_eq!(look(&[0, 1], Some(0.0)), [(true, Some(false)), (true, Some(true))]);
    assert_eq!(look(&[1], Some(0.018)), [(false, Some(false)), (true, Some(true))]);
    // 26 December: the label of the mood above the first mark was taken for a jumping one.
    assert_eq!(look(&[1], Some(0.045)), [(false, Some(false)), (true, Some(false))]);
    assert_eq!(look(&[0, 1], None), [(true, Some(false)), (true, Some(false))]);
    assert!(look(&[], None).is_empty());
}
