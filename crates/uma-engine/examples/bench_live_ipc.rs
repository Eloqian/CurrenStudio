//! Read-only live MuMu NX IPC latency benchmark and daily/standalone observer probe.
//! Never executes device taps or writes image files; configures ORT/OCR via env vars or flags.

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use uma_core::{AppConfig, Frame, InputLease, ViewportMapper};
use uma_device::{MuMuIpcSession, candidate_ipc_dlls, load_frame_png};
use uma_engine::{DefaultFrameObserver, EngineService, ObservedControls, SessionRunStatus, RuntimeResourcePaths};

const DEFAULT_MUMU_ROOT: &str = r"C:\Program Files\Netease\MuMuPlayer-12.0";

mod common;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn summarize(label: &str, samples: &[f64]) {
    if samples.is_empty() {
        println!("{label}: n=0");
        return;
    }
    let mut s = samples.to_vec();
    s.sort_by(f64::total_cmp);
    let pct = |p: f64| {
        let idx = ((p / 100.0) * (s.len().saturating_sub(1) as f64)).round() as usize;
        s[idx.min(s.len() - 1)]
    };
    let mean = s.iter().sum::<f64>() / s.len() as f64;
    println!(
        "{label}: n={} min={:.3} p50={:.3} p95={:.3} p99={:.3} max={:.3} mean={:.3} ms",
        s.len(),
        s[0],
        pct(50.0),
        pct(95.0),
        pct(99.0),
        s[s.len() - 1],
        mean
    );
}

fn print_obs(tag: &str, frame: &Frame, scene: uma_core::SceneId, c: &ObservedControls) {
    let d = c.daily.as_ref();
    let st = &c.standalone;
    println!(
        "PROBE {tag} ({}x{}) scene={scene:?} rp={:?} tkt={:?} paid={} done={} pri={} home={} choices={} dismiss={} | skip={} mem={} | hc_ok={} hc_adv={}",
        frame.width,
        frame.height,
        d.and_then(|x| x.rp_remaining),
        d.and_then(|x| x.tickets_remaining),
        d.is_some_and(|x| x.paid_retry_required),
        d.is_some_and(|x| x.task_completed),
        d.is_some_and(|x| x.primary_action.is_some()),
        d.is_some_and(|x| x.home_button.is_some()),
        c.daily_choices.as_ref().map_or(-1i32, |v| v.len() as i32),
        c.dismiss_notice.is_some() || d.is_some_and(|x| x.dismiss_modal.is_some()),
        st.skip_story.is_some(),
        st.members.len(),
        c.continue_button.is_some(),
        d.and_then(|x| x.task_entry.map(|(k, _)| format!("{k:?}")))
            .unwrap_or_else(|| "-".into()),
    );
}

fn build_engine(refs: &Path, attach_ocr: bool) -> Result<(Arc<EngineService>, uma_engine::FrameObserver), String> {
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    engine.set_input_lease(InputLease::HudReadOnly);
    if attach_ocr {
        let ort = env::var_os("CURREN_OCR_DLL")
            .or_else(|| env::var_os("CURREN_ORT_DLL"))
            .map(PathBuf::from)
            .ok_or("set CURREN_OCR_DLL or CURREN_ORT_DLL")?;
        let ocr = env::var_os("CURREN_OCR_MODELS")
            .map(PathBuf::from)
            .ok_or("set CURREN_OCR_MODELS")?;
        engine.attach_runtime_resources(RuntimeResourcePaths {
            ort_dll: Some(std::path::absolute(ort).map_err(|e| e.to_string())?),
            ocr_models: Some(ocr),
        });
        if !engine.snapshot().sidecars_ready.ocr_engine {
            return Err("OCR engine failed to initialize".into());
        }
    }
    let loaded = engine.load_vision_references_from_dir(refs)?;
    let observer = DefaultFrameObserver::load_layouts_from_dir(refs)?.attach(&engine);
    println!("engine ready: refs={loaded} ocr={attach_ocr}");
    Ok((engine, observer))
}

