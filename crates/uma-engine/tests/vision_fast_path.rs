//! Fast-path ROI-only parity, latency benchmark, Wit energy bar, post-sweep freeze, and nav cooldown tests.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use uma_core::{
    ActionIntent, AnchorZone, AppConfig, DeviceError, DeviceInfo, DevicePort, Frame, InputLease,
    PixelFormat, SceneId, ViewportMapper,
};
use uma_device::load_frame_png;
use uma_engine::{
    DefaultFrameObserver, EngineService, ObservedControls, SceneControlLayout, SessionRunStatus,
    RuntimeResourcePaths, flow::TurnOption,
};
use uma_vision::{AnchoredRegion, ObservedDeckSlot, ObservedTileDetail, VisionTurnObservation};

fn studio_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("Curren Studio root")
}

fn private_corpus_root() -> PathBuf {
    std::env::var_os("CURREN_PRIVATE_CORPUS_DIR")
        .or_else(|| std::env::var_os("CURREN_DATA_DIR"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .expect("set CURREN_PRIVATE_CORPUS_DIR (or CURREN_DATA_DIR)")
}

fn first_existing(bases: &[PathBuf], rels: &[&str]) -> Option<PathBuf> {
    bases.iter().flat_map(|b| rels.iter().map(move |r| b.join(r))).find(|p| p.exists())
}

#[derive(Default)]
struct RecordingDevice(Mutex<Vec<(i32, i32)>>);
impl RecordingDevice {
    fn taps(&self) -> Vec<(i32, i32)> { self.0.lock().unwrap().clone() }
}
impl DevicePort for RecordingDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo { backend: "rec".into(), instance_index: 2, display_id: 0, dll_path: None, dll_sha256: None }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> { Err(DeviceError::NotConnected) }
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> { self.0.lock().unwrap().push((x, y)); Ok(()) }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> { Ok(()) }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> { Ok(()) }
}

fn solid_frame(id: u64, seed: u8) -> Frame {
    let (w, h) = (720u32, 1280u32);
    let mut bytes = vec![0u8; (w * h * 4) as usize];
    for (i, px) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[..3].copy_from_slice(&[((i + usize::from(seed) * 41) % 251) as u8, ((i * 3 + usize::from(seed) * 73) % 241) as u8, ((i * 7 + usize::from(seed) * 97) % 233) as u8]);
        px[3] = 255;
    }
    Frame { frame_id: id, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: id * 50, bytes: Arc::from(bytes) }
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn recorded_training_frames_reproduce_full_tile_observations() {
    let corpus = private_corpus_root();
    let bases = [studio_root(), corpus.clone()];
    let refs_dir = first_existing(std::slice::from_ref(&corpus), &["vision_refs", "resources/vision_refs"]).unwrap_or(corpus);
    let ort_dll = std::env::var_os("CURREN_OCR_DLL").map(PathBuf::from)
        .or_else(|| first_existing(&bases, &["sidecars/onnxruntime.dll", "onnxruntime.dll"]))
        .expect("set CURREN_OCR_DLL or place sidecars/onnxruntime.dll under CURREN_PRIVATE_CORPUS_DIR");
    let ocr_models = std::env::var_os("CURREN_OCR_MODELS").map(PathBuf::from)
        .or_else(|| first_existing(&bases, &["ocr", "resources/ocr"]))
        .expect("set CURREN_OCR_MODELS or place ocr/ under CURREN_PRIVATE_CORPUS_DIR");

    let svc = Arc::new(EngineService::new(AppConfig::default()));
    svc.attach_runtime_resources(RuntimeResourcePaths { ort_dll: Some(ort_dll), ocr_models: Some(ocr_models) });
    let observer = DefaultFrameObserver::load_layouts_from_dir(&studio_root().join("resources/vision_refs")).unwrap().attach(&svc);
    let files = [
        "training.png", "training_akikawa.png", "training_bottle_orange_bg.png",
        "training_pool_cyan_bg.png", "training_power.png", "training_wit.png",
    ];
    let loaded: Vec<_> = files.iter().map(|&f| {
        let frame = load_frame_png(&refs_dir.join(f)).expect(f);
        let mapper = ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes).expect("mapper");
        (f, frame, mapper)
    }).collect();

    for (name, frame, mapper) in &loaded {
        let observation = observer(frame, mapper, true, SceneId::Training);
        let detail = observation.selected_tile_detail.as_ref().expect("selected tile");
        assert_eq!(observation.selected_training, Some(detail.slot as i32), "{name}");
        assert_eq!(observation.turn_options.len(), 5, "{name}");
    }
}

