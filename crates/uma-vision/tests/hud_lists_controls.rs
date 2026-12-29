use uma_core::{AnchorZone, Frame, PixelFormat, StageRect, ViewportMapper};
use uma_vision::*;

const SCREENS: [(u32, u32); 3] = [(720, 1280), (1080, 1920), (2160, 3840)];
const GREEN: HsvRange = HsvRange {
    hue_deg: [115., 125.],
    saturation: [0.9, 1.],
    value: [0.7, 1.],
};
const RED: HsvRange = HsvRange {
    hue_deg: [355., 5.],
    ..GREEN
};
const BLUE: HsvRange = HsvRange {
    hue_deg: [235., 245.],
    ..GREEN
};
const YELLOW: HsvRange = HsvRange {
    hue_deg: [55., 65.],
    ..GREEN
};
const CYAN: HsvRange = HsvRange {
    hue_deg: [175., 185.],
    ..GREEN
};
const TRACK: HsvRange = HsvRange {
    hue_deg: [0., 360.],
    saturation: [0., 0.05],
    value: [0.45, 0.55],
};

type Rect = [u32; 4];

fn region([x, y, right, bottom]: Rect) -> AnchoredRegion {
    AnchoredRegion {
        corners: [
            x as f64 / 720.,
            y as f64 / 1280.,
            right as f64 / 720.,
            bottom as f64 / 1280.,
        ],
        zone: AnchorZone::Center,
    }
}

struct Canvas {
    w: u32,
    h: u32,
    bytes: Vec<u8>,
    format: PixelFormat,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        let format = if w == 1080 {
            PixelFormat::Bgr8
        } else {
            PixelFormat::Rgba8
        };
        let channels = if format == PixelFormat::Bgr8 { 3 } else { 4 };
        Self {
            w,
            h,
            bytes: vec![0; (w * h * channels) as usize],
            format,
        }
    }
    fn bounds(&self, [x, y, right, bottom]: Rect) -> StageRect {
        let scale_x = |n| (n * self.w + 360u32) / 720;
        let scale_y = |n| (n * self.h + 640u32) / 1280;
        let (x, y) = (scale_x(x), scale_y(y));
        StageRect {
            x,
            y,
            width: scale_x(right) - x + 1,
            height: scale_y(bottom) - y + 1,
        }
    }
    fn draw(&mut self, rect: Rect, [r, g, b]: [u8; 3]) {
        let rect = self.bounds(rect);
        let rgba = [r, g, b, 255];
        let bgr = [b, g, r];
        let pixel: &[u8] = if self.format == PixelFormat::Bgr8 {
            &bgr
        } else {
            &rgba
        };
        for y in rect.y..rect.y + rect.height {
            let start = ((y * self.w + rect.x) as usize) * pixel.len();
            for p in self.bytes[start..start + rect.width as usize * pixel.len()]
                .chunks_exact_mut(pixel.len())
            {
                p.copy_from_slice(pixel);
            }
        }
    }
    fn label(&self, rect: Rect, text: &str) -> OcrTextBox {
        OcrTextBox {
            text: text.into(),
            rect_px: self.bounds(rect),
            confidence: 0.98,
        }
    }
    fn frame(self) -> Frame {
        Frame {
            frame_id: 1,
            width: self.w,
            height: self.h,
            bytes: self.bytes.into(),
            format: self.format,
            captured_at_ms: 1,
        }
    }
}

fn marker(r: Rect) -> ColorMarker {
    ColorMarker {
        region: region(r),
        present: GREEN,
        absent: TRACK,
    }
}

