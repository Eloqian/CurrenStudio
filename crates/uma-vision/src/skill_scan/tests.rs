use super::*;
use std::sync::Arc;
use uma_core::{AnchorZone, PixelFormat};

fn test_layout() -> SkillShopLayout {
    SkillShopLayout {
        title_index: None,
        header_region: AnchoredRegion { corners: [0.020, 0.004, 0.220, 0.036], zone: AnchorZone::Top },
        sp_region: AnchoredRegion { corners: [0.680, 0.308, 0.910, 0.348], zone: AnchorZone::Scale },
        list_viewport: AnchoredRegion { corners: [0.045, 0.365, 0.955, 0.790], zone: AnchorZone::Scale },
        scroll_strip: AnchoredRegion { corners: [0.180, 0.380, 0.880, 0.775], zone: AnchorZone::Scale },
        scrollbar_region: None,
        plus_active_hsv: HsvRange { hue_deg: [65.0, 125.0], saturation: [0.50, 1.0], value: [0.65, 1.0] },
        plus_min_coverage: 0.30,
        confirm_button: ButtonSpec {
            region: AnchoredRegion { corners: [0.304, 0.815, 0.696, 0.876], zone: AnchorZone::Bottom },
            background: HsvRange { hue_deg: [65.0, 120.0], saturation: [0.45, 1.0], value: [0.70, 1.0] },
            min_coverage: 0.45, min_contrast: 0.30, expected_label: Some("确定".into()),
        },
        reset_button: None,
        status_button: None,
        back_button: ButtonSpec {
            region: AnchoredRegion { corners: [0.030, 0.892, 0.195, 0.946], zone: AnchorZone::Bottom },
            background: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.22], value: [0.75, 1.0] },
            min_coverage: 0.45, min_contrast: 0.25, expected_label: Some("返回".into()),
        },
        back_button_variants: Vec::new(),
    }
}

fn px_box(text: &str, conf: f32, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    OcrTextBox { text: text.into(), confidence: conf, rect_px: StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } }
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
fn a_balance_read_from_its_ink_has_any_length_but_only_one_digit_may_be_weak() {
    let read = |text, conf| parse_lone_skill_pt(&px_box(text, conf, [0.76, 0.31, 0.86, 0.34], 720, 1280));
    assert_eq!((read("642", 0.90), read("1633", 0.85), read("0", 0.55)), (Some(642), Some(1633), Some(0)));
    for (text, conf) in [("642", 0.84), ("0", 0.49), ("64Z", 0.99), ("+64", 0.99), ("6 42", 0.99), ("O", 0.99)] {
        assert_eq!(read(text, conf), None, "{text} at {conf}");
    }
}