#[test]
fn high_vital_and_pulsing_wit_energy_preview_bar_decodes_cleanly() {
    let refs_dir = studio_root().join("resources/vision_refs");
    let layouts: HashMap<SceneId, SceneControlLayout> = serde_json::from_str(&std::fs::read_to_string(refs_dir.join("control_layouts.json")).unwrap()).unwrap();
    let bar = layouts[&SceneId::Training].selected_tile.as_ref().unwrap().energy_preview.as_ref().unwrap();
    let mapper = ViewportMapper::from_size(2160, 3840).unwrap();
    let rect = bar.region.pixels(&mapper).unwrap();

    let test_bar = |preview_rgb: [u8; 3], expect_lo: f32, expect_hi: f32| {
        let mut bytes = vec![0u8; 2160 * 3840 * 4];
        for y in rect.y..rect.y + rect.height {
            for x in rect.x..rect.x + rect.width {
                let frac = (x - rect.x) as f32 / rect.width as f32;
                let rgb = if frac < 0.83 { [250, 145, 30] } else if frac < 0.88 { preview_rgb } else { [117, 117, 117] };
                let off = (y as usize * 2160 + x as usize) * 4;
                bytes[off..off + 3].copy_from_slice(&rgb);
                bytes[off + 3] = 255;
            }
        }
        let f = Frame { frame_id: 1, width: 2160, height: 3840, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(bytes) };
        let got = bar.observe_delta_pct(&f, &mapper).expect("decoded");
        assert!((expect_lo..=expect_hi).contains(&got), "got={got} outside [{expect_lo}, {expect_hi}] for {preview_rgb:?}");
    };
    test_bar([159, 255, 220], 4.0, 6.2); // cyan-green Wit preview
    test_bar([108, 166, 142], 4.0, 6.2); // dim pulse V=0.65 Wit preview
    test_bar([238, 250, 245], 4.0, 6.2); // near-white pulse peak S=0.05
    test_bar([150, 88, 18], -100.0, 0.0); // consume branch not misclassified (if before track)
}

const DETAIL: (i32, i32) = (646, 773);
const CLOSE: (i32, i32) = (360, 1183);

/// The turn begins with the trainee's conditions. Ends with one more lobby frame.
fn read_conditions(frames: [Frame; 4], mapper: &ViewportMapper, svc: &EngineService, map: &Mutex<HashMap<SceneId, ObservedControls>>) {
    let mut pages = map.lock().unwrap();
    pages.get_mut(&SceneId::CultivationLobby).unwrap().uaf.lobby =
        Some(uma_vision::UafLobbyObservation { ability_button: Some(DETAIL), ..Default::default() });
    pages.insert(SceneId::SystemModal, ObservedControls {
        trainee_status: Some(uma_vision::aptitude_status::TraineeStatus { close_button: Some(CLOSE), ..Default::default() }),
        trainee_conditions: Some(uma_vision::trainee_conditions::ConditionPage {
            ids: vec![], at_top: true, at_bottom: true, drag: [(360, 1024), (360, 832)],
        }),
        ..Default::default()
    });
    drop(pages);
    for frame in frames {
        svc.step_observed_frame(&frame, mapper, true, frame.captured_at_ms);
    }
}

