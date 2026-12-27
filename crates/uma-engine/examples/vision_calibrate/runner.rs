use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use uma_core::{ActionIntent, InputLease, SceneId};
use uma_device::save_frame_png;
use uma_engine::{
    DefaultFrameObserver, EnginePublicSnapshot, EngineService, SessionRunStatus, RuntimeResourcePaths,
    load_config_file,
};

use super::{common::packaged_resources, connect_vm, default_ort_and_ocr, next_arg};

pub(super) struct LiveRunner {
    pub(super) engine: Arc<EngineService>,
    pub(super) vm: i32,
    pub(super) mumu_root: PathBuf,
    pub(super) require_model: bool,
}

fn start_engine(
    refs_dir: &Path,
    cfg_path: &Path,
    require_model: bool,
    ort: Option<PathBuf>,
    ocr_dir: Option<PathBuf>,
) -> Result<LiveRunner, String> {
    let (ort_dll, ocr_models) = default_ort_and_ocr(ort, ocr_dir)?;
    let cfg = load_config_file(cfg_path)?;
    let vm = cfg.device.instance_index;
    let mumu_root = PathBuf::from(&cfg.device.mumu_root);
    let engine = Arc::new(EngineService::new(cfg));
    let resources = packaged_resources();
    engine.load_game_data(&resources.join("game_data"))?;
    engine.attach_runtime_resources(RuntimeResourcePaths {
        ort_dll: Some(ort_dll.clone()),
        ocr_models: Some(ocr_models),
    });
    if !engine.snapshot().sidecars_ready.ocr_engine {
        return Err("OCR engine failed to initialize".into());
    }
    engine.load_and_attach_skill_models(&resources.join("models"))?;
    let profile = engine.config_snapshot().scenario_extras.uaf_search();
    engine.attach_uaf_solver(Some(uma_engine::load_uaf_solver(
        &resources.join("models"), profile, Some(&ort_dll), uma_engine::UafOnnxProvider::Cpu,
    )));
    let loaded = engine.load_vision_references_from_dir(refs_dir)?;
    let observer = DefaultFrameObserver::load_layouts_from_dir(refs_dir)?;
    engine.set_frame_observer(Some(observer.attach(&engine)));
    engine.set_input_lease(InputLease::Auto);
    let cap = engine.connect_configured_capture(None)?;
    engine.set_run_status(SessionRunStatus::Running);
    let snap = engine.snapshot();
    println!(
        "attached source={:?} {:?} ({:?}x{:?}, vm={}) refs={loaded} ready={:?}",
        snap.active_source,
        cap.backend,
        cap.width,
        cap.height,
        cap.instance_index,
        snap.sidecars_ready,
    );
    Ok(LiveRunner {
        engine,
        vm,
        mumu_root,
        require_model,
    })
}

fn stop_runner(runner: &mut LiveRunner) {
    runner.engine.set_run_status(SessionRunStatus::paused("runner finished"));
    runner.engine.set_input_lease(InputLease::HudReadOnly);
    runner.engine.disconnect_capture();
    runner.engine.shutdown_workers();
}

fn has_uaf_model_advice(snap: &EnginePublicSnapshot) -> bool {
    snap.latest_ai_advice.as_ref().is_some_and(|advice| advice.source == uma_brain::DecisionSource::Model)
}

