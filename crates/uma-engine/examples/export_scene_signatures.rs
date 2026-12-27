//! Offline 0-ULP exporter: compiles a private `vision_refs.json` + PNG directory into
//! a standalone versioned `scene_signatures.json` bundle using `uma-vision`'s exact
//! `ViewportMapper::from_size` and `SceneSignature::from_frame` math, and optionally
//! verifies recognition parity across every PNG in the source directory.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use uma_core::{AnchorZone, Frame, PixelFormat, SceneId, ViewportMapper};
use uma_device::load_frame_png;
use uma_vision::{
    AnchoredRegion, RegionSignature, SCENE_SIG_FORMAT, SCENE_SIG_SCHEMA_VERSION, SCENE_SIG_SIDE,
    SceneRecognizer, SceneSignature, SceneSignatureBundle, SceneSignatureTemplate,
};

#[derive(Deserialize)]
struct RawRefSpec {
    scene: SceneId,
    corners: [f64; 4],
    zone: AnchorZone,
    #[serde(default)]
    extra_regions: Vec<AnchoredRegion>,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    png_file: Option<String>,
    #[serde(default)]
    rgba_file: Option<String>,
}

fn safe_relative(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("invalid relative asset path: {rel}"));
    }
    let root = dir.canonicalize().map_err(|e| format!("dir: {e}"))?;
    let asset = root
        .join(p)
        .canonicalize()
        .map_err(|e| format!("asset {rel}: {e}"))?;
    if !asset.starts_with(&root) {
        return Err(format!("asset escapes source dir: {rel}"));
    }
    Ok(asset)
}

fn load_spec_frame(
    dir: &Path,
    spec: &RawRefSpec,
    idx: usize,
    cache: &mut HashMap<String, (Frame, ViewportMapper)>,
) -> Result<(Frame, ViewportMapper), String> {
    match (spec.png_file.as_deref(), spec.rgba_file.as_deref()) {
        (Some(rel), None) => {
            if let Some(hit) = cache.get(rel) {
                return Ok(hit.clone());
            }
            let path = safe_relative(dir, rel)?;
            let mut frame = load_frame_png(&path).map_err(|e| format!("spec #{idx}: {e}"))?;
            frame.frame_id = idx as u64 + 1;
            let mapper = ViewportMapper::from_size(frame.width, frame.height)?;
            cache.insert(rel.to_owned(), (frame.clone(), mapper.clone()));
            Ok((frame, mapper))
        }
        (None, Some(rel)) => {
            let path = safe_relative(dir, rel)?;
            let bytes = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            let expected = (spec.width as usize)
                .checked_mul(spec.height as usize)
                .and_then(|px| px.checked_mul(4))
                .ok_or("dimensions overflow")?;
            if bytes.len() != expected {
                return Err(format!("spec #{idx} rgba len {} != {expected}", bytes.len()));
            }
            let frame = Frame {
                frame_id: idx as u64 + 1,
                width: spec.width,
                height: spec.height,
                format: PixelFormat::Rgba8,
                captured_at_ms: 0,
                bytes: std::sync::Arc::from(bytes),
            };
            let mapper = ViewportMapper::from_size(spec.width, spec.height)?;
            Ok((frame, mapper))
        }
        _ => Err(format!("spec #{idx} must specify exactly one of png_file or rgba_file")),
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut src_dir: Option<PathBuf> = None;
    let mut out_file: Option<PathBuf> = None;
    let mut verify = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--src" => src_dir = args.next().map(PathBuf::from),
            "--out" => out_file = args.next().map(PathBuf::from),
            "--verify" => verify = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    let src_dir = src_dir.ok_or("missing --src <dir>")?;
    let out_file = out_file.ok_or("missing --out <scene_signatures.json>")?;

    let manifest_raw = fs::read_to_string(src_dir.join("vision_refs.json"))
        .map_err(|e| format!("read vision_refs.json: {e}"))?;
    let specs: Vec<RawRefSpec> =
        serde_json::from_str(&manifest_raw).map_err(|e| format!("parse vision_refs.json: {e}"))?;

    let mut cache = HashMap::new();
    let mut raw_rec = SceneRecognizer::default();
    let mut templates = Vec::with_capacity(specs.len());
    let mut total_regions = 0usize;

    for (idx, spec) in specs.iter().enumerate() {
        let (frame, mapper) = load_spec_frame(&src_dir, spec, idx, &mut cache)?;
        let mut anchored = Vec::with_capacity(1 + spec.extra_regions.len());
        anchored.push(AnchoredRegion {
            corners: spec.corners,
            zone: spec.zone,
        });
        anchored.extend_from_slice(&spec.extra_regions);
        raw_rec
            .add_composite_reference(spec.scene, &anchored, &frame, &mapper)
            .map_err(|e| format!("spec #{idx} raw reference: {e}"))?;
        let mut regions = Vec::with_capacity(anchored.len());
        for region in anchored {
            let sig = SceneSignature::from_frame(&frame, &mapper, region)
                .ok_or_else(|| format!("spec #{idx} flat or invalid region"))?;
            regions.push(RegionSignature {
                region,
                hsv: sig.hsv,
                unit_luma: sig.unit_luma,
            });
            total_regions += 1;
        }
        templates.push(SceneSignatureTemplate {
            scene: spec.scene,
            regions,
        });
    }

    let bundle = SceneSignatureBundle {
        version: SCENE_SIG_SCHEMA_VERSION,
        side: SCENE_SIG_SIDE,
        format: SCENE_SIG_FORMAT.to_owned(),
        templates,
    };
    let encoded = serde_json::to_string(&bundle).map_err(|e| format!("serialize bundle: {e}"))?;
    if let Some(parent) = out_file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create output dir: {e}"))?;
    }
    fs::write(&out_file, &encoded).map_err(|e| format!("write {}: {e}", out_file.display()))?;
    println!(
        "Exported {} templates ({total_regions} regions, {} bytes) -> {}",
        bundle.templates.len(),
        encoded.len(),
        out_file.display()
    );

    if verify {
        let decoded: SceneSignatureBundle =
            serde_json::from_str(&encoded).map_err(|e| format!("re-parse bundle: {e}"))?;
        let mut compiled_rec = SceneRecognizer::default();
        compiled_rec
            .load_signature_bundle(&decoded)
            .map_err(|e| format!("load compiled bundle: {e}"))?;
        let mut pngs: Vec<PathBuf> = fs::read_dir(&src_dir)
            .map_err(|e| format!("read_dir: {e}"))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
            .collect();
        pngs.sort();
        let mut matched_count = 0usize;
        for png in &pngs {
            let name = png.file_name().unwrap().to_string_lossy().into_owned();
            let (frame, mapper) = if let Some(hit) = cache.get(&name) {
                hit.clone()
            } else {
                let f = load_frame_png(png).map_err(|e| format!("load {name}: {e}"))?;
                let m = ViewportMapper::from_size(f.width, f.height)?;
                (f, m)
            };
            let got_raw = raw_rec.recognize_with_template(&frame, &mapper);
            let got_compiled = compiled_rec.recognize_with_template(&frame, &mapper);
            if got_raw != got_compiled {
                return Err(format!(
                    "parity mismatch on {name}: raw={got_raw:?} compiled={got_compiled:?}"
                ));
            }
            if got_compiled.0 != SceneId::Unknown {
                matched_count += 1;
            }
        }
        println!(
            "0-ULP Rust parity OK: {}/{} PNGs identical ({matched_count} matched non-Unknown).",
            pngs.len(),
            pngs.len()
        );
    }
    Ok(())
}
