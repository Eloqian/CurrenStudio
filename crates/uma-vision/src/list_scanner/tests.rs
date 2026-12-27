use super::*;

fn page(names: &[&str]) -> Vec<ScannedRow> {
    names
        .iter()
        .enumerate()
        .map(|(i, text)| ScannedRow {
            row_index: i,
            bounds_px: StageRect {
                x: 2,
                y: i as u32 * 10,
                width: 5,
                height: 8,
            },
            text: Some((*text).into()),
            badges: vec![],
            is_selected: None,
            tap_center: (4, i as u32 * 10 + 4),
        })
        .collect()
}

#[test]
fn scroll_overlap_preserves_order_and_tracks_unchanged_positions() {
    let prev = page(&["a", "b", "c"]);
    let next = page(&["b", "c", "d"]);
    let moved = scroll_delta(&prev, &next);
    assert_eq!(moved.new_rows, &next[2..]);
    assert!(!moved.at_end);
    let unchanged = scroll_delta(&next, &next);
    assert!(unchanged.at_end);
    assert!(unchanged.new_rows.is_empty());
    let other = page(&["e", "f"]);
    assert_eq!(scroll_delta(&next, &other).new_rows, other);
    let mut shifted = next.clone();
    shifted[0].bounds_px.y += 1;
    assert!(!scroll_delta(&next, &shifted).at_end);
}

#[test]
fn ambiguous_repeated_and_unreadable_rows_never_establish_scroll_end() {
    for mut rows in [
        page(&["a", "a"]),
        page(&["x"]),
        page(&["empty-marker"]),
        page(&[]),
    ] {
        if rows.first().is_some_and(|r| r.text.as_deref() == Some("x")) {
            rows[0].text = None;
        }
        if rows
            .first()
            .is_some_and(|r| r.text.as_deref() == Some("empty-marker"))
        {
            rows[0].badges = vec![("available".into(), None)];
        }
        let delta = scroll_delta(&rows, &rows);
        assert_eq!(delta.new_rows, rows);
        assert!(!delta.at_end);
    }
}

#[test]
fn low_confidence_only_row_returns_empty_rows() {
    use std::sync::Arc;
    use uma_core::{AnchorZone, PixelFormat};

    let frame = Frame {
        frame_id: 1,
        width: 20,
        height: 40,
        format: PixelFormat::Rgba8,
        captured_at_ms: 1,
        bytes: Arc::from(vec![255u8; 20 * 40 * 4]),
    };
    let mapper = ViewportMapper::from_size(20, 40).unwrap();
    let bands = [RowBand {
        region: AnchoredRegion {
            corners: [0.0, 0.0, 1.0, 1.0],
            zone: AnchorZone::Center,
        },
        badges: vec![],
        selected: None,
        selected_label_region: None,
        unselected_label_region: None,
    }];
    let boxes = [OcrTextBox {
        text: "unreadable".into(),
        confidence: 0.4,
        rect_px: StageRect {
            x: 2,
            y: 4,
            width: 12,
            height: 12,
        },
    }];
    assert!(scan_rows(&frame, &mapper, &bands, &boxes, 0.8).is_empty());
}

