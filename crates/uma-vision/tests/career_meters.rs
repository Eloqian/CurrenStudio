use std::sync::Arc;
use uma_core::{Frame, PixelFormat, StageRect, ViewportMapper};
use uma_vision::{
    EnergyPreviewBar, HudLayout, RowBand, training_scan::goldship_restrict_check,
};

fn layouts() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../resources/vision_refs/control_layouts.json"
    ))
    .unwrap()
}

fn blank(width: u32, height: u32) -> (Frame, ViewportMapper) {
    (
        Frame {
            frame_id: 1,
            width,
            height,
            captured_at_ms: 0,
            format: PixelFormat::Rgba8,
            bytes: vec![255; (width * height * 4) as usize].into(),
        },
        ViewportMapper::from_size(width, height).unwrap(),
    )
}

fn paint(frame: &mut Frame, rect: StageRect, rgb: impl Fn(u32) -> [u8; 3]) {
    let bytes = Arc::make_mut(&mut frame.bytes);
    for y in rect.y..rect.y + rect.height {
        for x in 0..rect.width {
            let offset = ((y * frame.width + rect.x + x) * 4) as usize;
            bytes[offset..offset + 3].copy_from_slice(&rgb(x));
        }
    }
}

#[test]
fn cap_sets_capacity_and_vital_including_beyond_the_divider() {
    let hud: HudLayout =
        serde_json::from_value(layouts()["cultivation_lobby"]["hud"].clone()).unwrap();
    for (w, h) in [(720, 1280), (1080, 2400)] {
        let (mut frame, mapper) = blank(w, h);
        let base = hud
            .energy_bar
            .as_ref()
            .unwrap()
            .region
            .pixels(&mapper)
            .unwrap();
        // Above 100 the game draws a point a little wider.
        let pixels = |points: u32| match points {
            ..=100 => base.width * points / 100,
            _ => (base.width as f32 * (1.0048 + 0.01145 * (points - 100) as f32)).round() as u32,
        };
        for (capacity, vital) in [(100, 70), (104, 0), (108, 88), (116, 104), (124, 124)] {
            let strip = StageRect {
                width: pixels(capacity),
                ..base
            };
            paint(&mut frame, strip, |x| {
                if (base.width..base.width + 2).contains(&x) {
                    [255; 3]
                } else if x < pixels(vital) {
                    [240, 140, 30]
                } else {
                    [100; 3]
                }
            });
            let obs = hud.observe_frame(&frame, &mapper, None, 0.9).unwrap().turn;
            assert_eq!(obs.observed_max_vital, Some(capacity as u16));
            let pct = obs.vital_pct.unwrap();
            assert!((pct * capacity as f32 / 100.0 - vital as f32).abs() < 2.0, "{pct} of {capacity}");
        }
        // There must be a visible edge. An unbounded background cannot identify capacity.
        paint(
            &mut frame,
            StageRect {
                width: w - base.x,
                ..base
            },
            |_| [100; 3],
        );
        let obs = hud.observe_boxes(&frame, &mapper, &[], 0.9).turn;
        assert_eq!((obs.observed_max_vital, obs.vital_pct), (None, None));
    }
}

#[test]
fn mint_gain_and_amber_consumption_share_saturation_but_have_opposite_signs() {
    let bar: EnergyPreviewBar =
        serde_json::from_value(layouts()["training"]["selected_tile"]["energy_preview"].clone())
            .unwrap();
    let (mut frame, mapper) = blank(720, 1280);
    let base = bar.region.pixels(&mapper).unwrap();
    let strip = StageRect {
        width: base.width * 120 / 100,
        ..base
    };
    for (rgb, expected) in [([90, 180, 142], 12), ([180, 135, 90], -12)] {
        paint(&mut frame, strip, |x| {
            if x == base.width {
                [255; 3]
            } else if x < strip.width * 8 / 10 {
                [250, 145, 30]
            } else if x < strip.width * 9 / 10 {
                rgb
            } else {
                [100; 3]
            }
        });
        let pct = bar.observe_delta_pct(&frame, &mapper).unwrap();
        assert_eq!((pct * 1.2).round() as i32, expected);
    }
    // Real 100-point consumption bar ends in a ~1.2% rounded anti-aliased pinkish cap before white.
    let (mut cap_frame, cap_mapper) = blank(2160, 3840);
    let cap_base = bar.region.pixels(&cap_mapper).unwrap();
    let cap_strip = StageRect {
        width: cap_base.width + 10,
        ..cap_base
    };
    paint(&mut cap_frame, cap_strip, |x| {
        if x < cap_base.width * 85 / 100 {
            [250, 145, 30]
        } else if x < cap_base.width + 5 {
            [153, 44, 19]
        } else if x < cap_base.width + 8 {
            [216, 175, 167]
        } else {
            [246, 237, 236]
        }
    });
    let cap_pct = bar.observe_delta_pct(&cap_frame, &cap_mapper).unwrap();
    assert!((cap_pct + 15.0).abs() < 1.0, "cap_pct={cap_pct}");
}

