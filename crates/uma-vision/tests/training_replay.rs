//! Offline replay. Keep the JSON manifest and its raw RGBA frames outside the source tree.
//! An expected null means the screen cannot establish the value, including during transitions.
use serde::Deserialize;
use std::{env, fs, path::PathBuf};
use uma_core::{Frame, PixelFormat, ViewportMapper};
use uma_vision::{
    HudLayout, OcrEngine, RowBand, SelectedTileLayout, TilePartnerRefs, UafRoiLayout,
    observe_selected_tile, uaf_selected_training,
};

#[derive(Deserialize)]
struct Case {
    file: String,
    width: u32,
    height: u32,
    slot: usize,
    /// Five attribute gains, skill points, and failure rate.
    expected: [Option<u16>; 7],
    /// Exercise the same reward pixels without depending on the current stat reading.
    #[serde(default)]
    omit_stats: bool,
}

#[test]
#[ignore = "requires private CURREN_TRAINING_CASES and CURREN_DATA_DIR"]
fn training_previews_match_the_recorded_cases() {
    let root = PathBuf::from(env::var_os("CURREN_DATA_DIR").expect("installed data directory"));
    let manifest = PathBuf::from(env::var_os("CURREN_TRAINING_CASES").expect("private replay manifest"));
    let cases: Vec<Case> = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    assert!(!cases.is_empty());
    let mut ocr = OcrEngine::load(&root.join("sidecars/onnxruntime.dll"), &root.join("ocr")).unwrap();
    let layouts: serde_json::Value = serde_json::from_str(include_str!(
        "../../../resources/vision_refs/control_layouts.json"
    )).unwrap();
    let training = &layouts["training"];
    let hud: HudLayout = serde_json::from_value(training["hud"].clone()).unwrap();
    let rows: Vec<RowBand> = serde_json::from_value(training["rows"].clone()).unwrap();
    let mut tile: SelectedTileLayout = serde_json::from_value(training["selected_tile"].clone()).unwrap();
    (tile.facility_level, tile.facility_level_header) = (None, None);
    let uaf: UafRoiLayout = serde_json::from_str(include_str!(
        "../../../resources/vision_refs/uaf_roi_layout.json"
    )).unwrap();

    let mut wrong = 0;
    for (i, case) in cases.iter().enumerate() {
        let frame = Frame {
            width: case.width, height: case.height, frame_id: i as u64 + 1, captured_at_ms: i as u64,
            format: PixelFormat::Rgba8, bytes: fs::read(manifest.parent().unwrap().join(&case.file)).unwrap().into(),
        };
        assert_eq!(Some(frame.bytes.len()), frame.expected_byte_len(), "case {i}");
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let slot = uaf_selected_training(&frame, &mapper, &uaf);
        if slot != Some(case.slot) {
            eprintln!("case {i}: expected slot {}, got {slot:?}", case.slot);
            wrong += 1;
            continue;
        }
        let boxes = ocr.recognize(&frame).unwrap();
        let five_status = if case.omit_stats {
            [None; 5]
        } else {
            hud.observe_boxes_with_ocr(&frame, &mapper, &boxes, Some(&ocr), 0.9, false).turn.five_status
        };
        let detail = observe_selected_tile(case.slot, &frame, &mapper, &tile, &boxes, 0.9, TilePartnerRefs {
            rows: &rows, deck_vectors: &Default::default(), npc_vectors: &Default::default(),
            ocr: Some(&ocr), five_status,
        });
        let [s, t, p, g, w] = detail.stat_gains;
        let got = [s, t, p, g, w, detail.skill_pt_gain, detail.fail_rate.map(u16::from)];
        if got != case.expected {
            eprintln!("case {i}: expected {:?}, got {got:?}", case.expected);
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0, "checked {} training frames", cases.len());
    println!("verified {} training frames", cases.len());
}
