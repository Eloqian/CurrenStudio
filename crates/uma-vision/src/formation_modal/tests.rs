use super::{mk, ocr};
use crate::{CardSignatureIndex, OcrTextBox, card_matcher::cosine_similarity, formation_modal::{probe_confirmed_deck, probe_formation_modal}};
use uma_core::{Frame, PixelFormat, ViewportMapper};

fn labels(w: u32, h: u32) -> Vec<OcrTextBox> {
    vec![
        ocr("编成信息", [0.411, 0.040, 0.589, 0.062], w, h),
        ocr("养成优俊少女", [0.0444, 0.1711, 0.2097, 0.1914], w, h),
        ocr("协助卡", [0.0458, 0.5500, 0.1347, 0.5687], w, h),
        ocr("关闭", [0.450, 0.914, 0.550, 0.934], w, h),
    ]
}

#[test]
fn formation_requires_green_header_title_body_and_unique_white_close() {
    let (w, h) = (720, 1280);
    let title = ([0.02, 0.025, 0.98, 0.073], [140, 210, 32, 255]);
    let close = ([0.30, 0.89, 0.70, 0.96], [255; 4]);
    let boxes = labels(w, h);
    let probe = |paints: &[_], boxes: &[_]| {
        let (frame, mapper) = mk(w, h, paints);
        probe_formation_modal(&frame, &mapper, boxes, None)
    };
    let valid = [title, close];
    let hit = probe(&valid, &boxes).unwrap();
    assert!(hit.deck_slots.iter().all(|s| s.card_id.is_none() && s.limit_break.is_none()));
    assert!(probe(&[close], &boxes).is_none());
    assert!(probe(&[(title.0, [255, 92, 156, 255]), close], &boxes).is_none());
    assert!(probe(&[title], &boxes).is_none());
    for i in 0..boxes.len() {
        let mut miss = boxes.clone();
        miss[i].confidence = if i == 3 { 0.89 } else { 0.84 };
        assert!(probe(&valid, &miss).is_none());
        miss.remove(i);
        assert!(probe(&valid, &miss).is_none());
    }
    for extra in [boxes[3].clone(), ocr("连接中", [0.4, 0.5, 0.6, 0.6], w, h)] {
        let mut conflict = boxes.clone();
        conflict.push(extra);
        assert!(probe(&valid, &conflict).is_none());
    }
    let mut wrong = boxes;
    wrong[0].rect_px.y = h / 2;
    assert!(probe(&valid, &wrong).is_none());
}

// Keep private fixtures and the optional PNG decoder out of the production dependency graph.
fn read_png(width: u32) -> Frame {
    let height = width * 16 / 9;
    let raw = std::process::Command::new("python")
        .args(["-c", r#"
import os, sys
from PIL import Image
im = Image.open(os.environ["CURREN_FORMATION_PNG"])
assert im.size[0] * 16 == im.size[1] * 9
size = tuple(map(int, sys.argv[1:]))
sys.stdout.buffer.write(im.convert("RGBA").resize(size, Image.Resampling.LANCZOS).tobytes())
"#])
        .args([width.to_string(), height.to_string()])
        .output().unwrap();
    assert!(raw.status.success(), "{}", String::from_utf8_lossy(&raw.stderr));
    assert_eq!(raw.stdout.len(), (width * height * 4) as usize);
    Frame { frame_id: 1, width, height, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: raw.stdout.into() }
}

fn score(index: &CardSignatureIndex, vector: &[f32], id: u32) -> String {
    let best = index.entry_vectors(id).map(|v| cosine_similarity(vector, v)).reduce(f32::max).unwrap();
    let second = index.entries.iter().filter(|e| e.id != id)
        .map(|e| cosine_similarity(vector, &e.vector)).reduce(f32::max).unwrap();
    format!("{id} {best}/{:+}", best - second)
}

#[test]
#[ignore = "requires CURREN_FORMATION_PNG, CURREN_VISION_REFS and Python with Pillow"]
fn formation_modal_from_a_native_capture() {
    let refs = std::path::PathBuf::from(std::env::var_os("CURREN_VISION_REFS").unwrap());
    let load = |name| -> CardSignatureIndex {
        serde_json::from_slice(&std::fs::read(refs.join(name)).unwrap()).unwrap()
    };
    let supports = load("support_signatures.json");
    let trainees = load("trainee_signatures.json");
    let expected = [(30188, 1), (30110, 1), (30178, 4), (30179, 3), (30154, 3), (30183, 4)];
    // The game renders small icons differently at each size, so a native
    // capture is evidence that a reduced one is not. Never enlarge it.
    let png = std::fs::read(std::env::var_os("CURREN_FORMATION_PNG").unwrap()).unwrap();
    let native = u32::from_be_bytes(png[16..20].try_into().unwrap());
    for w in [2160, 1440, 1080, 720].into_iter().filter(|w| *w <= native) {
        let frame = read_png(w);
        let h = frame.height;
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let hit = probe_formation_modal(&frame, &mapper, &labels(w, h), Some(&supports)).unwrap();
        let (x, y) = hit.close_button;
        assert!((x as f64 / w as f64 - 0.500).abs() < 0.002);
        assert!((y as f64 / h as f64 - 0.924).abs() < 0.002);
        for (slot, (id, lb)) in hit.deck_slots.iter().zip(expected) {
            assert_eq!((slot.card_id, slot.limit_break), (Some(id), Some(lb)), "{w}p slot {}", slot.slot);
            println!("{w}p {} LB{lb}", score(&supports, slot.live_vector.as_ref().unwrap(), id));
        }
        let vector = hit.trainee_vector.unwrap();
        assert_eq!(trainees.match_vector(&vector, 0.65, 0.12).unwrap().0, 101601);
        println!("{w}p {} close=({x},{y})", score(&trainees, &vector, 101601));
    }
}

/// The same six cards on the last page before the start.
#[test]
#[ignore = "requires CURREN_FORMATION_PNG with a 720p confirm page, CURREN_VISION_REFS and Python with Pillow"]
fn confirmed_deck_from_a_native_capture() {
    let refs = std::path::PathBuf::from(std::env::var_os("CURREN_VISION_REFS").unwrap());
    let supports: CardSignatureIndex =
        serde_json::from_slice(&std::fs::read(refs.join("support_signatures.json")).unwrap()).unwrap();
    let frame = read_png(720);
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let heading = OcrTextBox {
        text: "协助卡".into(), confidence: 0.99, rect_px: uma_core::StageRect { x: 40, y: 752, width: 56, height: 24 },
    };
    let deck = probe_confirmed_deck(&frame, &mapper, &[heading], Some(&supports)).unwrap();
    let expected = [(30188, 1), (30110, 1), (30178, 4), (30179, 3), (30154, 3), (30183, 4)];
    assert_eq!(deck.map(|s| (s.card_id.unwrap(), s.limit_break.unwrap())), expected);
}