#[test]
fn observe_skill_shop_parses_cards_and_rejects_clipped_rows() {
    let (w, h) = (720, 1280);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    paint(&mut buf, w, h, [0.030, 0.892, 0.195, 0.946], [250, 250, 250, 255]);
    paint(&mut buf, w, h, [0.070, 0.905, 0.140, 0.930], [100, 60, 40, 255]); // contrast for back
    paint(&mut buf, w, h, [0.874, 0.568, 0.935, 0.614], [100, 220, 30, 255]); // card 1 bright green +
    let frame = Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let boxes = vec![
        px_box("技能获取", 0.99, [0.034, 0.009, 0.158, 0.029], w, h),
        px_box("返回", 0.99, [0.065, 0.905, 0.159, 0.930], w, h),
        px_box("2600", 0.99, [0.736, 0.319, 0.855, 0.342], w, h),
        px_box("奥义·盛夏激情！！", 0.95, [0.191, 0.393, 0.433, 0.413], w, h),
        px_box("已获得", 0.99, [0.765, 0.436, 0.861, 0.458], w, h),
        px_box("心头一击", 0.87, [0.191, 0.538, 0.320, 0.558], w, h),
        px_box("啾", 0.87, [0.330, 0.538, 0.370, 0.558], w, h),
        px_box("30%OFF", 0.94, [0.755, 0.551, 0.876, 0.570], w, h),
        px_box("3", 0.99, [0.855, 0.525, 0.880, 0.548], w, h),
        px_box("140", 0.99, [0.776, 0.580, 0.854, 0.603], w, h),
        px_box("部分裁切技能", 0.99, [0.191, 0.765, 0.360, 0.785], w, h), // no visible price inside viewport
    ];
    let obs = observe_skill_shop(&frame, &mapper, &test_layout(), &boxes).expect("shop observed");
    assert_eq!(obs.skill_pt, Some(2600));
    assert_eq!(obs.confirm_tap, None);
    assert_eq!(obs.cards.len(), 2);
    assert_eq!(obs.cards[0].state, SkillPlusState::Acquired);
    assert_eq!(obs.cards[0].name_ocr, "奥义·盛夏激情！！");
    assert_eq!((obs.cards[0].cost, obs.cards[0].plus_tap), (None, None));
    assert_eq!(obs.cards[1].name_ocr, "心头一击啾");
    assert_eq!(obs.cards[1].cost, Some(140));
    assert_eq!(obs.cards[1].hint_discount_pct, Some(30));
    assert_eq!(obs.cards[1].state, SkillPlusState::Available);
    assert!(obs.cards[1].plus_tap.is_some());
}

#[test]
fn clipped_title_and_unreadable_interior_have_distinct_geometry_at_720p() {
    let (w, h) = (720, 1280);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    paint(
        &mut buf,
        w,
        h,
        [0.070, 0.905, 0.140, 0.930],
        [100, 60, 40, 255],
    );
    for cy in [507.0, 768.0] {
        let band = [0.874, (cy - 28.0) / 1280.0, 0.935, (cy + 28.0) / 1280.0];
        paint(&mut buf, w, h, band, [100, 220, 30, 255]);
    }
    let frame = Frame {
        frame_id: 1,
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        captured_at_ms: 0,
        bytes: Arc::from(buf),
    };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let boxes = [
        px_box("技能获取", 0.99, [0.034, 0.009, 0.158, 0.029], w, h),
        px_box("返回", 0.99, [0.065, 0.905, 0.159, 0.930], w, h),
    ];
    let mut layout = test_layout();
    layout.list_viewport.corners[3] = 1010.0 / 1280.0; // Inclusive lower edge.
    let shop = observe_skill_shop(&frame, &mapper, &layout, &boxes).unwrap();
    let list = shop.list_rect_px.unwrap();
    assert_eq!((list.y, list.height), (467, 544));
    assert_eq!(shop.cards.len(), 2);
    for (card, y) in shop.cards.iter().zip([507.0, 768.0]) {
        assert_eq!(card.card_y_norm * f64::from(h), y);
        assert!(card.name_ocr.is_empty() && card.plus_tap.is_none());
    }
    assert!(shop.cards[0].title_clipped(list, h));
    assert!(!shop.cards[1].title_clipped(list, h));
}

