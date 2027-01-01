use super::*;
use std::sync::Arc;
use uma_core::{AnchorZone, PixelFormat};

#[test]
fn parses_cn_calendar_countdown_suffix_and_stat_caps() {
    assert_eq!(parse_cn_calendar("12/78", None), Some(12));
    assert_eq!(parse_cn_calendar("初级 出道前", Some("11")), Some(1));
    assert_eq!(parse_cn_calendar("初级 出道前", Some("11回合")), Some(1));
    assert_eq!(parse_cn_calendar("初级 出道前", Some("剩余 11回合")), Some(1));
    assert_eq!(parse_cn_calendar("初级 6月 前半", Some("11回合")), Some(11));
    assert_eq!(parse_cn_calendar("初级出道前", Some("1")), Some(11));
    assert_eq!(parse_cn_calendar("初级 出道前", Some("比赛日")), Some(12));
    assert_eq!(parse_cn_calendar("初级出道前", Some("比賽日")), Some(12));
    assert_eq!(parse_cn_calendar("初级 出道前", None), None);
    assert_eq!(parse_cn_calendar("初级 出道前", Some("12")), None);
    assert_eq!(parse_cn_calendar("初级 6月后", None), Some(12));
    assert_eq!(parse_cn_calendar("经典 7月前", None), Some(37));
    assert_eq!(parse_cn_calendar("资深 12月后", None), Some(72));
    assert_eq!(parse_cn_calendar("初级7月上半月", Some("12")), Some(13));
    assert_eq!(parse_cn_calendar("初级 12月下半月", None), Some(24));
    assert_eq!(parse_cn_calendar("经典 1月上半月", None), Some(25));
    assert_eq!(parse_cn_calendar("资深12月下半月", None), Some(72));
    assert_eq!(parse_cn_calendar("高级 1月上半月", None), Some(49));
    assert_eq!(parse_cn_calendar("高级12月下半月", None), Some(72));
    assert_eq!((parse_cn_calendar("总决赛 预赛", Some("1")), parse_cn_calendar("总决赛 预赛", Some("比赛日"))), (Some(73), Some(74)));
    assert_eq!((parse_cn_calendar("总决赛 半决赛", Some("比赛日")), parse_cn_calendar("总决赛 决赛", Some("比赛日"))), (Some(76), Some(78)));
    assert_eq!(parse_stat_cap("/1500"), Some(1500));
    // A lost or an added digit is no cap and no number of skill points.
    assert_eq!(["/1000", "/2000", "/170", "/999", "/2001"].map(parse_stat_cap), [Some(1000), Some(2000), None, None, None]);
    assert_eq!(["0", "20000", "20001"].map(parse_skill_pt), [Some(0), Some(20_000), None]);
    // While a training plays, the values stand in the limit fields. The rank can add a digit.
    assert_eq!((parse_stat_cap("1300"), parse_stat_cap("3/1722")), (None, None));
}

#[test]
fn tight_ink_rect_isolates_ink_and_clamps_inside_region() {
    let (w, h) = (90u32, 160u32);
    let mut bytes = vec![255u8; (w * h * 4) as usize];
    for y in 36..60 {
        for x in 30..50 {
            let off = ((y * w + x) * 4) as usize;
            bytes[off..off + 4].copy_from_slice(&[220, 20, 20, 255]);
        }
    }
    let frame = Frame {
        frame_id: 1,
        width: w,
        height: h,
        captured_at_ms: 0,
        format: PixelFormat::Rgba8,
        bytes: Arc::from(bytes),
    };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let region = AnchoredRegion {
        corners: [0.20, 0.20, 0.80, 0.45],
        zone: AnchorZone::Scale,
    };
    let crect = region.pixels(&mapper).unwrap();
    let tight = tight_ink_rect(&frame, &mapper, region, 0.25, 0.50, |c| {
        (c.h_deg <= 22.0 || c.h_deg >= 338.0) && c.s >= 0.45 && c.v >= 0.35
    })
    .unwrap();
    assert!(tight.x >= crect.x && tight.y >= crect.y);
    assert!(tight.x + tight.width <= crect.x + crect.width);
    assert!(tight.y + tight.height <= crect.y + crect.height);
    assert!(tight.x > crect.x && tight.width < crect.width);
}