#[test]
fn five_uaf_icons_identify_one_allowed_or_unrestricted() {
    let rows: Vec<RowBand> =
        serde_json::from_value(layouts()["training"]["rows"].clone()).unwrap();
    let (mut frame, mapper) = blank(720, 1280);
    let check = |frame: &Frame| goldship_restrict_check(frame, &mapper, &rows);
    assert_eq!(check(&frame), None);
    for row in &rows {
        paint(&mut frame, row.region.pixels(&mapper).unwrap(), |_| {
            [124; 3]
        });
    }
    assert_eq!(check(&frame), None);
    for slot in [2, 0, 1, 3, 4] {
        paint(
            &mut frame,
            rows[slot].region.pixels(&mapper).unwrap(),
            |_| [35, 142, 232],
        );
        assert_eq!(
            check(&frame),
            match slot {
                2 => Some([false, false, true, false, false]),
                4 => Some([true; 5]),
                _ => None,
            }
        );
    }
}

/// The training page can have a 120-point bar. The "极佳" arrow and
/// background then fall partly outside the original 100-point crop.
#[test]
fn mood_moves_with_the_observed_cap_without_using_preview_vital() {
    let data = layouts();
    for scene in ["training", "cultivation_lobby", "event_choice"] {
        let mut hud: HudLayout = serde_json::from_value(data[scene]["hud"].clone()).unwrap();
        let preview: EnergyPreviewBar =
            serde_json::from_value(data["training"]["selected_tile"]["energy_preview"].clone()).unwrap();
        if scene == "training" {
            hud.mood_preview = Some(preview.clone());
        }
        for (w, h) in [(720, 1280), (1080, 2400), (1440, 1920)] {
            let (mut f, map) = blank(w, h);
            let meter = preview.region.pixels(&map).unwrap();
            let base = hud.mood_indicator.as_ref().unwrap().region.pixels(&map).unwrap();
            for (n, rgb) in [[155, 54, 233], [30, 130, 250], [249, 201, 5], [251, 133, 24], [250, 66, 125]].into_iter().enumerate() {
                let full = StageRect { width: (meter.width as f32 * 1.2338).round() as u32, ..meter };
                let badge = StageRect { x: base.x + full.width - meter.width, ..base };
                paint(&mut f, full, |x| if x < meter.width { [240, 140, 30] } else { [117; 3] });
                paint(&mut f, base, |_| [248; 3]);
                paint(&mut f, badge, |_| rgb);
                let result = hud.observe_boxes(&f, &map, &[], 0.9).turn;
                assert_eq!(result.mood, Some(n as u8 + 1), "{scene} {w}");
                if scene == "training" {
                    assert_eq!((result.observed_max_vital, result.vital_pct), (None, None));
                } else {
                    assert_eq!(result.observed_max_vital, Some(120));
                }
                paint(&mut f, badge, |_| [244; 3]);
                assert_eq!(hud.observe_frame(&f, &map, None, 0.9).unwrap().turn.mood, None);
                paint(&mut f, full, |_| [255; 3]);
                paint(&mut f, meter, |_| [117; 3]);
                paint(&mut f, base, |_| rgb);
                assert_eq!(hud.observe_frame(&f, &map, None, 0.9).unwrap().turn.mood, Some(n as u8 + 1));
            }
        }
    }
}