#[test]
fn active_button_keeps_unpriced_card_but_not_a_clipped_one() {
    let (w, h) = (720, 1280);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    paint(&mut buf, w, h, [0.070, 0.905, 0.140, 0.930], [100, 60, 40, 255]);
    for top in [0.425, 0.568, 0.758] {
        paint(&mut buf, w, h, [0.874, top, 0.935, top + 0.046], [100, 220, 30, 255]);
    }
    let frame = Frame {
        frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8,
        captured_at_ms: 0, bytes: Arc::from(buf),
    };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let mut boxes = vec![
        px_box("技能获取", 0.99, [0.034, 0.009, 0.158, 0.029], w, h),
        px_box("返回", 0.99, [0.065, 0.905, 0.159, 0.930], w, h),
        px_box("便宜", 0.97, [0.191, 0.393, 0.433, 0.413], w, h),
        px_box("60", 0.99, [0.765, 0.436, 0.861, 0.458], w, h),
        px_box("优先", 0.97, [0.191, 0.538, 0.320, 0.558], w, h),
        px_box("裁切", 0.99, [0.191, 0.728, 0.360, 0.748], w, h),
    ];
    let scan = |boxes: &[OcrTextBox]| {
        observe_skill_shop(&frame, &mapper, &test_layout(), boxes).unwrap().cards
    };
    let cards = scan(&boxes);
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].cost, Some(60));
    assert_eq!(cards[1].name_ocr, "优先");
    assert_eq!(cards[1].cost, None);
    assert_eq!(cards[1].state, SkillPlusState::Available);
    assert!(cards[1].plus_tap.is_some());
    boxes.push(px_box("140", 0.84, [0.776, 0.580, 0.854, 0.603], w, h));
    assert_eq!(scan(&boxes), cards);
    boxes.last_mut().unwrap().confidence = 0.95;
    let restored = scan(&boxes);
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[1].cost, Some(140));
}

#[test]
fn split_discount_cannot_own_the_price_row_at_720p_or_4k() {
    for scale in [1, 3] {
        let (w, h) = (720 * scale, 1280 * scale);
        let mut buf = vec![240u8; (w * h * 4) as usize];
        paint(&mut buf, w, h, [0.070, 0.905, 0.140, 0.930], [100, 60, 40, 255]);
        // A thin green edge in the badge band is not a second button.
        paint(&mut buf, w, h, [0.874, 0.547, 0.935, 0.549], [100, 220, 30, 255]);
        paint(&mut buf, w, h, [0.874, 0.5625, 0.935, 0.609375], [100, 220, 30, 255]);
        let mut frame = Frame {
            frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8,
            captured_at_ms: 0, bytes: Arc::from(buf),
        };
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let label = |text: &str, x: u32, cy: u32, width: u32| OcrTextBox {
            text: text.into(), confidence: 0.98,
            rect_px: StageRect { x: x * scale, y: (cy - 10) * scale, width: width * scale, height: 20 * scale },
        };
        let mut boxes = vec![
            label("技能获取", 32, 25, 72), label("返回", 55, 1174, 45),
            label("40", 547, 708, 28), label("%", 578, 709, 20),
            label("愿者上钩", 143, 695, 104), label("120", 562, 750, 46),
        ];
        let scan = |boxes: &[OcrTextBox]| {
            let mut cards = observe_skill_shop(&frame, &mapper, &test_layout(), boxes).unwrap().cards;
            assert_eq!(cards.len(), 1);
            cards.pop().unwrap()
        };
        let card = scan(&boxes);
        assert_eq!(card.name_ocr, "愿者上钩");
        assert_eq!((card.cost, card.hint_discount_pct), (Some(120), Some(40)));
        assert_eq!(card.plus_tap.unwrap().1, 750 * scale as i32);
        boxes.push(label("130", 562, 751, 46));
        assert_eq!(scan(&boxes).cost, None);
        assert_eq!(scan(&boxes[..5]).cost, None);
        let unknown = scan(&boxes[..4]);
        assert!(unknown.name_ocr.is_empty() && unknown.plus_tap.is_none());
        assert_eq!(unknown.state, SkillPlusState::Available);

        // A disabled row has no active button, so only the price can anchor it.
        let pixels = Arc::get_mut(&mut frame.bytes).unwrap();
        paint(pixels, w, h, [0.874, 0.5625, 0.935, 0.609375], [160, 160, 160, 255]);
        boxes.pop();
        boxes.reverse();
        let shop = observe_skill_shop(&frame, &mapper, &test_layout(), &boxes).unwrap();
        assert_eq!(shop.cards.len(), 1);
        let disabled = &shop.cards[0];
        assert_eq!(disabled.state, SkillPlusState::Disabled);
        assert_eq!((disabled.cost, disabled.hint_discount_pct), (Some(120), Some(40)));
        assert!(disabled.plus_tap.is_none());
    }
}

