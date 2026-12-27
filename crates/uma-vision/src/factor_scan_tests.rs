use super::*;
use std::sync::Arc;
use uma_core::PixelFormat;

fn test_layout() -> FactorResultLayout {
    FactorResultLayout {
        row_x_range: [0.050, 0.740],
        row_y_start: 0.135,
        row_y_pitch: 0.062,
        row_height: 0.049,
        max_rows: 9,
        star_x_ranges: [[0.763, 0.805], [0.805, 0.847], [0.847, 0.889]],
        star_y_inset: [0.011, 0.039],
        star_gold_hsv: HsvRange { hue_deg: [28.0, 58.0], saturation: [0.45, 1.0], value: [0.70, 1.0] },
        star_min_coverage: 0.12,
        confirm_button: ButtonSpec {
            region: AnchoredRegion { corners: [0.517, 0.890, 0.910, 0.950], zone: AnchorZone::Bottom },
            background: HsvRange { hue_deg: [65.0, 125.0], saturation: [0.45, 1.0], value: [0.65, 1.0] },
            min_coverage: 0.55,
            min_contrast: 0.30,
            expected_label: Some("确定因子".into()),
        },
        reroll_region: AnchoredRegion { corners: [0.085, 0.870, 0.490, 0.960], zone: AnchorZone::Bottom },
        carousel_row_y_start: Some(0.160),
        carousel_row_y_pitch: Some(0.0628),
        carousel_dots_region: Some(AnchoredRegion { corners: [0.350, 0.136, 0.650, 0.148], zone: AnchorZone::Scale }),
        carousel_prev_button: Some(AnchoredRegion { corners: [0.050, 0.092, 0.118, 0.145], zone: AnchorZone::Scale }),
        carousel_next_button: Some(AnchoredRegion { corners: [0.882, 0.092, 0.950, 0.145], zone: AnchorZone::Scale }),
        carousel_confirm_button: Some(ButtonSpec {
            region: AnchoredRegion { corners: [0.280, 0.890, 0.720, 0.950], zone: AnchorZone::Bottom },
            background: HsvRange { hue_deg: [65.0, 125.0], saturation: [0.45, 1.0], value: [0.65, 1.0] },
            min_coverage: 0.55,
            min_contrast: 0.30,
            expected_label: Some("确定因子".into()),
        }),
    }
}

fn px_box(text: &str, conf: f32, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    OcrTextBox {
        text: text.into(),
        confidence: conf,
        rect_px: StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 },
    }
}

fn paint(buf: &mut [u8], w: u32, h: u32, n: [f64; 4], rgba: [u8; 4]) {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            buf[i..i + 4].copy_from_slice(&rgba);
        }
    }
}

