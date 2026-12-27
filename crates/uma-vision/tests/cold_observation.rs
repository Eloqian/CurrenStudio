use uma_core::{AnchorZone, Frame, PixelFormat, SceneId, StageRect, ViewportMapper};
use uma_vision::{AnchoredRegion, OcrTextBox, SceneRecognizer, TurnLayout, VisionTurnObservation};

const PATCH: AnchoredRegion = AnchoredRegion {
    corners: [0.2, 0.78, 0.6, 0.86],
    zone: AnchorZone::Bottom,
};

fn striped_frame(w: u32, h: u32, format: PixelFormat, channel: usize, reverse: bool) -> Frame {
    // Position an independently rendered bottom-anchored patch in the native playfield.
    let stage_width = f64::from(w).min(f64::from(h) * 9.0 / 16.0);
    let stage_height = stage_width * 16.0 / 9.0;
    let left = (f64::from(w) - stage_width) / 2.0;
    let top = f64::from(h) - stage_height;
    let mut bytes = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let u = (f64::from(x) - left) / stage_width;
            let v = (f64::from(y) - top) / stage_height;
            let mut rgb = [0; 3];
            if (0.2..=0.6).contains(&u) && (0.78..=0.86).contains(&v) {
                rgb[channel] = if (u < 0.4) ^ reverse { 240 } else { 70 };
            }
            match format {
                PixelFormat::Rgba8 => bytes.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]),
                PixelFormat::Bgr8 => bytes.extend_from_slice(&[rgb[2], rgb[1], rgb[0]]),
            }
        }
    }
    Frame {
        frame_id: 1,
        captured_at_ms: 0,
        width: w,
        height: h,
        bytes: bytes.into(),
        format,
    }
}

#[test]
fn scene_requires_texture_and_color_across_wide_and_tall_viewports() {
    let reference = striped_frame(360, 640, PixelFormat::Rgba8, 0, false);
    let mapper = ViewportMapper::from_size(360, 640).unwrap();
    let mut scenes = SceneRecognizer::default();
    scenes
        .add_reference(SceneId::Training, PATCH, &reference, &mapper)
        .unwrap();
    for (w, h) in [(540, 960), (640, 640), (540, 1200)] {
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let frame = striped_frame(w, h, PixelFormat::Bgr8, 0, false);
        assert_eq!(scenes.recognize(&frame, &mapper), SceneId::Training);
    }
    for (channel, reverse) in [(2, false), (0, true)] {
        let frame = striped_frame(360, 640, PixelFormat::Rgba8, channel, reverse);
        assert_eq!(scenes.recognize(&frame, &mapper), SceneId::Unknown);
    }
    scenes
        .add_reference(SceneId::Home, PATCH, &reference, &mapper)
        .unwrap();
    assert_eq!(scenes.recognize(&reference, &mapper), SceneId::Unknown);
}

#[test]
fn sparse_paddock_bar_uses_the_detected_asymmetric_playfield() {
    use uma_core::RunningStyle::{Front, Runaway};
    use uma_vision::paddock_style::{read_bar_with_picker, read_bar_with_picker_mapped};

    // A centered stage would misplace the highlight by one four-style column.
    let mut rgba = vec![0; 480 * 640 * 4];
    for (y, row) in rgba.as_chunks_mut::<{ 480 * 4 }>().0.iter_mut().enumerate() {
        row[30 * 4..390 * 4].fill(70);
        if (328..356).contains(&y) {
            row[354 * 4..370 * 4].fill(255);
        }
    }
    let mapper = ViewportMapper::detect_from_rgba(480, 640, &rgba).unwrap();
    assert!(mapper.pillarbox_verified);
    assert_eq!((mapper.stage.x, mapper.stage.width), (30, 360));
    let frame = Frame {
        frame_id: 1,
        captured_at_ms: 0,
        width: 480,
        height: 640,
        bytes: rgba.into(),
        format: PixelFormat::Rgba8,
    };
    for (five, style) in [(false, Front), (true, Runaway)] {
        assert_eq!(
            read_bar_with_picker_mapped(&frame, &mapper, five),
            Some(style)
        );
        assert_eq!(read_bar_with_picker(&frame, five), Some(style));
    }
}

fn slot(index: u32) -> Option<AnchoredRegion> {
    let x = f64::from(index) / 10.0;
    Some(AnchoredRegion {
        corners: [x, 0.1, x + 0.09, 0.2],
        zone: AnchorZone::Top,
    })
}

fn label(index: u32, value: &str) -> OcrTextBox {
    OcrTextBox {
        text: value.into(),
        confidence: 0.99,
        rect_px: StageRect {
            x: index * 100 + 20,
            y: 250,
            width: 40,
            height: 30,
        },
    }
}

#[test]
fn one_frame_preserves_unknown_fields_and_explicit_zero() {
    let mapper = ViewportMapper::from_size(1000, 2000).unwrap();
    let layout = TurnLayout {
        vital_pct: slot(0),
        mood: slot(1),
        turn: slot(2),
        skill_pt: slot(3),
        five_status: [slot(4), slot(5), None, None, None],
        training_failure_pct: [slot(6), slot(7), None, None, None],
        ..Default::default()
    };
    assert_eq!(
        layout.observe(&mapper, &[], 0.9),
        VisionTurnObservation::default()
    );
    let mut boxes: Vec<_> = ["52.5%", "4", "12/67", "0", "1200", "500", "0％", "100%"]
        .iter()
        .enumerate()
        .map(|(i, v)| label(i as u32, v))
        .collect();
    assert_eq!(
        layout.observe(&mapper, &boxes, 0.9),
        VisionTurnObservation {
            vital_pct: Some(52.5),
            mood: Some(4),
            turn: Some(12),
            skill_pt: Some(0),
            five_status: [Some(1200), Some(500), None, None, None],
            training_failure_pct: [Some(0), Some(100), None, None, None],
            ..Default::default()
        }
    );
    for (b, value) in boxes.iter_mut().zip([
        "?",
        "8",
        "70/67",
        "4294967296",
        "70000",
        "500",
        "101%",
        "2.5%",
    ]) {
        b.text = value.into();
    }
    boxes[5].confidence = 0.3;
    assert_eq!(
        layout.observe(&mapper, &boxes, 0.9),
        VisionTurnObservation::default()
    );
    boxes.push(label(2, "67/67"));
    assert_eq!(layout.observe(&mapper, &boxes, 0.9).turn, None);
}