#[test]
fn wrapped_title_uses_reading_order_and_stays_in_its_card() {
    let list = StageRect { x: 0, y: 0, width: 1000, height: 1000 };
    let boxes = [
        px_box("◎", 0.91, [0.210, 0.408, 0.240, 0.432], 1000, 1000),
        px_box("隔行", 0.96, [0.120, 0.620, 0.260, 0.649], 1000, 1000),
        px_box("跨列", 0.98, [0.510, 0.361, 0.680, 0.391], 1000, 1000),
        px_box("冲刺", 0.95, [0.120, 0.409, 0.200, 0.434], 1000, 1000),
        px_box("最终", 0.99, [0.120, 0.360, 0.280, 0.390], 1000, 1000),
    ];
    let frame = Frame { width: 1000, height: 1000, format: PixelFormat::Rgba8, frame_id: 1, captured_at_ms: 0, bytes: Arc::from([]) };
    let (name, confidence) = row_evidence::read_title(&frame, list, 500, &boxes, None, None).unwrap();
    assert_eq!((name.as_str(), confidence), ("最终冲刺◎", 0.91));
}

#[test]
fn discount_requires_consistent_confident_values_in_this_row() {
    let list = StageRect { x: 0, y: 0, width: 1000, height: 1000 };
    let hint = |s, c| px_box(s, c, [0.72, 0.38, 0.81, 0.42], 1000, 1000);
    let read = |boxes: &[OcrTextBox]| card_hint_discount(list, 500, boxes);
    assert_eq!(read(&[]), None);
    assert_eq!(read(&[hint("40%", 0.84)]), None);
    let mut boxes = [hint("40%", 0.84), hint("20%", 0.98)];
    assert_eq!(read(&boxes), Some(20));
    boxes.reverse();
    assert_eq!(read(&boxes), Some(20));
    boxes[1].confidence = 0.85;
    assert_eq!(read(&boxes), None);
    boxes.reverse();
    assert_eq!(read(&boxes), None);
    assert_eq!(read(&[hint("40%OFF", 0.85)]), Some(40));
    assert_eq!(read(&[hint("50%OFF", 0.99), hint("50％", 0.93)]), Some(50));
    assert_eq!(read(&[hint("20% 50%", 0.95)]), None);
    let neighbor = px_box("50%", 0.99, [0.72, 0.61, 0.81, 0.65], 1000, 1000);
    assert_eq!(read(&[neighbor, hint("20%", 0.94)]), Some(20));
}

/// One buyable row and an empty cart, as on a 720x1280 page.
fn plain_page() -> (Vec<u8>, Vec<OcrTextBox>) {
    let (w, h) = (720, 1280);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    paint(&mut buf, w, h, [0.030, 0.892, 0.195, 0.946], [250, 250, 250, 255]);
    paint(&mut buf, w, h, [0.070, 0.905, 0.140, 0.930], [100, 60, 40, 255]);
    paint(&mut buf, w, h, [0.874, 0.568, 0.935, 0.614], [100, 220, 30, 255]);
    let boxes = vec![
        px_box("技能获取", 0.99, [0.034, 0.009, 0.158, 0.029], w, h),
        px_box("当前技能点数", 0.99, [0.443, 0.319, 0.617, 0.337], w, h),
        px_box("返回", 0.99, [0.065, 0.905, 0.159, 0.930], w, h),
        px_box("2600", 0.99, [0.736, 0.319, 0.855, 0.342], w, h),
        px_box("一心向前", 0.99, [0.191, 0.538, 0.320, 0.558], w, h),
        px_box("104", 0.99, [0.776, 0.580, 0.854, 0.603], w, h),
    ];
    (buf, boxes)
}