#[test]
fn counts_gold_stars_ignoring_grey_and_parses_free_and_paid_rerolls() {
    let (w, h) = (720, 1280);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    paint(&mut buf, w, h, [0.517, 0.890, 0.910, 0.950], [100, 220, 30, 255]);
    paint(&mut buf, w, h, [0.640, 0.910, 0.780, 0.935], [250, 250, 250, 255]);
    paint(&mut buf, w, h, [0.095, 0.138, 0.250, 0.180], [45, 165, 245, 255]);
    paint(&mut buf, w, h, [0.095, 0.200, 0.250, 0.242], [235, 75, 130, 255]);
    paint(&mut buf, w, h, [0.095, 0.262, 0.250, 0.304], [75, 200, 75, 255]);
    paint(&mut buf, w, h, [0.763, 0.146, 0.805, 0.174], [250, 200, 30, 255]);
    paint(&mut buf, w, h, [0.805, 0.146, 0.847, 0.174], [250, 200, 30, 255]);
    paint(&mut buf, w, h, [0.763, 0.208, 0.805, 0.236], [250, 200, 30, 255]);
    paint(&mut buf, w, h, [0.763, 0.332, 0.889, 0.360], [250, 200, 30, 255]);

    let frame = Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let layout = test_layout();
    let boxes = vec![
        px_box("确定因子", 0.99, [0.632, 0.909, 0.795, 0.936], w, h),
        px_box("还可重新获得3次！", 0.99, [0.173, 0.877, 0.391, 0.898], w, h),
        px_box("重新获得因子", 0.99, [0.166, 0.895, 0.409, 0.923], w, h),
        px_box("训练值消耗0", 0.99, [0.183, 0.924, 0.392, 0.946], w, h),
        px_box("耐力", 0.99, [0.098, 0.148, 0.177, 0.172], w, h),
        px_box("短距离", 0.99, [0.101, 0.210, 0.210, 0.234], w, h),
        px_box("奥义·盛夏激情！！", 0.97, [0.104, 0.272, 0.380, 0.295], w, h),
        px_box("URA决赛", 0.98, [0.104, 0.334, 0.250, 0.358], w, h),
    ];
    let obs = observe_factor_result(&frame, &mapper, &layout, &boxes).expect("factor screen");
    assert_eq!((obs.blue_stat, obs.blue_stars), (Some(1), 2));
    assert_eq!((obs.red_tag.as_deref(), obs.red_stars), (Some("sprint"), 1));
    assert_eq!(obs.green_stars, 0);
    assert!(obs.has_ura_factor);
    assert_eq!(obs.white_factors, vec![ObservedFactorRow { name: "URA决赛".into(), stars: 3 }]);
    assert_eq!((obs.reroll_remaining, obs.reroll_tp, obs.reroll_coins, obs.reroll_carrots), (Some(3), Some(0), None, None));
    assert!(obs.confirm_tap.is_some() && obs.reroll_tap.is_some());

    let mut paid_boxes = boxes;
    paid_boxes[3] = px_box("TP 0 / 金币 500", 0.99, [0.183, 0.924, 0.392, 0.946], w, h);
    let mixed = observe_factor_result(&frame, &mapper, &layout, &paid_boxes).unwrap();
    assert_eq!((mixed.reroll_tp, mixed.reroll_coins, mixed.reroll_carrots), (None, None, None));
    assert!(!mixed.reroll_free);
    paid_boxes[3].text = "扣除马尼×500".into();
    let coins = observe_factor_result(&frame, &mapper, &layout, &paid_boxes).unwrap();
    assert_eq!(coins.reroll_coins, Some(500));
    paid_boxes[3].text = "通行证已生效".into();
    assert!(observe_factor_result(&frame, &mapper, &layout, &paid_boxes).unwrap().reroll_free);
    paid_boxes[3] = px_box("胡萝卜消耗30", 0.99, [0.183, 0.924, 0.392, 0.946], w, h);
    let paid = observe_factor_result(&frame, &mapper, &layout, &paid_boxes).expect("paid factor screen");
    assert_eq!((paid.reroll_tp, paid.reroll_carrots), (None, Some(30)));
}

#[test]
fn factor_viewport_distinguishes_clear_gutter_from_unknown_and_collapsed_list() {
    let (w, h) = (540, 960);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let mut buf = vec![240u8; (w * h * 4) as usize];
    let button = test_layout().confirm_button;
    paint(&mut buf, w, h, button.region.corners, [100, 220, 30, 255]);
    let label = px_box("确定因子", 0.99, [0.632, 0.909, 0.795, 0.936], w, h);
    paint(&mut buf, w, h, [0.640, 0.910, 0.780, 0.935], [250, 250, 250, 255]);
    let mut frame = Frame {
        frame_id: 1,
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        captured_at_ms: 0,
        bytes: Arc::from(buf),
    };
    let mut list = FactorListLayout {
        scrollbar: Some(crate::skill_scrollbar::DEFAULT_SKILL_SCROLLBAR_REGION),
        ..Default::default()
    };
    let fits = list.observe(&frame, &mapper, &[], false);
    assert_eq!((fits.at_top, fits.at_bottom), (Some(true), Some(true)));

    list.expand = Some(button);
    let collapsed = list.observe(&frame, &mapper, &[label], true);
    assert!(collapsed.expand_tap.is_some());
    assert_eq!((collapsed.at_top, collapsed.at_bottom), (None, None));

    Arc::make_mut(&mut frame.bytes).fill(32);
    let unknown = list.observe(&frame, &mapper, &[], true);
    assert_eq!((unknown.at_top, unknown.at_bottom), (None, None));
}