#[test]
fn reads_five_stats_turn_and_selected_training_at_three_resolutions() {
    for (w, h) in SCREENS {
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let mut canvas = Canvas::new(w, h);
        let energy = [100, 80, 500, 94];
        canvas.draw(energy, [128; 3]);
        canvas.draw([100, 80, 259, 94], [0, 200, 0]);
        let mood = [530, 80, 590, 94];
        canvas.draw(mood, [220, 0, 0]);
        let slot = |i: usize, y| {
            let x = 12 + i as u32 * 110;
            [x, y, x + 80, y + 30]
        };
        let five_status = std::array::from_fn(|i| Some(region(slot(i, 200))));
        // Draw the visible extent of the right-aligned digits under the OCR boxes.
        for (i, start) in [32, 2, 12, 12, 12].into_iter().enumerate() {
            let [left, top, right, bottom] = slot(i, 200);
            let ink = if i == 1 { [222, 167, 33] } else { [155, 88, 35] };
            canvas.draw([left + start, top + 5, right - 10, bottom - 5], ink);
        }
        let mut boxes: Vec<_> = ["97", "1200", "999", "534", "120"]
            .iter()
            .enumerate()
            .map(|(i, v)| canvas.label(slot(i, 200), v))
            .collect();
        boxes.extend(
            ["12/67", "230", "0%"]
                .iter()
                .enumerate()
                .map(|(i, v)| canvas.label(slot(i, 280), v)),
        );
        boxes.extend(
            ["+16", "+0", "+8", "?", "+3", "+5"]
                .iter()
                .enumerate()
                .map(|(i, v)| canvas.label(slot(i, 400), v)),
        );
        let badges = [
            [70, 500, 90, 520],
            [120, 500, 140, 520],
            [170, 500, 190, 520],
        ];
        for (r, color) in badges.into_iter().zip([[0, 200, 0], [128; 3], [0, 200, 0]]) {
            canvas.draw(r, color);
        }
        let mut layout = HudLayout {
            numbers: TurnLayout {
                five_status,
                turn: Some(region(slot(0, 280))),
                skill_pt: Some(region(slot(1, 280))),
                training_failure_pct: [None, None, Some(region(slot(2, 280))), None, None],
                ..Default::default()
            },
            energy_bar: Some(EnergyBar {
                region: region(energy),
                filled: GREEN,
                track: TRACK,
            }),
            mood_indicator: Some(MoodIndicator {
                region: region(mood),
                colors: [BLUE, CYAN, GREEN, YELLOW, RED],
            }),
            ..Default::default()
        };
        layout.training[2] = TrainingLayout {
            stat_gains: std::array::from_fn(|i| Some(region(slot(i, 400)))),
            skill_pt_gain: Some(region(slot(5, 400))),
            friend_badges: badges.map(marker).into(),
            rainbow_badges: vec![marker(badges[1])],
        };
        let frame = canvas.frame();
        let hud = layout.observe_boxes(&frame, &mapper, &boxes, 0.9);
        assert!((hud.turn.vital_pct.unwrap() - 40.).abs() < 0.2);
        assert_eq!(hud.turn.mood, Some(5));
        assert_eq!(hud.turn.turn, Some(12));
        assert_eq!(hud.turn.skill_pt, Some(230));
        assert_eq!(
            hud.turn.five_status,
            [Some(97), Some(1200), Some(999), Some(534), Some(120)]
        );
        assert_eq!(
            hud.turn.training_failure_pct,
            [None, None, Some(0), None, None]
        );
        assert_eq!(
            hud.training[2],
            TrainingProjection {
                stat_gains: [Some(16), Some(0), Some(8), None, Some(3)],
                skill_pt_gain: Some(5),
                friend_count: Some(2),
                rainbow_count: Some(0)
            }
        );
        assert_eq!(hud.training[1], TrainingProjection::default());
        let color_only = layout.observe_frame(&frame, &mapper, None, 0.9).unwrap();
        assert_eq!(color_only.turn.turn, None);
        assert_eq!(color_only.turn.vital_pct, hud.turn.vital_pct);
        assert_eq!(color_only.training[2].friend_count, Some(2));
    }
}

#[test]
fn energy_endpoints_require_a_visible_track_and_mood_requires_unique_color() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let bar = [20, 80, 400, 96];
    let layout = HudLayout {
        energy_bar: Some(EnergyBar {
            region: region(bar),
            filled: GREEN,
            track: TRACK,
        }),
        mood_indicator: Some(MoodIndicator {
            region: region(bar),
            colors: [GREEN, GREEN, RED, CYAN, YELLOW],
        }),
        ..Default::default()
    };
    for (color, expected) in [
        ([128; 3], Some(0.)),
        ([0, 200, 0], Some(100.)),
        ([0; 3], None),
    ] {
        let mut canvas = Canvas::new(720, 1280);
        canvas.draw(bar, color);
        let hud = layout
            .observe_frame(&canvas.frame(), &mapper, None, 0.9)
            .unwrap();
        assert_eq!(hud.turn.vital_pct, expected);
        assert_eq!(hud.turn.mood, None);
    }
    let mut canvas = Canvas::new(720, 1280);
    canvas.draw(bar, [128; 3]);
    canvas.draw([120, 80, 300, 96], [0, 200, 0]);
    let mut frame = canvas.frame();
    assert_eq!(
        layout
            .observe_boxes(&frame, &mapper, &[], 0.9)
            .turn
            .vital_pct,
        None
    );
    frame.bytes = vec![0; 3].into();
    assert_eq!(
        layout.observe_boxes(&frame, &mapper, &[], 0.9),
        HudObservation::default()
    );
}

