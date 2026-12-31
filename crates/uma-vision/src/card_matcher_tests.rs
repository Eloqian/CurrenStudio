use super::*;
use std::sync::Arc;
use uma_core::{AnchorZone, PixelFormat};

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

fn paint(
    frame: &mut Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    rgb_fn: impl Fn(u32, u32, u32, u32) -> [u8; 3],
) {
    let rect = region.pixels(mapper).unwrap();
    let w = frame.width as usize;
    let bytes = Arc::make_mut(&mut frame.bytes);
    for y in 0..rect.height {
        for x in 0..rect.width {
            let off = ((rect.y + y) as usize * w + (rect.x + x) as usize) * 4;
            let rgb = rgb_fn(x, y, rect.width, rect.height);
            bytes[off..off + 3].copy_from_slice(&rgb);
            bytes[off + 3] = 255;
        }
    }
}

fn hsv_range(h0: f32, h1: f32) -> HsvRange {
    HsvRange {
        hue_deg: [h0, h1],
        saturation: [0.5, 1.0],
        value: [0.5, 1.0],
    }
}

#[test]
fn segmented_bond_distinguishes_a_near_full_track_from_gold_max() {
    let m = ViewportMapper::from_size(720, 1280).unwrap();
    let mut f = blank(720, 1280);
    let refs: serde_json::Value = serde_json::from_str(include_str!(
        "../../../resources/vision_refs/control_layouts.json"
    )).unwrap();
    let bar: BondBarSpec = serde_json::from_value(
        refs["training"]["selected_tile"]["partners"][0]["bond_bar"].clone(),
    ).unwrap();
    for (ink, full) in [([250, 141, 22], false), ([249, 230, 120], true)] {
        paint(&mut f, &m, bar.region, |x, _, w, _| {
            if [13, 14, 29, 30, 44, 45, 59, 60].contains(&x) {
                [72, 72, 72]
            } else if x + 1 == w {
                [108, 107, 115]
            } else {
                ink
            }
        });
        let (value, low) = bar.observe(&f, &m).unwrap();
        assert!(!low);
        assert_eq!(value == Some(100), full);
        assert!(value.unwrap() >= 95);
    }
    paint(&mut f, &m, bar.region, |_, _, _, _| [255; 3]);
    assert!(bar.observe(&f, &m).is_none());
}

// In the affected UAF fencing previews the fourth row contained a dark hair
// edge followed by the gold gym railing. It has neither a fill ending on a
// track nor the internal dividers of a full gauge. A hit here creates phantom
// partners in all unoccupied rows above it.
#[test]
fn a_dark_edge_before_a_railing_does_not_extend_the_partner_list() {
    let refs: serde_json::Value = serde_json::from_str(include_str!(
        "../../../resources/vision_refs/control_layouts.json"
    )).unwrap();
    let layout: crate::SelectedTileLayout =
        serde_json::from_value(refs["training"]["selected_tile"].clone()).unwrap();
    for (w, h) in [(540, 960), (720, 1280), (1080, 1920), (1440, 2560)] {
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let mut frame = blank(w, h);
        let count = |image: &Frame| {
            let refs = crate::TilePartnerRefs {
                rows: &[], deck_vectors: &Default::default(), npc_vectors: &Default::default(),
                ocr: None, five_status: [None; 5],
            };
            crate::observe_selected_tile(4, image, &mapper, &layout, &[], 0.9, refs).partners.len()
        };
        let gray = [108, 107, 115];
        let bar = |i: usize| layout.partners[i].bond_bar.as_ref().unwrap().region;
        for n in 0..=2 {
            if n > 0 {
                paint(&mut frame, &mapper, bar(n - 1), |x, _, w, _| {
                    if x * 5 < w { [40, 160, 240] } else { gray }
                });
            }
            for ink in [[250, 141, 22], [249, 230, 120]] {
                paint(&mut frame, &mapper, bar(3), |x, _, w, _| {
                    if x * 30 < w { gray } else { ink }
                });
                assert_eq!(count(&frame), n, "width {w}, background {ink:?}");
            }
        }
        // A genuine near-full bar still proves occupancy, including a gap
        // above it caused by a jumping hint obscuring the previous bar.
        for n in [4, 5] {
            paint(&mut frame, &mapper, bar(n - 1), |x, _, w, _| {
                if x * 30 < w * 29 { [250, 141, 22] } else { gray }
            });
            assert_eq!(count(&frame), n);
        }
    }
}