#[test]
fn post_sweep_freeze_and_nav_cooldown_prevent_double_taps_and_resets() {
    let svc = EngineService::new(AppConfig::default());
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let reg = AnchoredRegion { corners: [0.05, 0.05, 0.95, 0.95], zone: AnchorZone::Scale };
    for &(sc, seed) in &[(SceneId::PrepDeck, 0u8), (SceneId::CultivationLobby, 1), (SceneId::Training, 2), (SceneId::SystemModal, 3)] {
        svc.register_vision_reference(sc, reg, &solid_frame(1, seed), &mapper).unwrap();
    }
    let dev = Arc::new(RecordingDevice::default());
    let j = std::env::temp_dir().join(format!("uma-freeze-nav-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&j);
    svc.attach_device(dev.clone(), &j).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);

    let controls_slot: Arc<Mutex<HashMap<SceneId, ObservedControls>>> = Arc::new(Mutex::new(HashMap::new()));
    let cs = Arc::clone(&controls_slot);
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, sc| cs.lock().unwrap().get(&sc).cloned().unwrap_or_default())));

    // Use observed LB4 data. The installed CN record for 10004 omits its bond.
    let cards = [30137, 10002, 10003, 10008, 10005, 10006];
    let deck = std::array::from_fn(|i| ObservedDeckSlot { slot: i, card_id: Some(cards[i]), limit_break: Some(4), live_vector: None });
    controls_slot.lock().unwrap().insert(SceneId::PrepDeck, ObservedControls { deck_slots: Some(deck), observed_uma_id: Some(100101), ..Default::default() });
    svc.step_observed_frame(&solid_frame(1, 0), &mapper, true, 100);

    let turn_opts = (0..5).map(|i| TurnOption { train: i, target: (100 + i * 80, 1050), visual_score: None, consumes: None }).collect::<Vec<_>>();
    controls_slot.lock().unwrap().insert(SceneId::CultivationLobby, ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(1), five_status: [Some(120); 5], vital_pct: Some(90.0), mood: Some(3), skill_pt: Some(0), ..Default::default() }),
        observed_caps: Some([1400; 5]), illness: Some(false), training_entry: Some((220, 1020)), turn_options: turn_opts.clone(),
        ..Default::default()
    });
    // Two settled Lobby frames within 200ms (<900ms cooldown): MUST tap enter-training only ONCE!
    let at = |id, page| Frame { captured_at_ms: id * 100, ..solid_frame(id, page) };
    read_conditions([at(2, 1), at(3, 3), at(4, 3), at(5, 1)], &mapper, &svc, &controls_slot);
    svc.step_observed_frame(&solid_frame(6, 1), &mapper, true, 700);
    assert_eq!(dev.taps(), vec![DETAIL, CLOSE, (220, 1020)]);
    assert!(matches!(svc.snapshot().latest_flow_intent, Some(ActionIntent::Wait { reason, .. }) if reason == "await navigation transition"));

    for slot in 0..5usize {
        let mut td = ObservedTileDetail { slot, stat_gains: [Some(10), Some(0), Some(5), Some(0), Some(0)], skill_pt_gain: Some(4), fail_rate: Some(0), vital_delta_pct: Some(-15.0), facility_level: Some(1), ..Default::default() };
        if slot == 4 { td.vital_delta_pct = Some(5.0); }
        controls_slot.lock().unwrap().insert(SceneId::Training, ObservedControls {
            hud_turn: Some(VisionTurnObservation { turn: Some(1), ..Default::default() }),
            restriction: Some(uma_brain::TrainingRestriction::Unrestricted),
            selected_training: Some(slot as i32), selected_tile_detail: Some(td), turn_options: turn_opts.clone(),
            ..Default::default()
        });
        svc.step_observed_frame(&solid_frame(7 + slot as u64, 2), &mapper, true, 1000 + slot as u64 * 100);
    }
    let parity = svc.snapshot().vision_parity.expect("sweep status");
    assert_eq!((parity.swept_slots, parity.target_slots), (5, 5));
    svc.step_observed_frame(&solid_frame(20, 2), &mapper, true, 2500);
    let refreshed = svc.snapshot().vision_parity.expect("cached sweep status");
    assert_eq!(refreshed.swept_slots, parity.swept_slots);
    assert_eq!(refreshed.solver_tier, parity.solver_tier);
    let _ = std::fs::remove_file(j);
}