#[test]
fn energy_bar_allows_aa_seam_and_max_vital_divider_and_rejects_occlusion() {
    let bar = EnergyBar {
        region: AnchoredRegion { corners: [0.0, 0.0, 1.0, 1.0], zone: AnchorZone::Top },
        filled: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.24, 1.0], value: [0.52, 1.0] },
        track: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.22], value: [0.15, 0.65] },
    };
    let (w, h) = (360u32, 640u32);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let mk = |paint: &dyn Fn(u32) -> [u8; 4]| {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                buf[off..off + 4].copy_from_slice(&paint(x));
            }
        }
        Frame { frame_id: 1, width: w, height: h, captured_at_ms: 0, format: PixelFormat::Rgba8, bytes: Arc::from(buf) }
    };
    // 60% filled (216/360) + 2px AA seam at boundary
    let f_seam = mk(&|x| if x < 216 { [40, 200, 250, 255] } else if x < 218 { [245, 245, 245, 255] } else { [80, 80, 80, 255] });
    assert!((bar.percent(&f_seam, &mapper).unwrap() - 60.0).abs() < 0.6);

    // 90% filled (324/360) with 2px white max_vital>100 divider tick at x=298..300
    let f_tick = mk(&|x| if (298..300).contains(&x) { [248, 248, 248, 255] } else if x < 324 { [40, 200, 250, 255] } else { [80, 80, 80, 255] });
    assert!((bar.percent(&f_tick, &mapper).unwrap() - 90.0).abs() < 0.6);

    // 10px non-matching occluded strip returns None
    let f_occ = mk(&|x| if (180..190).contains(&x) { [248, 248, 248, 255] } else if x < 216 { [40, 200, 250, 255] } else { [80, 80, 80, 255] });
    assert_eq!(bar.percent(&f_occ, &mapper), None);
}

#[test]
fn alternate_hud_regions_fill_only_unreadable_fields() {
    let mapper = ViewportMapper::from_size(180, 320).unwrap();
    let at = |x: f64, y: f64| AnchoredRegion {
        corners: [x, y, x + 0.12, y + 0.06],
        zone: AnchorZone::Scale,
    };
    let label = |r: AnchoredRegion, s: &str| OcrTextBox {
        text: s.into(),
        confidence: 0.98,
        rect_px: r.pixels(&mapper).unwrap(),
    };
    let layout = TurnLayout {
        turn: Some(at(0.3, 0.1)),
        turn_variants: vec![at(0.1, 0.1)],
        five_status: [Some(at(0.1, 0.6)), Some(at(0.3, 0.6)), None, None, None],
        five_status_variants: [Some(at(0.1, 0.7)), Some(at(0.3, 0.7)), None, None, None],
        skill_pt: Some(at(0.8, 0.6)),
        skill_pt_variants: vec![at(0.8, 0.7)],
        ..Default::default()
    };
    let mut boxes = vec![
        label(at(0.1, 0.1), "初级 12月下半月"),
        label(at(0.1, 0.6), "速度"),
        label(at(0.3, 0.6), "110"),
        label(at(0.1, 0.7), "521"),
        label(at(0.3, 0.7), "382"),
        label(at(0.8, 0.7), "665"),
    ];
    let obs = layout.observe(&mapper, &boxes, 0.9);
    assert_eq!(obs.turn, Some(24));
    assert_eq!(obs.five_status, [Some(521), Some(110), None, None, None]);
    assert_eq!(obs.skill_pt, Some(665));
    boxes.push(label(at(0.3, 0.1), "经典 7月前"));
    boxes.push(label(at(0.8, 0.6), "技能点数 0"));
    let obs = layout.observe(&mapper, &boxes, 0.9);
    assert_eq!((obs.turn, obs.skill_pt), (Some(37), Some(0)));
}

#[test]
fn finals_date_comes_from_the_stage_in_the_goal_line() {
    let region = |corners| Some(AnchoredRegion { corners, zone: uma_core::AnchorZone::Top });
    let layout = TurnLayout {
        turn: region([0.22, 0.03, 0.46, 0.056]),
        turn_countdown: region([0.028, 0.054, 0.132, 0.095]),
        finals_goal: region([0.31, 0.055, 0.82, 0.087]),
        ..Default::default()
    };
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let text = |text: &str, x, y| OcrTextBox {
        text: text.into(), confidence: 0.99, rect_px: uma_core::StageRect { x, y, width: 40, height: 20 },
    };
    let turn = |countdown: &str, goal: &[(&str, u32)]| {
        let mut boxes = vec![text("URA总决赛举办中", 220, 45), text(countdown, 36, 85)];
        boxes.extend(goal.iter().map(|&(part, x)| text(part, x, 80)));
        layout.observe(&mapper, &boxes, 0.9).turn
    };
    for (goal, race) in [("URA总决赛预赛", 74), ("URA总决赛半决赛", 76), ("URA总决赛决赛", 78)] {
        assert_eq!(turn("比赛日", &[(goal, 240), ("中进入前3", 420)]), Some(race));
        assert_eq!(turn("1", &[(goal, 240)]), Some(race - 1));
        assert_eq!(turn("3", &[(goal, 240)]), None);
    }
    // One heading serves six turns, so without a stage none of them is certain.
    assert_eq!(turn("比赛日", &[]), None);
    assert_eq!(parse_cn_calendar("总决赛 决赛", Some("1")), Some(77));
}

