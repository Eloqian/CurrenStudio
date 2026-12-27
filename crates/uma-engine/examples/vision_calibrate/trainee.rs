//! Reads the trainee list of recorded pages: one line per picture, without a device or OCR.
use std::path::PathBuf;

use uma_core::ViewportMapper;
use uma_device::load_frame_png;
use uma_vision::{CardSignatureIndex, card_matcher::scan_trainee_grid};

pub(super) fn cmd_trainee_grid(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let index = PathBuf::from(super::next_arg(args, "<trainee_signatures.json>")?);
    let raw = std::fs::read(&index).map_err(|e| format!("{}: {e}", index.display()))?;
    let index: CardSignatureIndex = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    for path in args {
        let frame = load_frame_png(path.as_ref()).map_err(|e| format!("{path}: {e}"))?;
        let mapper = ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes)?;
        let start = std::time::Instant::now();
        let grid = scan_trainee_grid(&frame, &mapper, &index);
        println!("{path}\t{}\t{}\t{} ms", grid.top, grid.page_signature, start.elapsed().as_millis());
    }
    Ok(())
}
