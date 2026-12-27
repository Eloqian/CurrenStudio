//! Live MuMu 12 screen capture, privacy-masked template creation, and calibration verifier.

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use uma_core::{AnchorZone, AppConfig, DevicePort, Frame, SceneId, ViewportMapper};
use uma_device::{MuMuIpcSession, candidate_ipc_dlls, load_frame_png, save_frame_png};
use uma_engine::{DefaultFrameObserver, EngineService, RuntimeResourcePaths};
use uma_vision::{AnchoredRegion, OcrEngine, SceneRecognizer};

mod runner;
mod skill;
mod trainee;
mod uaf;
#[path = "../common/mod.rs"]
mod common;

const DEFAULT_MUMU_ROOT: &str = r"C:\Program Files\Netease\MuMuPlayer-12.0";

fn first_existing_path(rels: &[&str]) -> Option<PathBuf> {
    let engine_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut bases = Vec::new();
    if let Ok(data_dir) = std::env::var("CURREN_DATA_DIR") {
        let trimmed = data_dir.trim();
        if !trimmed.is_empty() {
            bases.push(PathBuf::from(trimmed));
        }
    }
    bases.push(engine_dir.join("../.."));
    bases.push(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    for base in bases {
        for rel in rels {
            let p = base.join(rel);
            if p.exists() {
                return p.canonicalize().ok().or(Some(p));
            }
        }
    }
    None
}

fn default_ort_and_ocr(ort: Option<PathBuf>, ocr: Option<PathBuf>) -> Result<(PathBuf, PathBuf), String> {
    let ort_dll = ort
        .or_else(|| std::env::var_os("CURREN_OCR_DLL").map(PathBuf::from))
        .or_else(|| first_existing_path(&["sidecars/onnxruntime.dll", "onnxruntime.dll"]))
        .ok_or("ONNX Runtime DLL not found; pass --ort <path> or set CURREN_OCR_DLL / CURREN_DATA_DIR")?;
    let ocr_dir = ocr
        .or_else(|| std::env::var_os("CURREN_OCR_MODELS").map(PathBuf::from))
        .or_else(|| first_existing_path(&["ocr", "data/ocr", "resources/ocr"]))
        .ok_or("PP-OCRv4 model dir not found; pass --ocr <path> or set CURREN_OCR_MODELS / CURREN_DATA_DIR")?;
    Ok((std::path::absolute(ort_dll).map_err(|e| e.to_string())?, ocr_dir))
}

fn next_arg(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("missing value for {flag}"))
}

fn connect_vm(mumu_root: &Path, vm_idx: i32) -> Result<MuMuIpcSession, String> {
    let dlls = candidate_ipc_dlls(mumu_root);
    let dll = dlls
        .first()
        .ok_or_else(|| format!("no MuMu IPC DLL found under {}", mumu_root.display()))?;
    let device = AppConfig::default().device;
    MuMuIpcSession::connect(dll, mumu_root, vm_idx, &device.app_package, device.app_cloned_index)
        .map_err(|e| e.to_string())
}

fn parse_zone(raw: &str) -> Result<AnchorZone, String> {
    match raw {
        "scale" => Ok(AnchorZone::Scale),
        "top" => Ok(AnchorZone::Top),
        "bottom" => Ok(AnchorZone::Bottom),
        "center" => Ok(AnchorZone::Center),
        _ => Err(format!("invalid --zone {raw}; expected scale|top|bottom|center")),
    }
}