#[test]
fn a_weak_piece_of_the_goal_line_asks_for_the_cropped_read() {
    let layout = TurnLayout {
        finals_goal: Some(AnchoredRegion { corners: [0.31, 0.055, 0.82, 0.087], zone: AnchorZone::Top }),
        ..Default::default()
    };
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let piece = |text: &str, confidence, x| OcrTextBox {
        text: text.into(), confidence, rect_px: uma_core::StageRect { x, y: 80, width: 40, height: 20 },
    };
    // The page boxes, the cropped read, then the result. No read is expected without a crop.
    let read = |boxes: &[OcrTextBox], crop: Option<(&str, f32)>| {
        layout.finals_race(&mapper, boxes, 0.9, |_| crop.map(|(text, confidence)| piece(text, confidence, 240)))
    };
    let split = [piece("URA总决赛", 0.99, 240), piece("半", 0.6, 300), piece("决赛", 0.99, 340)];
    let noisy = [piece("URA总决赛半决赛", 0.99, 240), piece("口", 0.3, 480)];
    let weak = [piece("URA总决赛半决赛", 0.88, 240)];
    // 总决赛 and 决赛 do not join across an unread piece.
    assert_eq!(read(&split, None), None);
    assert_eq!(read(&split, Some(("URA总决赛半决赛", 0.95))), Some(76));
    // Noise hides neither a clear stage nor a better reading.
    assert_eq!(read(&noisy, None), Some(76));
    assert_eq!(read(&noisy, Some(("URA总决赛", 0.95))), Some(76));
    for missed in [&weak[..], &[]] {
        assert_eq!(read(missed, None), None);
        assert_eq!(read(missed, Some(("URA总决赛预赛", 0.95))), Some(74));
        assert_eq!(read(missed, Some(("URA总决赛预赛", 0.88))), None);
    }
    let clear = [piece("URA总决赛决赛", 0.99, 240)];
    assert_eq!(layout.finals_race(&mapper, &clear, 0.9, |_| panic!("the page boxes suffice")), Some(78));
}

#[test]
fn a_gold_value_that_lost_its_first_digit_is_not_read() {
    let (width, height) = (180, 320);
    let mapper = ViewportMapper::from_size(width, height).unwrap();
    let field = AnchoredRegion { corners: [0.1, 0.6, 0.22, 0.66], zone: AnchorZone::Scale };
    let rect = field.pixels(&mapper).unwrap();
    let read = |ink: [u8; 3], digits: usize, text: &str| {
        let mut bytes = vec![255; (width * height * 4) as usize];
        // The digits fill about a quarter of the field.
        for y in rect.y + 2..rect.y + rect.height - 2 {
            let start = if digits == 4 { 0 } else { rect.width / 7 };
            for x in (rect.x + start..rect.x + rect.width).step_by(3) {
                bytes[((y * width + x) * 4) as usize..][..3].copy_from_slice(&ink);
            }
        }
        let frame = Frame {
            frame_id: 1, width, height, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into(),
        };
        let layout = HudLayout {
            numbers: TurnLayout { five_status: [Some(field), None, None, None, None], ..Default::default() },
            ..Default::default()
        };
        let boxes = [OcrTextBox { text: text.into(), confidence: 0.99, rect_px: rect }];
        layout.observe_boxes(&frame, &mapper, &boxes, 0.9).turn.five_status[0]
    };
    let (gold, brown) = ([214, 150, 20], [121, 64, 22]);
    assert_eq!(read(gold, 4, "1292"), Some(1292));
    assert_eq!(read(gold, 4, "292"), None);
    assert_eq!(read(brown, 3, "292"), Some(292));
    assert_eq!(read(brown, 3, "1711"), None);
    assert_eq!(read([250, 241, 224], 3, "82"), None);
}