#[test]
fn list_observes_only_visible_rows_and_preserves_unknown_markers_and_text() {
    for (w, h) in SCREENS {
        let mut canvas = Canvas::new(w, h);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let bands: Vec<_> = (0..3)
            .map(|i| {
                let y = 120 + i * 140;
                RowBand {
                    region: region([40, y, 600, y + 100]),
                    badges: vec![("available".into(), marker([480, y + 20, 500, y + 40]))],
                    selected: Some(marker([550, y + 20, 570, y + 40])),
                    selected_label_region: None,
                    unselected_label_region: None,
                }
            })
            .collect();
        canvas.draw([480, 140, 500, 160], [0, 200, 0]);
        canvas.draw([550, 140, 570, 160], [128; 3]);
        canvas.draw([550, 280, 570, 300], [0, 200, 0]);
        let mut boxes = vec![
            canvas.label([65, 160, 90, 170], "B"),
            canvas.label([65, 140, 90, 150], "A"),
            canvas.label([65, 280, 90, 290], "C"),
            canvas.label([5, 80, 70, 90], "outside"),
        ];
        boxes[2].confidence = 0.4;
        let bounds = canvas.bounds([40, 120, 600, 220]);
        let rows = scan_rows(&canvas.frame(), &mapper, &bands, &boxes, 0.9);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            ScannedRow {
                row_index: 0,
                bounds_px: bounds,
                text: Some("A B".into()),
                badges: vec![("available".into(), Some(true))],
                is_selected: Some(false),
                tap_center: (bounds.x + bounds.width / 2, bounds.y + bounds.height / 2)
            }
        );
        assert_eq!(rows[1].text, None);
        assert_eq!(rows[1].is_selected, Some(true));
        assert_eq!(rows[1].badges[0].1, None);
    }
}

#[test]
fn modal_and_slots_require_independent_color_contrast_and_label_evidence() {
    for (w, h) in SCREENS {
        let mut canvas = Canvas::new(w, h);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let buttons = [
            [60, 880, 260, 960],
            [400, 880, 600, 960],
            [60, 980, 260, 1060],
        ];
        for (rect, color) in buttons
            .into_iter()
            .zip([[0, 200, 0], [210, 0, 0], [0, 200, 0]])
        {
            canvas.draw(rect, color);
        }
        let words = [[115, 910, 185, 930], [455, 910, 525, 930]];
        for r in words {
            canvas.draw(r, [255; 3]);
        }
        let boxes = [
            canvas.label(words[0], "OK"),
            canvas.label(words[1], "Cancel"),
        ];
        let spec = |i: usize, bg, label: &str| ButtonSpec {
            region: region(buttons[i]),
            background: bg,
            min_coverage: 0.72,
            min_contrast: 0.35,
            expected_label: Some(label.into()),
        };
        let confirm = spec(0, GREEN, "OK");
        let cancel = spec(1, RED, "Cancel");
        let center = canvas.bounds(buttons[0]);
        let frame = canvas.frame();
        let modal =
            probe_confirm_cancel_modal(&frame, &mapper, &confirm, &cancel, &boxes, 0.9).unwrap();
        assert_eq!(
            modal.confirm.tap_center,
            (center.x + center.width / 2, center.y + center.height / 2)
        );
        assert_eq!(modal.cancel.label.as_deref(), Some("Cancel"));
        assert!(
            probe_confirm_cancel_modal(&frame, &mapper, &confirm, &confirm, &boxes, 0.9).is_none()
        );
        assert!(
            probe_confirm_cancel_modal(&frame, &mapper, &confirm, &cancel, &boxes[..1], 0.9)
                .is_none()
        );
        assert!(probe_button(&frame, &mapper, &spec(0, RED, "OK"), &boxes, 0.9).is_none());
        assert!(probe_button(&frame, &mapper, &confirm, &boxes, 0.999).is_none());
        let with_noise = [
            boxes[0].clone(),
            boxes[1].clone(),
            OcrTextBox {
                text: "A".into(),
                confidence: 0.25,
                rect_px: boxes[0].rect_px,
            },
        ];
        assert!(probe_button(&frame, &mapper, &confirm, &with_noise, 0.9).is_some());
        let with_extra = [
            boxes[0].clone(),
            boxes[1].clone(),
            OcrTextBox {
                text: "Extra".into(),
                confidence: 0.95,
                rect_px: boxes[0].rect_px,
            },
        ];
        assert!(probe_button(&frame, &mapper, &confirm, &with_extra, 0.9).is_none());
        // One word found as two pieces, in any order.
        let r = boxes[0].rect_px;
        let half = |text: &str, x| OcrTextBox {
            text: text.into(), confidence: 0.95, rect_px: StageRect { x, width: r.width / 2, ..r },
        };
        let split = [half("K", r.x + r.width / 2), half("O", r.x)];
        assert!(probe_button(&frame, &mapper, &confirm, &split, 0.9).is_some());
        assert!(probe_button(&frame, &mapper, &confirm, &split[..1], 0.9).is_none());
        let flat = ButtonSpec {
            expected_label: None,
            ..spec(2, GREEN, "")
        };
        let without_label = ButtonSpec {
            expected_label: None,
            ..confirm
        };
        let slots = probe_slot_grid(&frame, &mapper, &[without_label, flat, cancel], &[], 0.9);
        assert_eq!(
            slots.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, false]
        );
    }
}