fn parse_corners(raw: &str) -> Result<[f64; 4], String> {
    let parts: Vec<f64> = raw
        .split(',')
        .map(|s| s.trim().parse::<f64>().map_err(|e| format!("bad corner {s}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let [l, t, r, b] = parts.as_slice() else {
        return Err("expected 4 comma-separated normalized numbers for --corners".into());
    };
    Ok([*l, *t, *r, *b])
}

fn parse_scene(raw: &str) -> Result<SceneId, String> {
    serde_json::from_str(&format!("\"{raw}\"")).map_err(|e| format!("invalid scene {raw}: {e}"))
}

fn cmd_capture(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let (mut vm, mut out, mut root) = (2i32, None, PathBuf::from(DEFAULT_MUMU_ROOT));
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vm" => vm = next_arg(args, "--vm")?.parse().map_err(|e| format!("{e}"))?,
            "--out" => out = Some(PathBuf::from(next_arg(args, "--out")?)),
            "--mumu-root" => root = PathBuf::from(next_arg(args, "--mumu-root")?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let out = out.ok_or("missing --out <png>")?;
    let session = connect_vm(&root, vm)?;
    for _ in 0..2 {
        session.capture_rgba_top_down().map_err(|e| e.to_string())?;
    }
    let sample = session.capture_rgba_top_down().map_err(|e| e.to_string())?;
    let mapper = ViewportMapper::detect_from_rgba(sample.frame.width, sample.frame.height, &sample.frame.bytes)?;
    save_frame_png(&out, &sample.frame).map_err(|e| e.to_string())?;
    println!("captured vm={vm} {}x{} mode={:?} stage={:?} -> {}", sample.frame.width, sample.frame.height, mapper.aspect_mode, mapper.stage, out.display());
    Ok(())
}

fn cmd_tap(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let (mut vm, mut x, mut y, mut root) = (2i32, None, None, PathBuf::from(DEFAULT_MUMU_ROOT));
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vm" => vm = next_arg(args, "--vm")?.parse().map_err(|e| format!("{e}"))?,
            "--x" => x = Some(next_arg(args, "--x")?.parse().map_err(|e| format!("{e}"))?),
            "--y" => y = Some(next_arg(args, "--y")?.parse().map_err(|e| format!("{e}"))?),
            "--mumu-root" => root = PathBuf::from(next_arg(args, "--mumu-root")?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let (px, py) = (x.ok_or("missing --x")?, y.ok_or("missing --y")?);
    let session = connect_vm(&root, vm)?;
    // The same session must own a fresh capture of the game surface.
    let frame = session.capture_rgba_top_down().map_err(|e| e.to_string())?.frame;
    let tap = uma_core::ActionIntent::Tap { x: px, y: py, reason: "calibration".into() };
    session.dispatch_frame_input(frame.frame_id, &tap, &Default::default())
        .map_err(|e| e.to_string())?;
    println!("tapped vm={vm} ({px}, {py})");
    Ok(())
}

fn cmd_mask_ref(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let (mut src, mut dst, mut corners_raw, mut zone_raw) = (None, None, None, "scale".to_string());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--in" => src = Some(PathBuf::from(next_arg(args, "--in")?)),
            "--out" => dst = Some(PathBuf::from(next_arg(args, "--out")?)),
            "--corners" => corners_raw = Some(next_arg(args, "--corners")?),
            "--zone" => zone_raw = next_arg(args, "--zone")?,
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let src = src.ok_or("missing --in <png>")?;
    let dst = dst.ok_or("missing --out <png>")?;
    let corners = parse_corners(&corners_raw.ok_or("missing --corners l,t,r,b")?)?;
    let zone = parse_zone(&zone_raw)?;

    let raw_frame = load_frame_png(&src).map_err(|e| e.to_string())?;
    let mapper = ViewportMapper::detect_from_rgba(raw_frame.width, raw_frame.height, &raw_frame.bytes)?;
    let region = AnchoredRegion { corners, zone };
    let rect = region.pixels(&mapper).ok_or("anchor region outside frame stage")?;

    let pad = 4u32;
    let keep_x0 = rect.x.saturating_sub(pad);
    let keep_y0 = rect.y.saturating_sub(pad);
    let keep_x1 = (rect.x + rect.width + pad).min(raw_frame.width);
    let keep_y1 = (rect.y + rect.height + pad).min(raw_frame.height);

    let mut masked_bytes = vec![0u8; raw_frame.bytes.len()];
    let stride = raw_frame.width as usize * 4;
    for y in keep_y0..keep_y1 {
        let row_off = y as usize * stride;
        let x0 = row_off + keep_x0 as usize * 4;
        let x1 = row_off + keep_x1 as usize * 4;
        masked_bytes[x0..x1].copy_from_slice(&raw_frame.bytes[x0..x1]);
    }
    let masked = Frame { bytes: masked_bytes.into(), ..raw_frame.clone() };
    save_frame_png(&dst, &masked).map_err(|e| e.to_string())?;

    let mut rec = SceneRecognizer::default();
    let masked_mapper = ViewportMapper::from_size(masked.width, masked.height)?;
    rec.add_reference(SceneId::Home, region, &masked, &masked_mapper)
        .map_err(str::to_string)?;
    if rec.recognize(&raw_frame, &mapper) != SceneId::Home {
        return Err("masked reference failed to match source frame".into());
    }
    println!("masked {} -> {} rect={rect:?} self_match=ok", src.display(), dst.display());
    Ok(())
}

fn cmd_verify(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let mut refs_dir = None;
    let mut cases: Vec<(SceneId, PathBuf)> = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--refs" => refs_dir = Some(PathBuf::from(next_arg(args, "--refs")?)),
            "--case" => {
                let spec = next_arg(args, "--case")?;
                let (s, p) = spec.split_once('=').ok_or("--case expects scene=png")?;
                cases.push((parse_scene(s)?, PathBuf::from(p)));
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let refs_dir = refs_dir.ok_or("missing --refs <dir>")?;
    let svc = EngineService::new(AppConfig::default());
    let loaded = svc.load_vision_references_from_dir(&refs_dir)?;
    println!("loaded {loaded} vision references from {}", refs_dir.display());
    if loaded == 0 || cases.is_empty() {
        return Err("no references or no --case supplied".into());
    }
    let mut failures = 0usize;
    for (expected, path) in &cases {
        let frame = load_frame_png(path).map_err(|e| e.to_string())?;
        let mapper = ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes)?;
        let got = svc.recognize_frame(&frame, &mapper);
        let status = if got == *expected { "PASS" } else { failures += 1; "FAIL" };
        println!("[{status}] expected={expected:?} got={got:?} file={}", path.display());
    }
    if failures > 0 {
        return Err(format!("{failures} calibration verification failure(s)"));
    }
    Ok(())
}

fn cmd_verify_live(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let (mut vm, mut refs_dir, mut root) = (2i32, None, PathBuf::from(DEFAULT_MUMU_ROOT));
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vm" => vm = next_arg(args, "--vm")?.parse().map_err(|e| format!("{e}"))?,
            "--refs" => refs_dir = Some(PathBuf::from(next_arg(args, "--refs")?)),
            "--mumu-root" => root = PathBuf::from(next_arg(args, "--mumu-root")?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let refs_dir = refs_dir.ok_or("missing --refs <dir>")?;
    let svc = EngineService::new(AppConfig::default());
    let loaded = svc.load_vision_references_from_dir(&refs_dir)?;
    let session = connect_vm(&root, vm)?;
    for i in 1..=3 {
        let sample = session.capture_rgba_top_down().map_err(|e| e.to_string())?;
        let mapper = ViewportMapper::detect_from_rgba(sample.frame.width, sample.frame.height, &sample.frame.bytes)?;
        let got = svc.recognize_frame(&sample.frame, &mapper);
        println!("live sample #{i} (refs={loaded}) -> {got:?}");
        if i < 3 {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    Ok(())
}

fn cmd_dump_ocr(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let (mut src, mut ort, mut ocr_dir, mut lines) = (None, None, None, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--in" => src = Some(PathBuf::from(next_arg(args, "--in")?)),
            "--ort" => ort = Some(PathBuf::from(next_arg(args, "--ort")?)),
            "--ocr" => ocr_dir = Some(PathBuf::from(next_arg(args, "--ocr")?)),
            // Read these corners as one line each, "x0,y0,x1,y1".
            "--line" => lines.push(next_arg(args, "--line")?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let src = src.ok_or("missing --in <png>")?;
    let (ort_dll, ocr_models) = default_ort_and_ocr(ort, ocr_dir)?;
    let mut engine = OcrEngine::load(&ort_dll, &ocr_models).map_err(|e| format!("load OCR: {e}"))?;
    let frame = load_frame_png(&src).map_err(|e| e.to_string())?;
    let mapper = ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes)?;
    for line in &lines {
        let at: Vec<f64> = line.split(',').map(|v| v.parse().map_err(|e| format!("{e}"))).collect::<Result<_, _>>()?;
        let corners = at.try_into().map_err(|_| "--line needs four numbers")?;
        let rect = AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(&mapper).ok_or("empty --line")?;
        let read = engine.recognize_roi(&frame, rect).map_err(|e| e.to_string())?;
        println!("  line {line}: {:?}", read.map(|b| (b.text, b.confidence)));
    }
    let mut boxes = engine.recognize(&frame).map_err(|e| format!("ocr recognize: {e}"))?;
    boxes.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
    let (fw, fh) = (f64::from(frame.width), f64::from(frame.height));
    println!("dump-ocr {} ({}x{}) boxes={}", src.display(), frame.width, frame.height, boxes.len());
    for b in boxes {
        let r = b.rect_px;
        println!(
            "  text={:?} conf={:.3} norm=[{:.4}, {:.4}, {:.4}, {:.4}]",
            b.text,
            b.confidence,
            f64::from(r.x) / fw,
            f64::from(r.y) / fh,
            f64::from(r.x + r.width) / fw,
            f64::from(r.y + r.height) / fh
        );
    }
    Ok(())
}

fn cmd_probe_frame(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let (mut refs_dir, mut ort, mut ocr_dir) = (None, None, None);
    let mut sources = Vec::new();
    let (mut uaf_json, mut skill_json) = (false, false);
    let cfg = AppConfig::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--refs" => refs_dir = Some(PathBuf::from(next_arg(args, "--refs")?)),
            "--in" => sources.push(PathBuf::from(next_arg(args, "--in")?)),
            "--uaf-json" => uaf_json = true,
            "--skill-json" => skill_json = true,
            "--ort" => ort = Some(PathBuf::from(next_arg(args, "--ort")?)),
            "--ocr" => ocr_dir = Some(PathBuf::from(next_arg(args, "--ocr")?)),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let refs_dir = refs_dir.ok_or("missing --refs <dir>")?;
    let src = sources.first().ok_or("missing --in <png>")?;
    if sources.len() > 1 && !uaf_json && !skill_json {
        return Err("multiple --in paths require --uaf-json or --skill-json".into());
    }
    let (ort_dll, ocr_models) = default_ort_and_ocr(ort, ocr_dir)?;

    let engine = Arc::new(EngineService::new(cfg));
    engine.load_game_data(&common::packaged_resources().join("game_data"))?;
    engine.attach_runtime_resources(RuntimeResourcePaths {
        ort_dll: Some(ort_dll),
        ocr_models: Some(ocr_models),
    });
    if !engine.snapshot().sidecars_ready.ocr_engine {
        return Err("failed to initialize PP-OCRv4 engine in probe-frame".into());
    }
    engine.load_vision_references_from_dir(&refs_dir)?;
    let obs = DefaultFrameObserver::load_layouts_from_dir(&refs_dir)?.attach(&engine);
    if uaf_json || skill_json {
        for (index, path) in sources.iter().enumerate() {
            let mut frame = load_frame_png(path).map_err(|e| format!("{}: {e}", path.display()))?;
            frame.frame_id = index as u64 + 1;
            let mapper = ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes)?;
            let start = std::time::Instant::now();
            let scene = engine.recognize_frame(&frame, &mapper);
            let recognized = start.elapsed().as_millis();
            let controls = obs(&frame, &mapper, true, scene);
            eprintln!("{index}: scene {recognized} ms, controls {} ms", start.elapsed().as_millis() - recognized);
            let line = if skill_json { skill::observation } else { uaf::observation };
            println!("{}", line(&frame, scene, &controls));
        }
        return Ok(());
    }
    let frame = load_frame_png(src).map_err(|e| e.to_string())?;
    let mapper = ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes)?;
    let scene = engine.recognize_frame(&frame, &mapper);
    let c = obs(&frame, &mapper, true, scene);
    let opts: Vec<_> = c.turn_options.iter().map(|o| (o.train, o.target)).collect();
    if scene == SceneId::FactorResult || scene == SceneId::FactorConfirm {
        println!("  factor={:?}\n  factor_modal={:?}", c.factor_screen, c.factor_modal);
    }
    println!("  conditions={:?} status={}", c.trainee_conditions, c.trainee_status.is_some());
    println!("  trainee={:?}\n  deck={:?}", c.observed_uma_id, c.deck_slots);
    println!("  alarm={:?} button={:?}", c.alarm, c.alarm_button);
    println!("  official_auto={:?}", c.parity.official_auto);
    if let Some(list) = &c.race_list {
        println!("  races={list:#?}");
    }
    for card in c.skill_shop.iter().flat_map(|s| &s.cards) {
        println!("  row={card:?}");
    }
    let shop_summary = c.skill_shop.as_ref().map(|s| (s.skill_pt, s.confirm_tap, s.reset_tap, s.back_tap));
    println!(
        "probe-frame {} ({}x{}) scene={scene:?}\n  hud_turn={:?}\n  skill_open={:?} rank={:?} caps={:?} illness={:?} entry={:?} dismiss={:?} cont={:?}\n  skill_shop={:?} turn_options={opts:?} selected={:?}\n  detail={:?}\n  uaf={:#?}",
        src.display(),
        frame.width,
        frame.height,
        c.hud_turn,
        c.skill_open,
        c.race.finish_rank,
        c.observed_caps,
        c.illness,
        c.training_entry,
        c.dismiss_notice,
        c.continue_button,
        shop_summary,
        c.selected_training,
        c.selected_tile_detail,
        c.uaf
    );
    Ok(())
}

/// The observer needs more stack than the main thread has in a debug build.
fn main() -> ExitCode {
    let run = std::thread::Builder::new().stack_size(8 * 1024 * 1024).spawn(run);
    run.expect("start calibration thread").join().unwrap_or(ExitCode::FAILURE)
}

fn run() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(cmd) = args.next() else {
        eprintln!("usage: vision_calibrate <capture|tap|mask-ref|verify|verify-live|dump-ocr|probe-frame|trainee-grid|live-accept|run-career> ...");
        return ExitCode::from(2);
    };
    let res = match cmd.as_str() {
        "capture" => cmd_capture(&mut args),
        "tap" => cmd_tap(&mut args),
        "mask-ref" => cmd_mask_ref(&mut args),
        "verify" => cmd_verify(&mut args),
        "verify-live" => cmd_verify_live(&mut args),
        "dump-ocr" => cmd_dump_ocr(&mut args),
        "probe-frame" => cmd_probe_frame(&mut args),
        "trainee-grid" => trainee::cmd_trainee_grid(&mut args),
        "live-accept" => runner::cmd_live_accept(&mut args),
        "run-career" => runner::cmd_run_career(&mut args),
        other => Err(format!("unknown subcommand {other}")),
    };
    if let Err(err) = res {
        eprintln!("error: {err}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