fn shipped_numbers(scene: &str) -> TurnLayout {
    let layouts: serde_json::Value = serde_json::from_str(include_str!(
        "../../../resources/vision_refs/control_layouts.json"
    )).unwrap();
    serde_json::from_value(layouts[scene]["hud"]["numbers"].clone()).unwrap()
}

/// Recorded at speed 1433: the small E of the rank ends at pixel 68 and the slash begins at
/// 71. The digits end at 129, and the column line at 139.5 was read as a colon: /1511:
/// The columns stand 113.5, 226.5, 338.5 and 451.5 pixels further right.
#[test]
fn a_limit_field_holds_the_limit_without_the_rank_and_the_column_line() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    for scene in ["cultivation_lobby", "training"] {
        for (cap, twice) in shipped_numbers(scene).five_status_caps.into_iter().zip([0, 227, 453, 677, 903]) {
            let rect = cap.unwrap().pixels(&mapper).unwrap();
            let (left, right) = (rect.x * 2, (rect.x + rect.width) * 2);
            assert!((2 * 68 + twice + 1..2 * 71 + twice).contains(&left), "{scene} {twice}");
            assert!((2 * 130 + twice..279 + twice).contains(&right), "{scene} {twice}");
        }
    }
}

/// Tap stars hid the end of 400 and of a value over 220, and paled the 5 of 513.
#[test]
fn a_value_that_lost_digits_to_the_tap_effect_is_not_read() {
    assert_eq!(["4", "22", "13", "49"].map(whole_value), [None; 4]);
    assert_eq!(["97", "400", "513"].map(whole_value), [Some(97), Some(400), Some(513)]);
}

/// Recorded on turn 23: the bar stands lower, and the orange title of the trainee fills the
/// normal speed field.
#[test]
fn the_title_over_the_race_day_bar_does_not_hide_the_speed() {
    let numbers = shipped_numbers("cultivation_lobby");
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let mut bytes = vec![255; 720 * 1280 * 4];
    let mut print = |region: Option<AnchoredRegion>, ink: [u8; 3], step: usize| {
        let r = region.unwrap().pixels(&mapper).unwrap();
        for y in r.y..r.y + r.height {
            for x in (r.x + 10..r.x + r.width - 4).step_by(step) {
                bytes[((y * 720 + x) * 4) as usize..][..3].copy_from_slice(&ink);
            }
        }
    };
    print(numbers.five_status[0], [255, 184, 8], 4);
    print(numbers.five_status_variants[0], [152, 88, 40], 4);
    let frame = Frame {
        frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into(),
    };
    let speed = |text: &str| {
        let label = |text: &str, confidence, [x, y, width, height]: [u32; 4]| OcrTextBox {
            text: text.into(), confidence, rect_px: uma_core::StageRect { x, y, width, height },
        };
        let boxes = [label("初学者", 0.9998, [66, 838, 66, 25]), label(text, 0.999, [70, 920, 67, 30])];
        let layout = HudLayout { numbers: numbers.clone(), ..Default::default() };
        layout.observe_boxes(&frame, &mapper, &boxes, 0.9).turn.five_status[0]
    };
    assert_eq!(speed("515"), Some(515));
    assert_eq!(speed("15"), None);
}

/// Recorded on the first turns: the wide gap lowers the crop of the whole line to 0.810 and
/// 0.882, and its second word alone reads at 0.998.
#[test]
fn the_second_word_dates_a_debut_turn_when_the_line_is_unclear() {
    for scene in ["cultivation_lobby", "training", "event_choice", "race_entry"] {
        let numbers = shipped_numbers(scene);
        let turn = |line: (&'static str, f32), word: &'static str, countdown: &'static str| {
            numbers.parse(None, false, |_, s| whole_value(s), |region| {
                let reads = [(numbers.turn, line), (numbers.turn_debut, (word, 0.998)), (numbers.turn_countdown, (countdown, 0.99))];
                let (_, (text, confidence)) = reads.into_iter().find(|(r, _)| region.is_some() && *r == region)?;
                (confidence >= 0.9).then_some(text)
            }).turn
        };
        assert_eq!(turn(("初级  出道前", 0.81), "出道前", "11"), Some(1), "{scene}");
        assert_eq!(turn(("初级  出道前", 0.882), "出道前", "3"), Some(9), "{scene}");
        // The field cuts every later date. These pieces were recorded, or name a stage.
        for piece in ["举办 总决家", "7月上半月", "级9月下半", "决赛", "12"] {
            assert_eq!(turn(("URA总决赛举办中", 0.8), piece, "1"), None, "{piece}");
        }
    }
}

