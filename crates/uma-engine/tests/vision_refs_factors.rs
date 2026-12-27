//! Multi-resolution Factor Choice Carousel verification against live reference capture.

use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use uma_core::{AppConfig, Frame, SceneId, ViewportMapper};
use uma_device::load_frame_png;
use uma_engine::{DefaultFrameObserver, EngineService, RuntimeResourcePaths};

fn studio_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("Curren Studio root")
}

fn corpus_root() -> PathBuf {
    env::var_os("CURREN_PRIVATE_CORPUS_DIR").or_else(|| env::var_os("CURREN_DATA_DIR"))
        .map(PathBuf::from).filter(|p| p.is_dir()).expect("set CURREN_PRIVATE_CORPUS_DIR")
}

fn resize(frame: &Frame, dst_w: u32, dst_h: u32) -> Frame {
    let (ch, sw, sh) = (frame.channels(), frame.width as usize, frame.height as usize);
    let mut out = vec![0u8; dst_w as usize * dst_h as usize * ch];
    for dy in 0..dst_h {
        let sy = ((dy as f64 + 0.5) * sh as f64 / dst_h as f64 - 0.5).clamp(0.0, (sh - 1) as f64);
        let (y0, wy) = (sy.floor() as usize, sy.fract());
        let y1 = (y0 + 1).min(sh - 1);
        for dx in 0..dst_w {
            let sx = ((dx as f64 + 0.5) * sw as f64 / dst_w as f64 - 0.5).clamp(0.0, (sw - 1) as f64);
            let (x0, wx) = (sx.floor() as usize, sx.fract());
            let x1 = (x0 + 1).min(sw - 1);
            let dst = (dy as usize * dst_w as usize + dx as usize) * ch;
            for c in 0..ch {
                let p = |x, y| f64::from(frame.bytes[(y * sw + x) * ch + c]);
                let v = (p(x0, y0) * (1.0 - wx) + p(x1, y0) * wx) * (1.0 - wy)
                    + (p(x0, y1) * (1.0 - wx) + p(x1, y1) * wx) * wy;
                out[dst + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Frame { frame_id: frame.frame_id, width: dst_w, height: dst_h, format: frame.format, captured_at_ms: frame.captured_at_ms, bytes: Arc::from(out) }
}

fn ocr_engine(bases: &[PathBuf]) -> Arc<EngineService> {
    let find = |rels: &[&str]| bases.iter().flat_map(|b| rels.iter().map(move |r| b.join(r))).find(|p| p.exists());
    let ort_dll = env::var_os("CURREN_OCR_DLL").map(PathBuf::from)
        .or_else(|| find(&["sidecars/onnxruntime.dll", "onnxruntime.dll"])).expect("ORT DLL");
    let ocr_models = env::var_os("CURREN_OCR_MODELS").map(PathBuf::from)
        .or_else(|| find(&["ocr", "resources/ocr"])).expect("OCR models");
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    engine.attach_runtime_resources(RuntimeResourcePaths { ort_dll: Some(ort_dll), ocr_models: Some(ocr_models), });
    assert!(engine.snapshot().sidecars_ready.ocr_engine);
    engine
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn factor_choice_carousel_parses_dots_arrows_and_factors_multi_resolution() {
    let corpus = corpus_root();
    let bases = [studio_root(), corpus.clone()];
    let refs_dir = corpus.join("vision_refs");
    let full = ocr_engine(&bases);
    let public_refs = studio_root().join("resources/vision_refs");
    full.load_vision_references_from_dir(&public_refs).expect("load refs");
    let obs = DefaultFrameObserver::load_layouts_from_dir(&public_refs).expect("layouts").attach(&full);
    let ocr_only = ocr_engine(&bases);

    let native = load_frame_png(&refs_dir.join("factor_choice_carousel.png")).expect("carousel png");
    let down = resize(&native, 720, 1280);
    for (tag, frame) in [("2160x3840", &native), ("720x1280", &down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::FactorResult, "scene @ {tag}");
        let f = obs(frame, &mapper, true, SceneId::FactorResult).factor_screen.expect("factor_screen");
        assert_eq!((f.carousel_index, f.carousel_count), (Some(0), Some(4)), "dots @ {tag}: {f:?}");
        assert!(f.carousel_prev_tap.is_some() && f.carousel_next_tap.is_some() && f.confirm_tap.is_some(), "taps @ {tag}: {f:?}");
        assert_eq!((f.blue_stat, f.blue_stars, f.red_tag.as_deref(), f.red_stars, f.green_stars), (Some(3), 3, Some("medium"), 1, 2), "stars @ {tag}: {f:?}");
        assert_eq!(f.white_factors.len(), 6, "white factors @ {tag}: {:?}", f.white_factors);
    }
    let m_native = ViewportMapper::from_size(native.width, native.height).expect("mapper");
    assert_eq!(ocr_only.recognize_frame(&native, &m_native), SceneId::Unknown, "carousel leaked universal fallback");

    let home_native = load_frame_png(&refs_dir.join("career_complete_home.png")).expect("career_complete_home");
    let home_down = resize(&home_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &home_native), ("720x1280", &home_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceResult, "complete home @ {tag}");
        assert!(obs(frame, &mapper, true, SceneId::RaceResult).continue_button.is_some_and(|p| p.0 < (frame.width / 2) as i32), "left home tap @ {tag}");
    }
    for (file, scene, expect_cont) in [
        ("prep_deck.png", SceneId::PrepDeck, false),
        ("prep_confirm.png", SceneId::PrepConfirm, true),
    ] {
        let f = load_frame_png(&refs_dir.join(file)).expect(file);
        let m = ViewportMapper::from_size(f.width, f.height).expect("mapper");
        assert_eq!(full.recognize_frame(&f, &m), scene, "{file} scene");
        let c = obs(&f, &m, true, scene);
        assert_eq!(c.continue_button.is_some(), expect_cont, "{file} continue_button");
        assert!(!c.prep_ocr_boxes.is_empty(), "{file} prep boxes");
    }
}