#[test]
fn card_signature_matches_across_resolutions_and_rejects_ambiguity() {
    let art = AnchoredRegion {
        corners: [0.10, 0.20, 0.40, 0.45],
        zone: AnchorZone::Scale,
    };
    let mut ref_frame = blank(720, 1280);
    let m720 = ViewportMapper::from_size(720, 1280).unwrap();
    paint(&mut ref_frame, &m720, art, |x, y, w, h| {
        let fx = (x * 255 / w) as u8;
        let fy = (y * 255 / h) as u8;
        [fx, fy, 255 - fx]
    });
    let sig_vec = CardSignature::from_region(&ref_frame, &m720, art).unwrap();
    let index = CardSignatureIndex {
        version: 1,
        side: CARD_SIG_SIDE,
        white_mask: false,
        entries: vec![
            CardSignature {
                id: 30105,
                vector: sig_vec.clone(),
            },
            CardSignature {
                id: 30160,
                vector: sig_vec.iter().map(|v| -v).collect(),
            },
        ],
    };

    let mut hi_frame = blank(2160, 3840);
    let m4k = ViewportMapper::from_size(2160, 3840).unwrap();
    paint(&mut hi_frame, &m4k, art, |x, y, w, h| {
        let fx = (x * 255 / w) as u8;
        let fy = (y * 255 / h) as u8;
        [fx, fy, 255 - fx]
    });
    let (matched, score) = index.match_region(&hi_frame, &m4k, art, 0.85, 0.15).unwrap();
    assert_eq!(matched, 30105);
    assert!(score > 0.98);

    let ambiguous = CardSignatureIndex {
        version: 1,
        side: CARD_SIG_SIDE,
        white_mask: false,
        entries: vec![
            CardSignature {
                id: 1,
                vector: sig_vec.clone(),
            },
            CardSignature {
                id: 2,
                vector: sig_vec,
            },
        ],
    };
    assert!(ambiguous.match_region(&hi_frame, &m4k, art, 0.85, 0.05).is_none());
}

#[test]
fn white_mask_ignores_background_color_and_computes_margin_across_distinct_ids() {
    let art = AnchoredRegion {
        corners: [0.10, 0.20, 0.30, 0.35],
        zone: AnchorZone::Scale,
    };
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let shape_boot = |x: u32, y: u32, w: u32, h: u32| -> bool { y > h / 2 && x > w / 4 && x < w * 3 / 4 };
    let shape_cap = |x: u32, y: u32, w: u32, h: u32| -> bool { y < h / 2 && x > w / 5 && x < w * 4 / 5 };

    let mut f_red_boot = blank(720, 1280);
    paint(&mut f_red_boot, &mapper, art, |x, y, w, h| {
        if shape_boot(x, y, w, h) { [255, 255, 255] } else { [245, 50, 75] }
    });
    let mut f_blue_boot = blank(720, 1280);
    paint(&mut f_blue_boot, &mapper, art, |x, y, w, h| {
        if shape_boot(x, y, w, h) { [255, 255, 255] } else { [40, 120, 250] }
    });
    let mut f_yel_cap = blank(720, 1280);
    paint(&mut f_yel_cap, &mapper, art, |x, y, w, h| {
        if shape_cap(x, y, w, h) { [255, 255, 255] } else { [250, 200, 30] }
    });

    let v_red_boot = CardSignature::from_white_mask(&f_red_boot, &mapper, art).unwrap();
    let v_blue_boot = CardSignature::from_white_mask(&f_blue_boot, &mapper, art).unwrap();
    let v_yel_cap = CardSignature::from_white_mask(&f_yel_cap, &mapper, art).unwrap();
    assert_eq!(v_red_boot.len(), WHITE_SIG_LEN);

    let index = CardSignatureIndex {
        version: 1,
        side: CARD_SIG_SIDE,
        white_mask: true,
        entries: vec![
            CardSignature { id: 1, vector: v_red_boot },
            CardSignature { id: 1, vector: v_blue_boot.clone() },
            CardSignature { id: 5, vector: v_yel_cap },
        ],
    };
    let (matched, score) = index.match_vector(&v_blue_boot, 0.85, 0.15).unwrap();
    assert_eq!(matched, 1);
    assert!(score > 0.99);
}

