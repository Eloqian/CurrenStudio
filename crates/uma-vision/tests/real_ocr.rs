use ab_glyph::{Font, FontArc, ScaleFont, point};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use uma_core::{AnchorZone, Frame, PixelFormat, StageRect, ViewportMapper};
use uma_vision::{
    AnchoredRegion, ButtonSpec, HudLayout, HsvRange, OcrEngine, OcrTextBox, SkillShopLayout,
    TurnLayout, observe_skill_shop, observe_skill_shop_with_ocr,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

fn draw_line(canvas: &mut [u8], font: &FontArc, label: &str, x: u32, baseline: u32) -> StageRect {
    let scaled = font.as_scaled(82.0);
    let mut pen = x as f32;
    for ch in label.chars() {
        let id = scaled.glyph_id(ch);
        let glyph = id.with_scale_and_position(scaled.scale(), point(pen, baseline as f32));
        let outline = scaled.outline_glyph(glyph).unwrap();
        let bounds = outline.px_bounds();
        outline.draw(|i, j, coverage| {
            let index = ((bounds.min.y as u32 + j) * WIDTH + bounds.min.x as u32 + i) as usize * 4;
            canvas[index..index + 3].fill(((1.0 - coverage) * 255.0).round() as u8);
        });
        pen += scaled.h_advance(id);
    }
    StageRect {
        x: x - 8,
        y: baseline - 60,
        width: (pen - x as f32).ceil() as u32 + 16,
        height: 72,
    }
}

#[test]
#[ignore = "requires CURREN_OCR_DLL and CURREN_OCR_MODELS (or CURREN_DATA_DIR)"]
fn real_models_read_crops_and_locate_text_in_full_frame() {
    let data_dir = env::var_os("CURREN_DATA_DIR").map(PathBuf::from);
    let Some(runtime) = env::var_os("CURREN_OCR_DLL")
        .map(PathBuf::from)
        .or_else(|| data_dir.as_ref().map(|d| d.join("sidecars/onnxruntime.dll")))
        .filter(|p| p.is_file())
    else {
        eprintln!("skipping: set CURREN_OCR_DLL or CURREN_DATA_DIR");
        return;
    };
    let Some(models) = env::var_os("CURREN_OCR_MODELS")
        .map(PathBuf::from)
        .or_else(|| data_dir.as_ref().map(|d| d.join("ocr")))
        .filter(|p| p.is_dir())
    else {
        eprintln!("skipping: set CURREN_OCR_MODELS or CURREN_DATA_DIR");
        return;
    };
    let font_path = env::var_os("CURREN_OCR_TEST_FONT")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(r"C:\Windows\Fonts\arial.ttf").into());
    if !font_path.is_file() {
        eprintln!("skipping: test font missing at {}", font_path.display());
        return;
    }
    let font = FontArc::try_from_vec(fs::read(font_path).unwrap()).unwrap();
    let mut canvas = vec![255; (WIDTH * HEIGHT * 4) as usize];
    let labels = ["1200", "500", "12/67", "Turn", "150", "600", "750", "30"];
    let regions = [
        draw_line(&mut canvas, &font, labels[0], 140, 180),
        draw_line(&mut canvas, &font, labels[1], 700, 370),
        draw_line(&mut canvas, &font, labels[2], 240, 640),
        draw_line(&mut canvas, &font, labels[3], 800, 740),
        draw_line(&mut canvas, &font, labels[4], 740, 180),
        draw_line(&mut canvas, &font, labels[5], 220, 370),
        draw_line(&mut canvas, &font, labels[6], 720, 640),
        draw_line(&mut canvas, &font, labels[7], 210, 740),
    ];
    let frame = Frame {
        frame_id: 1,
        width: WIDTH,
        height: HEIGHT,
        format: PixelFormat::Rgba8,
        bytes: canvas.into(),
        captured_at_ms: 0,
    };
    let mut ocr = OcrEngine::load(&runtime, &models).unwrap();
    let mapper = ViewportMapper::from_size(WIDTH, HEIGHT).unwrap();
    let r = regions[1];
    let stage = mapper.stage;
    let region = AnchoredRegion {
        zone: AnchorZone::Center,
        corners: [
            f64::from(r.x - stage.x) / f64::from(stage.width),
            f64::from(r.y) / f64::from(HEIGHT),
            f64::from(r.x + r.width - 1 - stage.x) / f64::from(stage.width),
            f64::from(r.y + r.height - 1) / f64::from(HEIGHT),
        ],
    };
    let layout = HudLayout {
        numbers: TurnLayout {
            skill_pt: Some(region),
            ..Default::default()
        },
        ..Default::default()
    };
    let hud = layout
        .observe_frame(&frame, &mapper, Some(&ocr), 0.9)
        .unwrap();
    assert_eq!(hud.turn.skill_pt, Some(500));
    assert_eq!(hud.turn.turn, None);
    for (region, label) in regions.into_iter().zip(labels) {
        let line = ocr.recognize_roi(&frame, region).unwrap().unwrap();
        assert_eq!(line.text, label);
        assert_eq!(line.rect_px, region);
        assert!(line.confidence > 0.9);
    }
    let lines = ocr.recognize(&frame).unwrap();
    assert_eq!(lines.len(), labels.len());
    assert!(lines.iter().is_sorted_by_key(|line| (line.rect_px.y, line.rect_px.x)));
    for (label, expected) in labels.into_iter().zip(regions) {
        let line = lines.iter().find(|l| l.text == label).expect(label);
        let rect = line.rect_px;
        assert_eq!(ocr.recognize_roi(&frame, rect).unwrap().as_ref(), Some(line));
        let cx = expected.x + expected.width / 2;
        let cy = expected.y + expected.height / 2;
        assert!(
            (rect.x..rect.x + rect.width).contains(&cx)
                && (rect.y..rect.y + rect.height).contains(&cy)
        );
    }

    // Skill-shop reset button ROI fallback recovers `"Reset"` inside a bordered white pill.
    let (sw, sh) = (720u32, 1280u32);
    let mut shop_bytes = vec![230; (sw * sh * 4) as usize];
    for y in 1080..1160u32 {
        for x in 460..680u32 {
            let border = !(1084..1156).contains(&y) || !(464..676).contains(&x);
            let idx = (y * sw + x) as usize * 4;
            shop_bytes[idx..idx + 3].fill(if border { 90 } else { 255 });
            shop_bytes[idx + 3] = 255;
        }
    }
    let scaled = font.as_scaled(44.0);
    let mut pen = 510.0f32;
    for ch in "Reset".chars() {
        let id = scaled.glyph_id(ch);
        let glyph = id.with_scale_and_position(scaled.scale(), point(pen, 1134.0));
        if let Some(outline) = scaled.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            outline.draw(|i, j, cov| {
                let idx = ((bounds.min.y as u32 + j) * sw + bounds.min.x as u32 + i) as usize * 4;
                shop_bytes[idx..idx + 3].fill(((1.0 - cov) * 255.0).round() as u8);
            });
        }
        pen += scaled.h_advance(id);
    }
    for y in 1080..1160u32 {
        for x in 140..340u32 {
            let white_bar = (1110..1130).contains(&y) && (200..280).contains(&x);
            let idx = (y * sw + x) as usize * 4;
            if white_bar {
                shop_bytes[idx..idx + 3].fill(255);
            } else {
                shop_bytes[idx] = 100;
                shop_bytes[idx + 1] = 220;
                shop_bytes[idx + 2] = 30;
            }
            shop_bytes[idx + 3] = 255;
        }
    }
    let shop_frame = Frame {
        frame_id: 2,
        width: sw,
        height: sh,
        format: PixelFormat::Rgba8,
        bytes: shop_bytes.into(),
        captured_at_ms: 0,
    };
    let shop_mapper = ViewportMapper::from_size(sw, sh).unwrap();
    let reg = |l: f64, t: f64, r: f64, b: f64| AnchoredRegion {
        zone: AnchorZone::Bottom,
        corners: [l / f64::from(sw), t / f64::from(sh), r / f64::from(sw), b / f64::from(sh)],
    };
    let white = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.25], value: [0.7, 1.0] };
    let green = HsvRange { hue_deg: [65.0, 125.0], saturation: [0.4, 1.0], value: [0.6, 1.0] };
    let shop_layout = SkillShopLayout {
        title_index: None,
        header_region: reg(20.0, 10.0, 220.0, 60.0),
        sp_region: reg(460.0, 360.0, 660.0, 440.0),
        list_viewport: reg(30.0, 460.0, 690.0, 1020.0),
        scroll_strip: reg(120.0, 480.0, 620.0, 1000.0),
        scrollbar_region: None,
        plus_active_hsv: green,
        plus_min_coverage: 0.3,
        confirm_button: ButtonSpec {
            region: reg(140.0, 1080.0, 340.0, 1160.0),
            background: green,
            min_coverage: 0.4,
            min_contrast: 0.2,
            expected_label: Some("OK".into()),
        },
        status_button: None,
        reset_button: Some(ButtonSpec {
            region: reg(460.0, 1080.0, 680.0, 1160.0),
            background: white,
            min_coverage: 0.4,
            min_contrast: 0.25,
            expected_label: Some("Reset".into()),
        }),
        back_button: ButtonSpec {
            region: reg(140.0, 1080.0, 340.0, 1160.0),
            background: green,
            min_coverage: 0.4,
            min_contrast: 0.2,
            expected_label: Some("OK".into()),
        },
        back_button_variants: vec![],
    };
    let mock_boxes = vec![
        OcrTextBox {
            text: "技能获取".into(),
            confidence: 0.99,
            rect_px: StageRect { x: 40, y: 20, width: 140, height: 24 },
        },
        OcrTextBox {
            text: "OK".into(),
            confidence: 0.99,
            rect_px: StageRect { x: 200, y: 1108, width: 80, height: 24 },
        },
    ];
    let without_ocr = observe_skill_shop(&shop_frame, &shop_mapper, &shop_layout, &mock_boxes).unwrap();
    assert_eq!(without_ocr.reset_tap, None);
    let with_ocr =
        observe_skill_shop_with_ocr(&shop_frame, &shop_mapper, &shop_layout, &mock_boxes, Some(&ocr))
            .unwrap();
    assert!(with_ocr.reset_tap.is_some());
}

#[test]
fn relative_library_path_is_rejected_before_session_creation() {
    assert!(matches!(
        OcrEngine::load(Path::new("onnxruntime.dll"), Path::new(".")),
        Err(uma_vision::OcrError::Invalid(_))
    ));
}