fn observe(buf: Vec<u8>, boxes: &[OcrTextBox]) -> Option<ObservedSkillShop> {
    let frame = Frame { frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: buf.into() };
    observe_skill_shop(&frame, &ViewportMapper::from_size(720, 1280).unwrap(), &test_layout(), boxes)
}

#[test]
fn a_split_or_misread_label_does_not_hide_the_page() {
    let (buf, boxes) = plain_page();
    let whole = observe(buf.clone(), &boxes).unwrap();
    assert_eq!((whole.cards.len(), whole.cards[0].cost), (1, Some(104)));
    let mut split = boxes.clone();
    split[0] = px_box("技能获", 0.99, [0.034, 0.009, 0.126, 0.029], 720, 1280);
    split.push(px_box("获取", 0.99, [0.095, 0.009, 0.158, 0.029], 720, 1280));
    split[2] = px_box("返", 0.99, [0.065, 0.905, 0.108, 0.930], 720, 1280);
    split.push(px_box("回", 0.99, [0.114, 0.905, 0.159, 0.930], 720, 1280));
    assert_eq!(observe(buf.clone(), &split).unwrap(), whole);
    let mut misread = boxes.clone();
    misread[0].text = "技能茯取".into();
    // As read on a real page while a touch shimmered over the button.
    misread[2] = OcrTextBox { text: "返习".into(), confidence: 0.83, ..misread[2].clone() };
    assert_eq!(observe(buf.clone(), &misread).unwrap(), whole);
    misread[1].text = "其他点数".into();
    assert!(observe(buf, &misread).is_none(), "nothing names the page");
}

#[test]
fn a_discount_badge_above_the_lower_edge_is_not_a_row() {
    let (mut buf, boxes) = plain_page();
    let px = |x0: f64, y0: f64, x1: f64, y1: f64| [x0 / 720.0, y0 / 1280.0, x1 / 720.0, y1 / 1280.0];
    paint(&mut buf, 720, 1280, px(32.0, 950.0, 687.0, 1011.0), [203, 202, 217, 255]);
    paint(&mut buf, 720, 1280, px(523.0, 968.0, 651.0, 1003.0), [255, 145, 28, 255]);
    assert_eq!(observe(buf, &boxes).unwrap().cards.len(), 1);
}

#[test]
fn a_title_right_of_its_column_has_lost_a_glyph() {
    let (buf, mut boxes) = plain_page();
    boxes[4] = px_box("心向前", 0.999, [0.2111, 0.538, 0.320, 0.558], 720, 1280);
    let shop = observe(buf, &boxes).unwrap();
    assert_eq!((shop.cards[0].name_ocr.as_str(), shop.cards[0].plus_tap), ("", None));
    assert_eq!(shop.cards[0].cost, Some(104));
}

/// Colours from recorded pages of 24 December, as shown and darkened by the game.
#[test]
fn the_card_colour_tells_gold_from_white_or_nothing() {
    let read = |card: [u8; 3]| {
        let mut bytes = [255, 255, 255, 255].repeat(720 * 1280);
        paint(&mut bytes, 720, 1280, [0.045, 0.40, 0.955, 0.52], [card[0], card[1], card[2], 255]);
        let frame = Frame { frame_id: 1, width: 720, height: 1280, captured_at_ms: 0, format: PixelFormat::Rgba8, bytes: Arc::from(bytes) };
        row_evidence::card_is_gold(&frame, StageRect { x: 32, y: 467, width: 657, height: 545 }, 588)
    };
    assert_eq!([[255, 194, 45], [255, 191, 40], [163, 122, 28]].map(read), [Some(true); 3]);
    assert_eq!([[198, 198, 211], [192, 192, 207], [135, 132, 146]].map(read), [Some(false); 3]);
    // The violet card of a learned unique skill.
    assert_eq!(read([161, 108, 156]), None);
}