#[test]
fn bond_bar_reads_exact_pct_and_low_bond_tier() {
    let bar_region = AnchoredRegion {
        corners: [0.2, 0.5, 0.8, 0.52],
        zone: AnchorZone::Scale,
    };
    let spec = BondBarSpec {
        region: bar_region,
        tier_colors: [
            hsv_range(190.0, 220.0),
            hsv_range(100.0, 140.0),
            hsv_range(20.0, 45.0),
            hsv_range(46.0, 65.0),
        ],
        track: HsvRange {
            hue_deg: [0.0, 360.0],
            saturation: [0.0, 0.15],
            value: [0.10, 0.35],
        },
    };
    for (w, h) in [(720, 1280), (2160, 3840)] {
        let mut frame = blank(w, h);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        paint(&mut frame, &mapper, bar_region, |x, _, rw, _| {
            if x * 10 < rw * 6 { [20, 220, 40] } else { [50, 50, 50] }
        });
        let (pct, low) = spec.observe(&frame, &mapper).unwrap();
        assert!(low);
        assert!(pct.unwrap().abs_diff(60) <= 2);
    }
}

#[test]
fn segmented_bond_bar_accepts_dividers_and_rejects_uniform_sky() {
    let bar_region = AnchoredRegion {
        corners: [0.2, 0.5, 0.8, 0.52],
        zone: AnchorZone::Scale,
    };
    let spec = BondBarSpec {
        region: bar_region,
        tier_colors: [
            hsv_range(190.0, 220.0),
            hsv_range(100.0, 140.0),
            hsv_range(20.0, 45.0),
            hsv_range(46.0, 65.0),
        ],
        track: HsvRange {
            hue_deg: [0.0, 360.0],
            saturation: [0.0, 0.25],
            value: [0.15, 0.55],
        },
    };
    let mut frame = blank(720, 1280);
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    paint(&mut frame, &mapper, bar_region, |x, _, rw, _| {
        if (x * 5 % rw) < 2 {
            [30, 30, 30]
        } else if x * 4 < rw {
            [30, 170, 250]
        } else {
            [70, 70, 70]
        }
    });
    let (pct, low) = spec.observe(&frame, &mapper).unwrap();
    assert!(low);
    assert!(pct.unwrap().abs_diff(25) <= 3);
    paint(&mut frame, &mapper, bar_region, |_, _, _, _| [40, 160, 240]);
    assert!(spec.observe(&frame, &mapper).is_none());
    paint(&mut frame, &mapper, bar_region, |_, _, _, _| [96, 96, 96]);
    assert!(spec.observe(&frame, &mapper).is_none());
    paint(&mut frame, &mapper, bar_region, |x, _, rw, _| {
        if (x * 5 % rw) < 5 { [20, 20, 20] } else { [96, 96, 96] }
    });
    assert_eq!(spec.observe(&frame, &mapper), Some((Some(0), true)));
}

