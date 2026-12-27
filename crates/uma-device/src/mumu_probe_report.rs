//! Read-only DLL symbol & provenance inspection for MuMuPlayer 12 IPC libraries.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::Path;

use libloading::Library;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uma_core::{DeviceError, Frame, PixelFormat};

pub const REQUIRED_SYMBOLS: &[&str] = &[
    "nemu_connect",
    "nemu_disconnect",
    "nemu_get_display_id",
    "nemu_capture_display",
    "nemu_input_event_finger_touch_down",
    "nemu_input_event_finger_touch_up",
    "nemu_input_event_key_down",
    "nemu_input_event_key_up",
    "nemu_input_text",
];

pub const OPTIONAL_LEGACY_SYMBOLS: &[&str] = &[
    "nemu_input_event_touch_down",
    "nemu_input_event_touch_up",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolStatus {
    pub name: String,
    pub resolved: bool,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DllProbeReport {
    pub path: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub symbols: Vec<SymbolStatus>,
    pub all_required_ok: bool,
    pub total_resolved: usize,
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn probe_dll(path: &Path) -> Result<DllProbeReport, DeviceError> {
    let raw = fs::read(path)
        .map_err(|e| DeviceError::Io(format!("failed to read {}: {e}", path.display())))?;
    let size_bytes = raw.len() as u64;
    let sha256 = sha256_bytes(&raw);

    // SAFETY: Loading a vetted MuMu SDK DLL only to resolve exported symbol addresses.
    let lib = unsafe { Library::new(path) }
        .map_err(|e| DeviceError::Io(format!("LoadLibrary failed for {}: {e}", path.display())))?;

    let mut symbols = Vec::with_capacity(REQUIRED_SYMBOLS.len() + OPTIONAL_LEGACY_SYMBOLS.len());
    let mut all_required_ok = true;
    let mut total_resolved = 0usize;

    for &name in REQUIRED_SYMBOLS {
        // SAFETY: Only resolving symbol presence without invoking it.
        let ok = unsafe { lib.get::<*const ()>(name.as_bytes()) }.is_ok();
        if ok {
            total_resolved += 1;
        } else {
            all_required_ok = false;
        }
        symbols.push(SymbolStatus {
            name: name.to_string(),
            resolved: ok,
            required: true,
        });
    }

    for &name in OPTIONAL_LEGACY_SYMBOLS {
        // SAFETY: Only resolving symbol presence without invoking it.
        let ok = unsafe { lib.get::<*const ()>(name.as_bytes()) }.is_ok();
        if ok {
            total_resolved += 1;
        }
        symbols.push(SymbolStatus {
            name: name.to_string(),
            resolved: ok,
            required: false,
        });
    }

    Ok(DllProbeReport {
        path: path.display().to_string(),
        size_bytes,
        sha256,
        symbols,
        all_required_ok,
        total_resolved,
    })
}

pub fn save_frame_png(path: &Path, frame: &Frame) -> Result<(), DeviceError> {
    if frame.format != PixelFormat::Rgba8 {
        return Err(DeviceError::InvalidInput(
            "save_frame_png currently requires Rgba8 frame".into(),
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| DeviceError::Io(e.to_string()))?;
    }
    let file = File::create(path).map_err(|e| DeviceError::Io(e.to_string()))?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| DeviceError::Io(format!("png header error: {e}")))?;
    writer
        .write_image_data(&frame.bytes)
        .map_err(|e| DeviceError::Io(format!("png write error: {e}")))
}

pub fn load_frame_png(path: &Path) -> Result<Frame, DeviceError> {
    let file = File::open(path)
        .map_err(|e| DeviceError::Io(format!("open {}: {e}", path.display())))?;
    decode_frame_png(BufReader::new(file))
}

pub(crate) fn decode_frame_png(input: impl std::io::Read) -> Result<Frame, DeviceError> {
    let invalid = |e: png::DecodingError| DeviceError::InvalidInput(format!("invalid PNG: {e}"));
    let mut decoder = png::Decoder::new(input);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(invalid)?;
    // Bound the expanded screenshot allocation before trusting a compressed header.
    let pixels = u64::from(reader.info().width) * u64::from(reader.info().height);
    if pixels == 0 || pixels > 64 * 1024 * 1024 {
        return Err(DeviceError::InvalidInput("unsupported PNG dimensions".into()));
    }
    let mut raw = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut raw).map_err(invalid)?;
    reader.finish().map_err(invalid)?;
    raw.truncate(info.buffer_size());
    let slice = &raw[..];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => raw,
        png::ColorType::Rgb => slice
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => slice
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => slice
            .iter()
            .flat_map(|&g| [g, g, g, 255])
            .collect(),
        other => {
            return Err(DeviceError::InvalidInput(format!(
                "unsupported png color type {other:?}"
            )));
        }
    };
    Ok(Frame {
        frame_id: 1,
        width: info.width,
        height: info.height,
        format: PixelFormat::Rgba8,
        captured_at_ms: 0,
        bytes: rgba.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_save_and_load_roundtrip_rgba8_lossless() {
        let dir = std::env::temp_dir().join(format!("uma_png_rt_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("sample.png");
        let frame = Frame {
            frame_id: 7,
            width: 4,
            height: 2,
            format: PixelFormat::Rgba8,
            captured_at_ms: 0,
            bytes: (0u8..32).collect::<Vec<u8>>().into(),
        };
        save_frame_png(&path, &frame).unwrap();
        let decoded = load_frame_png(&path).unwrap();
        assert_eq!((decoded.width, decoded.height, decoded.format), (4, 2, PixelFormat::Rgba8));
        assert_eq!(decoded.bytes.as_ref(), frame.bytes.as_ref());
        let _ = fs::remove_dir_all(&dir);
    }
}