fn snap_trace(snap: &EnginePublicSnapshot) -> (String, u16, SceneId, bool) {
    let (src, run, scene, turn, rev, vital, mood, sp, stats) = snap.game.as_ref().map_or(
        (format!("{:?}", snap.active_source), "-".to_string(), SceneId::Unknown, 0, 0, 0, 0, 0, [0; 5]),
        |g| (format!("{:?}", g.source), g.identity.run_id.clone(), g.scene, g.turn, g.identity.commit_seq.0, g.vital, g.mood, g.skill_pt, g.five_status),
    );
    let parity = snap.vision_parity.as_ref().map_or_else(
        || "none".to_string(),
        |p| format!("{}:{}/{}:miss={:?}", p.solver_tier, p.swept_slots, p.target_slots, p.missing_fields),
    );
    let source = snap.latest_ai_advice.as_ref().map(|advice| advice.source);
    let trace = format!(
        "stable={} src={src} run={run} rev={rev} cap={:?} scene={scene:?} turn={turn} vital={vital} mood={mood} sp={sp} stats={stats:?} source={source:?} parity={parity} pend={} intent={:?}",
        snap.capture.last_frame_stable,
        snap.capture.last_scene,
        snap.active_consumable.is_some(),
        snap.latest_flow_intent
    );
    (trace, turn, snap.capture.last_scene, snap.game.as_ref().is_some_and(|g| g.fresh))
}

fn dump_block_frame(runner: &LiveRunner, path: Option<&Path>) {
    let Some(out) = path else { return };
    if let Ok(session) = connect_vm(&runner.mumu_root, runner.vm)
        && let Ok(sample) = session.capture_rgba_top_down()
        && save_frame_png(out, &sample.frame).is_ok()
    {
        println!("dumped block screenshot -> {}", out.display());
    }
}

struct RunnerOpts {
    refs_dir: PathBuf,
    cfg_path: PathBuf,
    require_model: bool,
    max_secs: u64,
    target_turn: u16,
    unknown_timeout: u64,
    dump_block: Option<PathBuf>,
    ort: Option<PathBuf>,
    ocr_dir: Option<PathBuf>,
}