#[test]
fn square_portrait_grid_reaches_the_left_shifted_face_on_the_second_row() {
    // The second speed card on the Guts page was centred left and above the slot.
    let portrait = AnchoredRegion {
        corners: [0.84, 0.2412, 0.945, 0.3032],
        zone: AnchorZone::Scale,
    };
    for (width, height) in [(720, 1280), (1080, 1920), (1440, 2560)] {
        let mapper = ViewportMapper::from_size(width, height).unwrap();
        let original = portrait.pixels(&mapper).unwrap();
        let places: Vec<_> = portrait_places(portrait).map(|p| p.pixels(&mapper).unwrap()).collect();
        assert!(places.iter().all(|r| r.width.abs_diff(r.height) <= 1));
        let centre = |r: &uma_core::StageRect| 2 * r.x + r.width;
        assert!(places.iter().any(|r| centre(r) > centre(&original)));
        assert!(places.iter().any(|r| centre(r) < centre(&original) && r.y < original.y));
        if width == 720 {
            assert!(places.iter().any(|r| (r.x, r.y, r.width, r.height) == (602, 307, 78, 78)));
        }
    }
}

#[test]
fn partner_slot_marks_occupied_unknown_portrait_and_masks_corner_badges() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let portrait = AnchoredRegion {
        corners: [0.84, 0.15, 0.945, 0.21],
        zone: AnchorZone::Scale,
    };
    let badge = AnchoredRegion {
        corners: [0.835, 0.145, 0.866, 0.168],
        zone: AnchorZone::Scale,
    };
    let bar = AnchoredRegion {
        corners: [0.839, 0.217, 0.944, 0.225],
        zone: AnchorZone::Scale,
    };
    let slot = PartnerSlotLayout {
        portrait,
        bond_bar: Some(BondBarSpec {
            region: bar,
            tier_colors: [
                hsv_range(190.0, 220.0),
                hsv_range(100.0, 140.0),
                hsv_range(20.0, 45.0),
                hsv_range(46.0, 65.0),
            ],
            track: HsvRange {
                hue_deg: [0.0, 360.0],
                saturation: [0.0, 0.25],
                value: [0.15, 0.55],
            },
        }),
        type_badge: Some(badge),
        hint_badge: None,
        friendship_ring: None,
    };
    let mut frame = blank(720, 1280);
    paint(&mut frame, &mapper, portrait, |x, y, w, h| {
        [(x * 255 / w) as u8, (y * 255 / h) as u8, 120]
    });
    paint(&mut frame, &mapper, badge, |_, _, _, _| [40, 180, 250]); // clear sky
    paint(&mut frame, &mapper, bar, |x, _, w, _| {
        if x * 2 < w { [20, 220, 40] } else { [50, 50, 50] }
    });
    let obs = observe_partner_slot(&frame, &mapper, &slot, &Default::default(), &Default::default())
        .expect("occupied slot must be reported even when deck_vectors is empty");
    assert!(obs.occupied);
    assert_eq!((obs.deck_slot, obs.npc_slot), (None, None));
    assert_eq!((obs.card_type, obs.uncovered_rim), (None, false));
    assert!(obs.portrait_vector.is_some());

    // Without bond bar or matched vector, background badge color must NOT report an occupied slot!
    let mut empty_frame = blank(720, 1280);
    paint(&mut empty_frame, &mapper, portrait, |x, y, w, h| {
        [(x * 255 / w) as u8, 80, (y * 255 / h) as u8]
    });
    paint(&mut empty_frame, &mapper, badge, |_, _, _, _| [40, 180, 250]);
    assert!(
        observe_partner_slot(&empty_frame, &mapper, &slot, &Default::default(), &Default::default())
            .is_none()
    );
}