#[test]
fn geometric_label_selection_handles_low_confidence_artifacts_and_conflicts() {
    use std::sync::Arc;
    use uma_core::{AnchorZone, PixelFormat};

    let frame = Frame {
        frame_id: 1,
        width: 100,
        height: 100,
        format: PixelFormat::Rgba8,
        captured_at_ms: 1,
        bytes: Arc::from(vec![255u8; 100 * 100 * 4]),
    };
    let mapper = ViewportMapper::from_size(100, 100).unwrap();
    let band = RowBand {
        region: AnchoredRegion {
            corners: [0.0, 0.0, 1.0, 1.0],
            zone: AnchorZone::Center,
        },
        badges: vec![],
        selected: None,
        selected_label_region: Some(AnchoredRegion {
            corners: [0.1, 0.1, 0.9, 0.4],
            zone: AnchorZone::Center,
        }),
        unselected_label_region: Some(AnchoredRegion {
            corners: [0.1, 0.6, 0.9, 0.9],
            zone: AnchorZone::Center,
        }),
    };
    let ocr = |text: &str, conf: f32, y: u32| OcrTextBox {
        text: text.into(),
        confidence: conf,
        rect_px: StageRect { x: 40, y, width: 20, height: 10 },
    };

    // Selected slot with low-conf noise ("决定") still keeps row and marks Some(true).
    let sel = scan_rows(
        &frame,
        &mapper,
        std::slice::from_ref(&band),
        &[ocr("力量", 0.99, 20), ocr("决定", 0.70, 50)],
        0.9,
    );
    assert_eq!(sel.len(), 1);
    assert_eq!(sel[0].is_selected, Some(true));
    assert!(sel[0].text.is_none());

    // Unselected slot with low-conf icon artifact ("h") still keeps row and marks Some(false).
    let unsel = scan_rows(
        &frame,
        &mapper,
        std::slice::from_ref(&band),
        &[ocr("h", 0.10, 5), ocr("速度", 0.99, 70)],
        0.9,
    );
    assert_eq!(unsel.len(), 1);
    assert_eq!(unsel[0].is_selected, Some(false));
    assert!(unsel[0].text.is_none());

    // Conflicting hits in both bands fail closed to None.
    let conflict = scan_rows(
        &frame,
        &mapper,
        std::slice::from_ref(&band),
        &[ocr("力量", 0.99, 20), ocr("速度", 0.99, 70)],
        0.9,
    );
    assert_eq!(conflict.len(), 1);
    assert_eq!(conflict[0].is_selected, None);

    // Neither band hit fails closed and drops the empty row.
    let miss = scan_rows(
        &frame,
        &mapper,
        std::slice::from_ref(&band),
        &[ocr("noise", 0.50, 20)],
        0.9,
    );
    assert!(miss.is_empty());
}

#[test]
fn detect_selected_training_slot_isolates_raised_slot_and_rejects_flat_frames() {
    use std::sync::Arc;
    use uma_core::{AnchorZone, PixelFormat};

    let (w, h) = (720u32, 1280u32);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let bands: Vec<_> = (0..5)
        .map(|i| {
            let x0 = 0.06 + i as f64 * 0.178;
            RowBand {
                region: AnchoredRegion { corners: [x0, 0.765, x0 + 0.17, 0.91], zone: AnchorZone::Bottom },
                badges: vec![], selected: None, selected_label_region: None, unselected_label_region: None,
            }
        })
        .collect();
    let flat = Frame {
        frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0,
        bytes: Arc::from(vec![80u8; (w * h * 4) as usize]),
    };
    assert_eq!(detect_selected_training_slot(&flat, &mapper, &bands[..4]), None);
    assert_eq!(detect_selected_training_slot(&flat, &mapper, &bands), None);

    let mut frame = flat;
    let paint = |f: &mut Frame, x0: f64, x1: f64, y0: f64, y1: f64| {
        let bytes = Arc::make_mut(&mut f.bytes);
        for y in (y0 * h as f64) as u32..(y1 * h as f64) as u32 {
            for x in (x0 * w as f64) as u32..(x1 * w as f64) as u32 {
                let off = (y as usize * w as usize + x as usize) * 4;
                bytes[off..off + 3].copy_from_slice(&[250, 250, 250]);
            }
        }
    };
    // Paint selected slot 2 (bot white + lv pill white) vs unselected slot 0 (unsel white only).
    paint(&mut frame, 0.06, 0.23, 0.852, 0.872);
    paint(&mut frame, 0.416, 0.586, 0.832, 0.852);
    paint(&mut frame, 0.416, 0.586, 0.885, 0.905);
    assert_eq!(detect_selected_training_slot(&frame, &mapper, &bands), Some(2));
}
