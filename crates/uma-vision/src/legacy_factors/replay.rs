use super::*;
use std::{env, path::Path, path::PathBuf, process::Command};
use uma_core::PixelFormat;

// Decode private fixtures at native resolution without a production PNG dependency.
fn load_png(path: &Path) -> Frame {
    let output = Command::new("python")
        .args([
            "-c",
            r#"
import struct, sys
from PIL import Image
with Image.open(sys.argv[1]) as image:
    sys.stdout.buffer.write(struct.pack("<II", *image.size))
    sys.stdout.buffer.write(image.convert("RGBA").tobytes())
"#,
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "fixture decoding failed");
    let width = u32::from_le_bytes(output.stdout[0..4].try_into().unwrap());
    let height = u32::from_le_bytes(output.stdout[4..8].try_into().unwrap());
    let frame = Frame {
        frame_id: 1,
        captured_at_ms: 0,
        width,
        height,
        format: PixelFormat::Rgba8,
        bytes: output.stdout[8..].into(),
    };
    assert_eq!(frame.expected_byte_len(), Some(frame.bytes.len()));
    frame
}

#[test]
#[ignore = "requires private CURREN_FACTOR_REPLAY_DIR, local OCR under CURREN_DATA_DIR and Pillow"]
fn parent_summary_cross_checks_bubble_stars_with_the_uaf_caps() {
    let fixtures = PathBuf::from(env::var_os("CURREN_FACTOR_REPLAY_DIR").unwrap());
    let data = PathBuf::from(env::var_os("CURREN_DATA_DIR").unwrap());
    let mut ocr =
        OcrEngine::load(&data.join("sidecars/onnxruntime.dll"), &data.join("ocr")).unwrap();
    let mut sample = |name: &str| {
        let frame = load_png(&fixtures.join(name));
        let mapper =
            ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes).unwrap();
        let boxes = ocr.recognize(&frame).unwrap();
        let details = read(&frame, &mapper, &boxes, Some(&ocr));
        let answer = observe(&frame, &mapper, &boxes, Some(&ocr));
        (details, answer)
    };

    let (details, answer) = sample("frames/uaf26-parents.png");
    let current = details.expect("UAF parent summary");
    assert_eq!(current.caps, [1716, 1504, 1517, 1509, 1300].map(Some));
    assert_eq!(current.bubble_stars(), [3, 1, 4, 2, 0]);
    assert_eq!(answer, Some([3, 1, 4, 2, 0]));

    let (details, answer) = sample("frames/uaf26-parents-loading.png");
    assert!(details.is_none());
    assert_eq!(answer, None);

    let (details, answer) = sample("blue/legacy_summary.png");
    let old = details.expect("previous scenario's parent summary");
    assert_eq!(old.bubble_stars(), [2, 6, 9, 0, 0]);
    assert_eq!(answer, None);
}