/// Recorded twice on turn 7, clear and still: 184 fills the pixels 303 to 357 of the third
/// column, and the page pass saw only 84 or a piece of it, at 1.000 and 0.985.
#[test]
fn a_value_with_a_printed_digit_beside_its_box_is_not_read() {
    let numbers = shipped_numbers("training");
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let mut bytes = vec![255; 720 * 1280 * 4];
    for y in 860..880 {
        for x in (303..357).step_by(3) {
            bytes[((y * 720 + x) * 4) as usize..][..3].copy_from_slice(&[152, 88, 40]);
        }
    }
    let frame = Frame {
        frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into(),
    };
    let strength = |text: &str, confidence, x, width| {
        let label = OcrTextBox {
            text: text.into(), confidence, rect_px: uma_core::StageRect { x, y: 860, width, height: 24 },
        };
        let layout = HudLayout { numbers: numbers.clone(), ..Default::default() };
        layout.observe_boxes(&frame, &mapper, &[label], 0.9).turn.five_status[2]
    };
    assert_eq!(strength("84", 1.0, 317, 40), None);
    assert_eq!(strength("84", 0.985, 317, 31), None);
    assert_eq!(strength("184", 1.0, 299, 65), Some(184));
}

/// A race-day fade can leave 82 from 823. A flash over a training
/// can hide the last digit of 946. Both numbers still pass ordinary OCR.
#[test]
fn status_digits_must_have_the_width_and_colour_that_the_screen_shows() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let numbers = shipped_numbers("cultivation_lobby");
    for region in [numbers.five_status[2], numbers.five_status_variants[2]].into_iter().flatten() {
        let field = region.pixels(&mapper).unwrap();
        let read = |start: u32, end: u32, color: [u8; 3], label: &str| {
            let mut bytes = vec![255; 720 * 1280 * 4];
            for y in field.y + 6..field.y + field.height - 6 {
                for x in (field.x + start..field.x + end).step_by(2) {
                    bytes[((y * 720 + x) * 4) as usize..][..3].copy_from_slice(&color);
                }
            }
            let frame = Frame {
                frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8,
                captured_at_ms: 0, bytes: bytes.into(),
            };
            let boxes = [OcrTextBox { text: label.into(), confidence: 0.999, rect_px: field }];
            HudLayout { numbers: numbers.clone(), ..Default::default() }
                .observe_boxes(&frame, &mapper, &boxes, 0.9).turn.five_status[2]
        };
        let brown = [161, 93, 41];
        let pale = [210, 173, 144];
        assert_eq!(read(28, 61, brown, "82"), Some(82));
        assert_eq!(read(10, 61, pale, "823"), Some(823));
        assert_eq!(read(10, 61, pale, "82"), None);
        assert_eq!(read(10, 44, brown, "94"), None);
        assert_eq!(read(10, 61, brown, "1711"), None);
        assert_eq!(read(2, 61, brown, "1110"), Some(1110));
        assert_eq!(read(2, 61, [232, 192, 115], "1217"), Some(1217));
        assert_eq!(read(2, 61, [232, 192, 115], "217"), None);
    }
}

/// A bright four-digit status beside a dark column divider. A darkness-only
/// crop picked just the divider when the page pass merged rank and value.
#[test]
fn a_gold_status_is_cropped_to_its_digits_without_the_column_divider() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    for scene in ["training", "cultivation_lobby"] {
        for region in shipped_numbers(scene).five_status.into_iter().flatten() {
            let rect = region.pixels(&mapper).unwrap();
            for rgb in [[220, 150, 0], [152, 88, 40]] {
                let mut bytes = vec![255; 720 * 1280 * 4];
                for y in rect.y + 5..rect.y + rect.height - 3 {
                    for x in rect.x..rect.x + rect.width {
                        let dx = x - rect.x;
                        let pixel = if dx == rect.width - 2 { [90; 3] }
                            else if (2..rect.width - 10).contains(&dx) && dx % 4 < 2 { rgb }
                            else { continue };
                        let at = ((y * 720 + x) * 4) as usize;
                        bytes[at..at + 3].copy_from_slice(&pixel);
                    }
                }
                let frame = Frame { frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8,
                    captured_at_ms: 0, bytes: bytes.into() };
                let crop = tight_ink_rect(&frame, &mapper, region, 0.35, 0.28, status::status_ink).unwrap();
                assert!(crop.x <= rect.x + 2 && crop.width * 2 > rect.width);
                assert!(crop.x + crop.width <= rect.x + rect.width - 2);
            }
        }
    }
}