fn parse_runner_opts(args: &mut impl Iterator<Item = String>, default_secs: u64) -> Result<RunnerOpts, String> {
    let (mut refs_dir, mut cfg_path, mut require_model) =
        (None, None, false);
    let (mut max_secs, mut target_turn) = (default_secs, 78u16);
    let (mut unknown_timeout, mut dump_block, mut ort, mut ocr_dir) = (25u64, None, None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--refs" => refs_dir = Some(PathBuf::from(next_arg(args, "--refs")?)),
            "--config" => cfg_path = Some(PathBuf::from(next_arg(args, "--config")?)),
            "--require-model" => require_model = true,
            "--max-secs" => max_secs = next_arg(args, "--max-secs")?.parse().map_err(|e| format!("{e}"))?,
            "--target-turn" => target_turn = next_arg(args, "--target-turn")?.parse().map_err(|e| format!("{e}"))?,
            "--unknown-timeout" => unknown_timeout = next_arg(args, "--unknown-timeout")?.parse().map_err(|e| format!("{e}"))?,
            "--dump-block" => dump_block = Some(PathBuf::from(next_arg(args, "--dump-block")?)),
            "--ort" => ort = Some(PathBuf::from(next_arg(args, "--ort")?)),
            "--ocr" => ocr_dir = Some(PathBuf::from(next_arg(args, "--ocr")?)),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(RunnerOpts {
        refs_dir: refs_dir.ok_or("missing --refs <dir>")?,
        cfg_path: cfg_path.ok_or("missing --config <json>")?,
        require_model,
        max_secs,
        target_turn,
        unknown_timeout,
        dump_block,
        ort,
        ocr_dir,
    })
}

pub(super) fn cmd_live_accept(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let opts = parse_runner_opts(args, 45)?;
    let mut runner = start_engine(&opts.refs_dir, &opts.cfg_path, opts.require_model, opts.ort, opts.ocr_dir)?;
    let (started, deadline) = (Instant::now(), Duration::from_secs(opts.max_secs));
    let (mut initial_turn, mut last_trace, mut passed, mut saw_model) = (None::<u16>, String::new(), None, false);
    while started.elapsed() < deadline {
        std::thread::sleep(Duration::from_millis(200));
        let snap = runner.engine.snapshot();
        saw_model |= has_uaf_model_advice(&snap);
        let (trace, turn, _, fresh) = snap_trace(&snap);
        if trace != last_trace {
            println!("[{:5.2}s] {trace}", started.elapsed().as_secs_f32());
            last_trace = trace;
        }
        if initial_turn.is_none() && turn > 0 && fresh { initial_turn = Some(turn); }
        if let Some(init) = initial_turn && turn > init && snap.active_consumable.is_none() {
            passed = Some((init, turn));
            break;
        }
    }
    stop_runner(&mut runner);
    match passed {
        Some((init, fin)) => {
            if runner.require_model && !saw_model {
                return Err(format!("turn advanced {init}->{fin} without any UAF model decision (last={last_trace})"));
            }
            println!("LIVE_ACCEPT_PASS initial_turn={init} final_turn={fin} model_advice={saw_model}");
            Ok(())
        }
        None => Err(format!("live-accept timed out after {}s (initial_turn={initial_turn:?}, last={last_trace})", opts.max_secs)),
    }
}

pub(super) fn cmd_run_career(args: &mut impl Iterator<Item = String>) -> Result<(), String> {
    let opts = parse_runner_opts(args, 300)?;
    let mut runner = start_engine(&opts.refs_dir, &opts.cfg_path, opts.require_model, opts.ort, opts.ocr_dir)?;
    let (started, deadline, unk_limit) = (Instant::now(), Duration::from_secs(opts.max_secs), Duration::from_secs(opts.unknown_timeout));
    let (mut last_trace, mut last_turn, mut last_cap, mut idle_since, mut outcome, mut saw_model) =
        (String::new(), 0u16, SceneId::Unknown, Instant::now(), None, false);
    while started.elapsed() < deadline {
        std::thread::sleep(Duration::from_millis(200));
        let snap = runner.engine.snapshot();
        saw_model |= has_uaf_model_advice(&snap);
        let (trace, turn, cap_scene, _) = snap_trace(&snap);
        if trace != last_trace {
            println!("[{:6.2}s] {trace}", started.elapsed().as_secs_f32());
            last_trace = trace;
        }
        if turn >= opts.target_turn { outcome = Some((true, format!("RUN_CAREER_REACHED turn={turn}"))); break; }
        let stop_reason = match (&snap.latest_flow_intent, &snap.run_status) {
            (Some(ActionIntent::Stop { reason }), _) => Some(reason.as_str()),
            (_, SessionRunStatus::Paused { reason, .. }) => Some(reason.as_str()),
            (_, SessionRunStatus::Complete) => Some("complete"),
            _ => None,
        };
        if let Some(reason) = stop_reason {
            let ok = reason == "complete" || reason == "batch complete";
            outcome = Some((ok, format!("RUN_CAREER_STOPPED turn={turn} scene={cap_scene:?} reason={reason}")));
            break;
        }
        let acting = matches!(snap.latest_flow_intent, Some(ActionIntent::Tap { .. } | ActionIntent::ConsumableTap { .. } | ActionIntent::Swipe { .. }));
        if turn != last_turn { last_turn = turn; idle_since = Instant::now(); }
        if cap_scene != last_cap && cap_scene != SceneId::Unknown { last_cap = cap_scene; idle_since = Instant::now(); }
        if acting { idle_since = Instant::now(); }
        if idle_since.elapsed() >= unk_limit {
            outcome = Some((false, format!("RUN_CAREER_STALLED turn={turn} scene={cap_scene:?} elapsed={:.1}s", idle_since.elapsed().as_secs_f32())));
            break;
        }
    }
    let final_turn = runner.engine.snapshot().game.map_or(0, |g| g.turn);
    stop_runner(&mut runner);
    let (ok, msg) = outcome.unwrap_or((true, format!("RUN_CAREER_TIME_LIMIT turn={final_turn}")));
    if !msg.starts_with("RUN_CAREER_REACHED") { dump_block_frame(&runner, opts.dump_block.as_deref()); }
    println!("{msg} model_advice={saw_model}");
    if !ok {
        return Err(msg);
    }
    if runner.require_model && !saw_model {
        return Err(format!("run-career completed without any UAF model decision ({msg})"));
    }
    Ok(())
}