#[test]
fn handles_zero_reroll_continue_and_trainee_without_green_row() {
    let (w, h) = (720, 1280);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    paint(&mut buf, w, h, [0.300, 0.890, 0.700, 0.950], [100, 220, 30, 255]);
    paint(&mut buf, w, h, [0.095, 0.138, 0.250, 0.180], [45, 165, 245, 255]);
    paint(&mut buf, w, h, [0.095, 0.200, 0.250, 0.242], [235, 75, 130, 255]);
    paint(&mut buf, w, h, [0.763, 0.270, 0.889, 0.298], [250, 200, 30, 255]);
    let frame = Frame { frame_id: 2, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let boxes = vec![
        px_box("继续", 0.99, [0.440, 0.905, 0.560, 0.935], w, h),
        px_box("速度", 0.99, [0.098, 0.148, 0.177, 0.172], w, h),
        px_box("英里", 0.99, [0.101, 0.210, 0.210, 0.234], w, h),
        px_box("URA决赛", 0.98, [0.104, 0.272, 0.250, 0.295], w, h),
    ];
    let obs = observe_factor_result(&frame, &mapper, &test_layout(), &boxes).expect("zero reroll factor");
    assert!(obs.confirm_tap.is_none() && obs.reroll_tap.is_none() && obs.continue_tap.is_some());
    assert_eq!((obs.reroll_remaining, obs.green_stars), (None, 0));
    assert!(obs.has_ura_factor);
    assert_eq!(obs.white_factors, vec![ObservedFactorRow { name: "URA决赛".into(), stars: 3 }]);
}

#[test]
fn carousel_dots_and_arrows_survive_visible_reroll_control() {
    let (w, h) = (720, 1280);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    paint(&mut buf, w, h, [0.280, 0.890, 0.720, 0.950], [100, 220, 30, 255]);
    paint(&mut buf, w, h, [0.418, 0.909, 0.582, 0.936], [250, 250, 250, 255]);
    paint(&mut buf, w, h, [0.060, 0.100, 0.105, 0.135], [100, 210, 40, 255]);
    paint(&mut buf, w, h, [0.895, 0.100, 0.940, 0.135], [100, 210, 40, 255]);
    // 4 dots: inactive brown at 0, active green at 2, inactive brown at 1 and 3.
    paint(&mut buf, w, h, [0.460, 0.138, 0.474, 0.146], [120, 75, 25, 255]);
    paint(&mut buf, w, h, [0.482, 0.138, 0.496, 0.146], [120, 75, 25, 255]);
    paint(&mut buf, w, h, [0.504, 0.138, 0.518, 0.146], [105, 220, 30, 255]);
    paint(&mut buf, w, h, [0.526, 0.138, 0.540, 0.146], [120, 75, 25, 255]);
    // Carousel rows start at y=0.160 with pitch 0.0628.
    paint(&mut buf, w, h, [0.095, 0.163, 0.250, 0.205], [45, 165, 245, 255]);
    paint(&mut buf, w, h, [0.095, 0.226, 0.250, 0.268], [235, 75, 130, 255]);
    paint(&mut buf, w, h, [0.095, 0.289, 0.250, 0.331], [75, 200, 75, 255]);
    paint(&mut buf, w, h, [0.763, 0.171, 0.889, 0.199], [250, 200, 30, 255]);
    paint(&mut buf, w, h, [0.763, 0.234, 0.805, 0.262], [250, 200, 30, 255]);
    paint(&mut buf, w, h, [0.763, 0.297, 0.847, 0.325], [250, 200, 30, 255]);

    let frame = Frame { frame_id: 3, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let boxes = vec![
        px_box("重新获得因子", 0.99, [0.10, 0.895, 0.29, 0.923], w, h),
        px_box("新因子1", 0.99, [0.395, 0.102, 0.605, 0.135], w, h),
        px_box("确定因子", 0.99, [0.418, 0.909, 0.582, 0.936], w, h),
        px_box("○毅力", 0.785, [0.056, 0.173, 0.167, 0.199], w, h),
        px_box("O中距离", 0.839, [0.063, 0.236, 0.200, 0.260], w, h),
        px_box("○奥义·盛夏激情！！", 0.90, [0.060, 0.299, 0.365, 0.322], w, h),
    ];
    let obs = observe_factor_result(&frame, &mapper, &test_layout(), &boxes).expect("carousel factor");
    assert!(obs.reroll_tap.is_some());
    assert_eq!((obs.carousel_index, obs.carousel_count), (Some(2), Some(4)));
    assert_eq!(obs.carousel_title.as_deref(), Some("新因子1"));
    assert!(obs.carousel_prev_tap.is_some() && obs.carousel_next_tap.is_some());
    assert!(obs.confirm_tap.is_some() && obs.continue_tap.is_none());
    assert_eq!((obs.blue_stat, obs.blue_stars), (Some(3), 3));
    assert_eq!((obs.red_tag.as_deref(), obs.red_stars, obs.green_stars), (Some("medium"), 1, 2));
    let mut incomplete = boxes;
    incomplete.retain(|b| !b.text.contains("中距离"));
    assert!(observe_factor_result(&frame, &mapper, &test_layout(), &incomplete).unwrap().unreadable_row);
    let mut no_active = frame.bytes.to_vec();
    paint(&mut no_active, w, h, [0.504, 0.138, 0.518, 0.146], [120, 75, 25, 255]);
    let unknown = Frame { bytes: no_active.into(), ..frame };
    let obs = observe_factor_result(&unknown, &mapper, &test_layout(), &incomplete).unwrap();
    assert_eq!((obs.carousel_count, obs.carousel_index), (Some(4), None));
}

#[test]
fn rows_follow_a_list_resting_between_grid_positions() {
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let layout = test_layout();
    let names = ["毅力", "英里", "决不让出领头的景色！", "全国杯", "顺时针○", "弯道能手○", "直线恢复", "专注力", "准备压制", "生活节奏"];
    // At rest on top, then at the bottom, then past it before springing back.
    for (shift, whole) in [(0.0, 0..9), (-0.0424, 0..10), (-0.1945, 3..10)] {
        let mut bytes = vec![250u8; (w * h * 4) as usize];
        let mut boxes = vec![px_box("因子", 0.99, [0.046, 0.104 + shift, 0.115, 0.124 + shift], w, h)];
        for (i, name) in names.iter().enumerate() {
            let y = 0.135 + shift + i as f64 * 0.062;
            if y + 0.03 < 0.0925 || y + 0.02 > 0.70 {
                continue;
            }
            let fill = [[60, 185, 245, 255], [255, 115, 180, 255], [150, 210, 50, 255], [222, 222, 222, 255]][i.min(3)];
            paint(&mut bytes, w, h, [0.05, y.max(0.0925), 0.95, (y + 0.049).min(0.70)], fill);
            paint(&mut bytes, w, h, [0.763, y + 0.011, 0.805, y + 0.039], [255, 200, 40, 255]);
            boxes.push(px_box(name, 0.95, [0.10, y + 0.0125, 0.25, y + 0.0365], w, h));
            if i == 1 {
                // The badge of a fixed factor was read wider than the name beside it.
                boxes.push(px_box("指定", 0.99, [0.20, y + 0.0125, 0.36, y + 0.0365], w, h));
            }
        }
        let frame = Frame {
            frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 1, bytes: Arc::from(bytes),
        };
        let mut out = ObservedFactorScreen::default();
        assert_eq!(usize::from(observe_rows(&frame, &mapper, &layout, &boxes, &mut out)), whole.len(), "{shift}");
        assert!(!out.unreadable_row, "{shift}: {out:?}");
        assert_eq!(out.blue_stat, (whole.start == 0).then_some(3));
        assert_eq!(out.red_tag.as_deref(), (whole.start == 0).then_some("mile"));
        assert_eq!(out.white_factors.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), names[whole.start.max(3)..whole.end]);
    }
}

#[test]
fn stars_of_a_page_sliding_in_are_unknown() {
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    // Offsets of 25 left and 46 right were recorded while a roll was still moving in.
    for (shift, resting) in [(0, true), (2, true), (-25, false), (-30, false), (15, false), (30, false), (46, false)] {
        for gold in 1..=3 {
            let mut bytes = vec![222u8; (w * h * 4) as usize];
            for star in 0..gold {
                let x = f64::from(552 + 30 * star + shift);
                paint(&mut bytes, w, h, [x / 720.0, 0.150, (x + 26.0) / 720.0, 0.170], [255, 200, 40, 255]);
            }
            let boxes = [px_box("全国杯", 0.95, [0.10, 0.1475, 0.25, 0.1715], w, h)];
            let frame = Frame {
                frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 1, bytes: Arc::from(bytes),
            };
            let mut out = ObservedFactorScreen::default();
            observe_rows(&frame, &mapper, &test_layout(), &boxes, &mut out);
            assert_eq!(out.unreadable_row, !resting, "{shift} {gold}: {out:?}");
            assert!(!resting || i32::from(out.white_factors[0].stars) == gold, "{shift} {gold}: {out:?}");
        }
    }
}