fn connect_vm(root: &Path, vm: i32) -> Result<MuMuIpcSession, String> {
    let dlls = candidate_ipc_dlls(root);
    let dll = dlls.first().ok_or("no MuMu IPC DLL found")?;
    MuMuIpcSession::connect(dll, root, vm, "", 0).map_err(|e| e.to_string())
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mut refs = PathBuf::from("resources/vision_refs");
    let mut mumu_root = PathBuf::from(DEFAULT_MUMU_ROOT);
    let mut vm = 2i32;
    let mut bench_n = 0usize;
    let mut warmup = 10usize;
    let mut probe_live = false;
    let mut probe_pngs: Vec<PathBuf> = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--refs" => refs = PathBuf::from(args.next().ok_or("missing --refs")?),
            "--mumu-root" => mumu_root = PathBuf::from(args.next().ok_or("missing --mumu-root")?),
            "--vm" => vm = args.next().ok_or("missing --vm")?.parse().map_err(|e| format!("{e}"))?,
            "--bench" => bench_n = args.next().ok_or("missing --bench")?.parse().map_err(|e| format!("{e}"))?,
            "--warmup" => warmup = args.next().ok_or("missing --warmup")?.parse().map_err(|e| format!("{e}"))?,
            "--probe-live" => probe_live = true,
            "--probe-png" => probe_pngs.push(PathBuf::from(args.next().ok_or("missing --probe-png")?)),
            other => return Err(format!("unknown flag {other}")),
        }
    }

    if !probe_pngs.is_empty() || probe_live {
        let (engine, observer) = build_engine(&refs, true)?;
        for (idx, p) in probe_pngs.iter().enumerate() {
            let mut frame = load_frame_png(p).map_err(|e| e.to_string())?;
            frame.frame_id = idx as u64 + 1;
            let mapper = ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes)?;
            let scene = engine.recognize_frame(&frame, &mapper);
            let c = observer(&frame, &mapper, true, scene);
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("?");
            print_obs(name, &frame, scene, &c);
        }
        if probe_live {
            let session = connect_vm(&mumu_root, vm)?;
            for _ in 0..2 {
                let _ = session.capture_rgba_top_down();
            }
            let sample = session.capture_rgba_top_down().map_err(|e| e.to_string())?;
            let mapper = ViewportMapper::detect_from_rgba(
                sample.frame.width,
                sample.frame.height,
                &sample.frame.bytes,
            )?;
            let scene = engine.recognize_frame(&sample.frame, &mapper);
            let c = observer(&sample.frame, &mapper, true, scene);
            print_obs(&format!("live_vm{vm}"), &sample.frame, scene, &c);
        }
    }

    if bench_n > 0 {
        let game_data = common::packaged_resources().join("game_data");
        let (engine, observer) = build_engine(&refs, false)?;
        engine.load_game_data(&game_data)?;
        let session = connect_vm(&mumu_root, vm)?;
        engine.set_frame_observer(Some(observer));
        engine.set_run_status(SessionRunStatus::Running);
        let mut cap_ms = Vec::with_capacity(bench_n);
        let mut map_ms = Vec::with_capacity(bench_n);
        let mut scene_ms = Vec::with_capacity(bench_n);
        let mut step_ms = Vec::with_capacity(bench_n);
        let mut e2e_ms = Vec::with_capacity(bench_n);
        let mut last_scene = uma_core::SceneId::Unknown;
        let mut dims = (0u32, 0u32);
        for i in 0..(warmup + bench_n) {
            let t0 = Instant::now();
            let mut sample = session.capture_rgba_top_down().map_err(|e| e.to_string())?;
            let t1 = Instant::now();
            sample.frame.frame_id = i as u64 + 1;
            let mapper = ViewportMapper::from_size(sample.frame.width, sample.frame.height)?;
            let t2 = Instant::now();
            last_scene = engine.recognize_frame(&sample.frame, &mapper);
            let t3 = Instant::now();
            engine.step_observed_frame(&sample.frame, &mapper, true, now_ms());
            let t4 = Instant::now();
            dims = (sample.frame.width, sample.frame.height);
            if i >= warmup {
                cap_ms.push(t1.duration_since(t0).as_secs_f64() * 1000.0);
                map_ms.push(t2.duration_since(t1).as_secs_f64() * 1000.0);
                scene_ms.push(t3.duration_since(t2).as_secs_f64() * 1000.0);
                step_ms.push(t4.duration_since(t3).as_secs_f64() * 1000.0);
                e2e_ms.push(t4.duration_since(t0).as_secs_f64() * 1000.0);
            }
        }
        println!("BENCH_NO_OCR vm={vm} {}x{} scene={last_scene:?} warmup={warmup}", dims.0, dims.1);
        summarize("capture_only", &cap_ms);
        summarize("viewport_map", &map_ms);
        summarize("scene_only", &scene_ms);
        summarize("step_decide_no_ocr", &step_ms);
        summarize("capture_to_decision_no_ocr", &e2e_ms);

        // Also sample steady-state (cached OCR) and cold (fresh OCR) over 20 frames when ORT env is set.
        if env::var_os("CURREN_OCR_DLL").is_some() || env::var_os("CURREN_ORT_DLL").is_some() {
            let (eng_ocr, obs_ocr) = build_engine(&refs, true)?;
            eng_ocr.load_game_data(&game_data)?;
            eng_ocr.set_frame_observer(Some(obs_ocr));
            eng_ocr.set_run_status(SessionRunStatus::Running);
            let mut ocr_cold = Vec::new();
            let mut ocr_step_total = Vec::new();
            for i in 0..20usize {
                let t0 = Instant::now();
                let mut sample = session.capture_rgba_top_down().map_err(|e| e.to_string())?;
                sample.frame.frame_id = 10_000 + i as u64;
                let mapper = ViewportMapper::from_size(sample.frame.width, sample.frame.height)?;
                let t1 = Instant::now();
                eng_ocr.step_observed_frame(&sample.frame, &mapper, true, now_ms());
                let t2 = Instant::now();
                if i >= 2 {
                    ocr_cold.push(t2.duration_since(t1).as_secs_f64() * 1000.0);
                    ocr_step_total.push(t2.duration_since(t0).as_secs_f64() * 1000.0);
                }
            }
            println!("BENCH_WITH_OCR vm={vm} {}x{} (n=18 after 2 warmup, full PP-OCRv4 cached-by-bytes)", dims.0, dims.1);
            summarize("step_decide_with_ocr", &ocr_cold);
            summarize("capture_to_decision_with_ocr", &ocr_step_total);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