#[test]
fn unbounded_meter_and_mixed_badges_cannot_select_a_mood_or_shift_custom_regions() {
    let data = layouts();
    let (mut frame, mapper) = blank(720, 1280);
    let mut hud: HudLayout = serde_json::from_value(data["training"]["hud"].clone()).unwrap();
    let preview: EnergyPreviewBar = serde_json::from_value(
        data["training"]["selected_tile"]["energy_preview"].clone()
    ).unwrap();
    let meter = preview.region.pixels(&mapper).unwrap();
    let badge = hud.mood_indicator.as_ref().unwrap().region.pixels(&mapper).unwrap();
    hud.mood_preview = Some(preview);
    let excellent = [250, 66, 125];
    let good = [251, 133, 24];

    // A coloured patch in the right margin cannot move the sample on its own.
    let extended = StageRect { width: (meter.width as f32 * 1.2338).round() as u32, ..meter };
    let shifted = StageRect { x: badge.x + extended.width - meter.width, ..badge };
    paint(&mut frame, shifted, |_| excellent);
    assert_eq!(hud.observe_boxes(&frame, &mapper, &[], 0.9).turn.mood, None);
    paint(&mut frame, extended, |_| [117; 3]);
    // A new cap must displace the old crop, even when the latter has a false
    // majority in a different colour.
    paint(&mut frame, badge, |_| good);
    paint(&mut frame, shifted, |_| excellent);
    assert_eq!(hud.observe_boxes(&frame, &mapper, &[], 0.9).turn.mood, Some(5));
    paint(&mut frame, shifted, |x| if x < shifted.width / 2 { good } else { excellent });
    assert_eq!(hud.observe_boxes(&frame, &mapper, &[], 0.9).turn.mood, None);
    paint(&mut frame, StageRect { width: 720 - meter.x, ..meter }, |_| [117; 3]);
    assert_eq!(hud.observe_boxes(&frame, &mapper, &[], 0.9).turn.mood, None);

    // User-supplied non-Top regions never depend on the energy strip.
    hud.mood_indicator.as_mut().unwrap().region.zone = uma_core::AnchorZone::Scale;
    assert_eq!(hud.observe_boxes(&frame, &mapper, &[], 0.9).turn.mood, Some(4));
}

#[test]
#[ignore = "set CURREN_TRAINING_MOOD_RGBA to the 720 × 1280 RGBA8 replay"]
fn recorded_expanded_training_badge_reads_excellent() {
    let bytes = std::fs::read(std::env::var_os("CURREN_TRAINING_MOOD_RGBA").unwrap()).unwrap();
    assert_eq!(bytes.len(), 720 * 1280 * 4);
    let (mut f, map) = blank(720, 1280);
    f.bytes = bytes.into();
    let data = layouts();
    let mut hud: HudLayout = serde_json::from_value(data["training"]["hud"].clone()).unwrap();
    hud.mood_preview = Some(serde_json::from_value(data["training"]["selected_tile"]["energy_preview"].clone()).unwrap());
    let result = hud.observe_boxes(&f, &map, &[], 0.9).turn;
    assert_eq!(result.mood, Some(5));
    assert_eq!((result.observed_max_vital, result.vital_pct), (None, None));
}

#[test]
fn a_gap_inside_the_bar_does_not_hide_the_mood_to_its_right() {
    let data = layouts();
    for scene in ["cultivation_lobby", "event_choice"] {
        let hud: HudLayout = serde_json::from_value(data[scene]["hud"].clone()).unwrap();
        for width in [720, 1080] {
            let (mut frame, map) = blank(width, width * 16 / 9);
            let base = hud.energy_bar.as_ref().unwrap().region.pixels(&map).unwrap();
            let badge = hud.mood_indicator.as_ref().unwrap().region.pixels(&map).unwrap();
            for scale in [1., 1.2338] {
                let strip = StageRect { width: (base.width as f32 * scale).round() as u32, ..base };
                let moved = StageRect { x: badge.x + strip.width - base.width, ..badge };
                paint(&mut frame, strip, |x| match x {
                    50..60 => [255; 3],
                    _ if x < base.width / 2 => [240, 140, 30],
                    _ => [114; 3],
                });
                paint(&mut frame, moved, |_| [250, 66, 125]);
                let turn = hud.observe_boxes(&frame, &map, &[], 0.9).turn;
                assert_eq!(turn.vital_pct, None);
                assert_eq!(turn.mood, Some(5), "{scene} {width} {scale}");
            }
            paint(&mut frame, StageRect { width: width - base.x, ..base }, |_| [117; 3]);
            assert_eq!(hud.observe_boxes(&frame, &map, &[], 0.9).turn.mood, None);
        }
    }
}