#[test]
fn the_symbol_and_its_colour_must_agree() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let badge = AnchoredRegion {
        corners: [100. / 720., 200. / 1280., 110. / 720., 210. / 1280.], zone: AnchorZone::Scale,
    };
    let white = [255; 3];
    let mut frame = blank(720, 1280);
    let read = |frame: &Frame| classify_partner_type_badge(frame, &mapper, badge);
    // White arm on orange, yellow face on white. Both over a warm background.
    let arm = [0, 0, 0b1111 << 3, 0b11 << 3, 8, 12, 12 | 7 << 6, 12 | 31 << 5, 28 | 15 << 6, 0, 0];
    let yellow = [253, 189, 40];
    let orange = [253, 150, 25];
    let blue = [40, 180, 250];
    for wall in [[250, 246, 240], [150, 110, 70]] {
        paint(&mut frame, &mapper, AnchoredRegion { corners: [0., 0., 0.2, 0.2], ..badge }, |_, _, _, _| wall);
        paint(&mut frame, &mapper, badge, |x, y, _, _| if arm[y as usize] & (1 << x) != 0 { white } else { orange });
        assert_eq!(read(&frame), Some(2));
        paint(&mut frame, &mapper, badge, |x, y, _, _| {
            let width = [0, 5, 7, 9, 9, 9, 9, 7, 5, 5, 5][y as usize];
            if x.abs_diff(5) * 2 < width { yellow } else { white }
        });
        assert_eq!(read(&frame), Some(5));
    }
    // The green group symbol shares the white background with the yellow friend.
    paint(&mut frame, &mapper, badge, |x, y, _, _| {
        let outer = x.abs_diff(5);
        if y == 0 || y == 1 && outer >= 3 || y == 2 && outer >= 4
            || y == 10 && outer >= 3 || y == 7 && x == 10 { white } else { [100, 186, 43] }
    });
    assert_eq!(read(&frame), Some(6));
    // The same arm in the colour of the shoe, plain sky, a white patch and stripes.
    paint(&mut frame, &mapper, badge, |x, y, _, _| if arm[y as usize] & (1 << x) != 0 { white } else { blue });
    assert_eq!(read(&frame), None);
    for color in [blue, orange, yellow, [148, 107, 70], [63, 201, 94], white] {
        paint(&mut frame, &mapper, badge, |_, _, _, _| color);
        assert_eq!(badge::read(&badge.crop(&frame, &mapper).unwrap()), (None, false));
        paint(&mut frame, &mapper, badge, |x, y, _, _| if x.abs_diff(5).max(y.abs_diff(5)) < 3 { white } else { color });
        assert_eq!(read(&frame), None);
        paint(&mut frame, &mapper, badge, |x, y, _, _| if (x+y) % 5 < 2 { white } else { color });
        assert_eq!(read(&frame), None);
    }
    paint(&mut frame, &mapper, badge, |x, y, _, _| match x + y {
        0..12 => blue, 12..16 => white, _ => [93, 81, 66],
    });
    assert_eq!(badge::read(&badge.crop(&frame, &mapper).unwrap()), (None, true));
}

/// The borrowed card of a scenario character has a banner over the last rows of its picture.
#[test]
fn a_banner_over_the_lower_rows_does_not_hide_which_card_it_is() {
    let wave = |seed: usize| {
        let mut v: Vec<f32> = (0..CARD_SIG_LEN).map(|i| ((i * (seed + 3) + i / 7 * seed) as f32).sin()).collect();
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter_mut().for_each(|x| *x /= norm);
        v
    };
    let entries = [30183, 30110].into_iter().enumerate().map(|(i, id)| CardSignature { id, vector: wave(i) }).collect();
    let index = CardSignatureIndex { version: 1, side: CARD_SIG_SIDE, white_mask: false, entries };
    let mut covered = wave(0);
    for channel in covered.as_chunks_mut::<{ CARD_SIG_SIDE * CARD_SIG_SIDE }>().0 {
        channel[13 * CARD_SIG_SIDE..].fill(0.2);
    }
    let norm = covered.iter().map(|x| x * x).sum::<f32>().sqrt();
    covered.iter_mut().for_each(|x| *x /= norm);
    assert_eq!(index.match_vector(&covered, 0.70, 0.20), None);
    let (id, score) = index.match_upper(&covered, 13, 0.70, 0.20).unwrap();
    assert!(id == 30183 && score > 0.99, "{score}");
    assert_eq!(index.match_upper(&wave(7), 13, 0.70, 0.20), None);
}
