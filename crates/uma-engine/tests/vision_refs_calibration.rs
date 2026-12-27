//! Multi-resolution scene confusion-matrix & real PP-OCRv4 button-probe tests for `vision_refs`.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use uma_core::{AppConfig, Frame, SceneId, ViewportMapper};
use uma_device::load_frame_png;
use uma_engine::{DefaultFrameObserver, EngineService, RuntimeResourcePaths};
use uma_vision::{ButtonSpec, OcrEngine, OcrTextBox, observe_deck_grid, probe_button};

#[derive(Deserialize)]
struct VisionRefManifestEntry<S> {
    scene: S,
    png_file: String,
}

fn uma_studio_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize Curren Studio root")
}

fn corpus_root() -> PathBuf {
    env::var_os("CURREN_PRIVATE_CORPUS_DIR")
        .or_else(|| env::var_os("CURREN_DATA_DIR"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .expect("set CURREN_PRIVATE_CORPUS_DIR")
}

fn first_existing(bases: &[PathBuf], rels: &[&str]) -> Option<PathBuf> {
    for base in bases {
        for rel in rels {
            let cand = base.join(rel);
            if cand.exists() {
                return cand.canonicalize().ok().or(Some(cand));
            }
        }
    }
    None
}

fn bilinear_resize(frame: &Frame, dst_w: u32, dst_h: u32) -> Frame {
    let ch = frame.channels();
    let src_w = frame.width as usize;
    let src_h = frame.height as usize;
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * ch];

    for dy in 0..dst_h {
        let sy = ((dy as f64 + 0.5) * src_h as f64 / dst_h as f64 - 0.5)
            .clamp(0.0, (src_h - 1) as f64);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = sy - y0 as f64;

        for dx in 0..dst_w {
            let sx = ((dx as f64 + 0.5) * src_w as f64 / dst_w as f64 - 0.5)
                .clamp(0.0, (src_w - 1) as f64);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = sx - x0 as f64;

            let dst_off = ((dy as usize) * (dst_w as usize) + dx as usize) * ch;
            for c in 0..ch {
                let p00 = f64::from(frame.bytes[(y0 * src_w + x0) * ch + c]);
                let p10 = f64::from(frame.bytes[(y0 * src_w + x1) * ch + c]);
                let p01 = f64::from(frame.bytes[(y1 * src_w + x0) * ch + c]);
                let p11 = f64::from(frame.bytes[(y1 * src_w + x1) * ch + c]);
                let top = p00 * (1.0 - wx) + p10 * wx;
                let bot = p01 * (1.0 - wx) + p11 * wx;
                out[dst_off + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Frame {
        frame_id: frame.frame_id,
        width: dst_w,
        height: dst_h,
        format: frame.format,
        captured_at_ms: frame.captured_at_ms,
        bytes: Arc::from(out),
    }
}

fn load_manifest_entries(refs_dir: &Path) -> Vec<VisionRefManifestEntry<SceneId>> {
    let raw = fs::read_to_string(refs_dir.join("vision_refs.json"))
        .expect("read vision_refs/vision_refs.json");
    let entries: Vec<VisionRefManifestEntry<String>> =
        serde_json::from_str(&raw).expect("parse vision_refs.json");
    entries.into_iter().filter_map(|entry| {
        match SceneId::deserialize(serde_json::Value::String(entry.scene.clone())) {
            Ok(scene) => Some(VisionRefManifestEntry { scene, png_file: entry.png_file }),
            Err(_) => {
                eprintln!("Skipping unsupported corpus scene '{}' ({})", entry.scene, entry.png_file);
                None
            }
        }
    }).collect()
}

fn assert_button_probe(
    scene: SceneId,
    role: &str,
    res_tag: &str,
    frame: &Frame,
    mapper: &ViewportMapper,
    spec: &ButtonSpec,
    boxes: &[OcrTextBox],
) {
    let bounds = spec.region.pixels(mapper);
    let nearby: Vec<_> = boxes
        .iter()
        .filter(|b| {
            bounds.is_some_and(|r| {
                let cx = b.rect_px.x + b.rect_px.width / 2;
                let cy = b.rect_px.y + b.rect_px.height / 2;
                cx >= r.x.saturating_sub(40)
                    && cx <= r.x + r.width + 40
                    && cy >= r.y.saturating_sub(40)
                    && cy <= r.y + r.height + 40
            })
        })
        .map(|b| format!("{:?}({:.3}@{:?})", b.text, b.confidence, b.rect_px))
        .collect();

    let hit = probe_button(frame, mapper, spec, boxes, 0.9);
    assert!(
        hit.is_some(),
        "{scene:?}.{role}@{res_tag} probe_button returned None (bounds={bounds:?}, expected={:?}, nearby_ocr={nearby:?})",
        spec.expected_label
    );
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn vision_refs_confusion_matrix_multi_resolution() {
    let refs_dir = corpus_root().join("vision_refs");
    let entries = load_manifest_entries(&refs_dir);
    assert!(entries.len() >= 24, "expected >= 24 calibrated references, got {}", entries.len());

    let service = EngineService::new(AppConfig::default());
    let loaded = service.load_vision_references_from_dir(&uma_studio_root().join("resources/vision_refs")).expect("load vision references");
    assert!(loaded >= entries.len(), "expected >= {} compiled references, got {loaded}", entries.len());

    // Legacy single-patch masked PNGs retired in Wave 3B (home/club_hall need composite static chrome; limited_shop was ShopMenu).
    let retired = ["home.png", "club_hall.png", "limited_shop.png"];
    for entry in &entries {
        if retired.contains(&entry.png_file.as_str()) {
            continue;
        }
        let native = load_frame_png(&refs_dir.join(&entry.png_file))
            .unwrap_or_else(|e| panic!("load {}: {e}", entry.png_file));
        let mapper_native =
            ViewportMapper::from_size(native.width, native.height).expect("native mapper");
        let got_native = service.recognize_frame(&native, &mapper_native);
        assert_eq!(
            got_native, entry.scene,
            "native recognition mismatch for {}",
            entry.png_file
        );

        let downscaled = bilinear_resize(&native, 720, 1280);
        let mapper_720 = ViewportMapper::from_size(720, 1280).expect("720p mapper");
        let got_720 = service.recognize_frame(&downscaled, &mapper_720);
        assert_eq!(
            got_720, entry.scene,
            "720x1280 recognition mismatch for {}",
            entry.png_file
        );
    }
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn control_layouts_button_probes_with_real_ocr() {
    let studio_root = uma_studio_root();
    let corpus = corpus_root();
    let bases = [studio_root.clone(), corpus.clone()];
    let refs_dir = corpus.join("vision_refs");
    let observer = DefaultFrameObserver::load_layouts_from_dir(&studio_root.join("resources/vision_refs")).expect("load control_layouts.json");
    assert!(!observer.layouts.is_empty(), "control_layouts.json must define calibrated scene controls");

    let ort_dll = env::var_os("CURREN_OCR_DLL").map(PathBuf::from)
        .or_else(|| first_existing(&bases, &["sidecars/onnxruntime.dll", "onnxruntime.dll"]))
        .expect("ONNX Runtime DLL required");
    let ocr_models = env::var_os("CURREN_OCR_MODELS").map(PathBuf::from)
        .or_else(|| first_existing(&bases, &["ocr", "resources/ocr"]))
        .expect("PP-OCRv4 model directory required");

    let mut ocr = OcrEngine::load(&ort_dll, &ocr_models).expect("load PP-OCRv4 OcrEngine");

    let entries = load_manifest_entries(&refs_dir);
    let mut scene_to_png: HashMap<SceneId, String> = HashMap::new();
    for entry in entries {
        scene_to_png.entry(entry.scene).or_insert(entry.png_file);
    }
    if refs_dir.join("home_live_full.png").is_file() {
        scene_to_png.insert(SceneId::Home, "home_live_full.png".into());
    }

    let mut scenes: Vec<SceneId> = observer.layouts.keys().copied().collect();
    scenes.sort_by_key(|s| format!("{s:?}"));

    for scene in scenes {
        let layout = &observer.layouts[&scene];
        let Some(png_file) = scene_to_png.get(&scene) else {
            continue;
        };
        let native = load_frame_png(&refs_dir.join(png_file))
            .unwrap_or_else(|e| panic!("load {png_file}: {e}"));
        let downscaled = bilinear_resize(&native, 720, 1280);

        for (res_tag, frame) in [("2160x3840", &native), ("720x1280", &downscaled)] {
            let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            let boxes = ocr
                .recognize(frame)
                .unwrap_or_else(|e| panic!("ocr.recognize({scene:?}@{res_tag}): {e}"));
            if let Some(ref spec) = layout.advance {
                if (scene == SceneId::PrepDeck && png_file == "prep_deck.png")
                    || (scene == SceneId::TitleStart && png_file == "title_start.png")
                {
                    assert!(
                        probe_button(frame, &mapper, spec, &boxes, 0.9).is_none(),
                        "{scene:?}.advance@{res_tag} should return None on disabled/masked fixture {png_file}"
                    );
                } else {
                    assert_button_probe(scene, "advance", res_tag, frame, &mapper, spec, &boxes);
                }
            }
            if let Some(ref spec) = layout.dismiss {
                assert_button_probe(scene, "dismiss", res_tag, frame, &mapper, spec, &boxes);
            }
        }
    }
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn prep_deck_deck_grid_identifies_five_filled_and_rejects_empty_friend() {
    let refs_dir = corpus_root().join("vision_refs");
    let observer = DefaultFrameObserver::load_layouts_from_dir(&uma_studio_root().join("resources/vision_refs")).expect("load vision_refs layouts");
    let index = observer
        .support_index
        .as_ref()
        .expect("support_signatures.json must load cleanly");
    let catalog = fs::read(uma_studio_root().join("resources/game_data/cards.json")).unwrap();
    let catalog: serde_json::Value = serde_json::from_slice(&catalog).unwrap();
    let cards: std::collections::BTreeSet<_> = catalog["entries"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_u64().unwrap() as u32).collect();
    let signatures: std::collections::BTreeSet<_> = index.entries.iter().map(|entry| entry.id).collect();
    assert_eq!(cards, signatures);

    let grid = observer
        .layouts
        .get(&SceneId::PrepDeck)
        .and_then(|l| l.deck_grid.as_ref())
        .expect("prep_deck.deck_grid must be calibrated");

    let native = load_frame_png(&refs_dir.join("prep_deck.png")).expect("load prep_deck.png");
    let downscaled = bilinear_resize(&native, 720, 1280);
    let expected = [
        (Some(30105u32), Some(4u8)),
        (Some(30160u32), Some(2u8)),
        (Some(30161u32), Some(4u8)),
        (Some(20015u32), Some(4u8)),
        (Some(30130u32), Some(4u8)),
        (None, None),
    ];

    for (tag, frame) in [("2160x3840", &native), ("720x1280", &downscaled)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let observed = observe_deck_grid(frame, &mapper, grid, Some(index));
        for (slot, (exp_id, exp_lb)) in expected.iter().enumerate() {
            assert_eq!(
                (observed[slot].card_id, observed[slot].limit_break),
                (*exp_id, *exp_lb),
                "prep_deck slot {slot} mismatch at {tag}"
            );
        }
    }
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn cultivation_lobby_and_training_full_observer_multi_resolution() {
    let studio_root = uma_studio_root();
    let corpus = corpus_root();
    let bases = [studio_root.clone(), corpus.clone()];
    let refs_dir = corpus.join("vision_refs");
    let pub_refs = studio_root.join("resources/vision_refs");
    let ort_dll = env::var_os("CURREN_OCR_DLL").map(PathBuf::from)
        .or_else(|| first_existing(&bases, &["sidecars/onnxruntime.dll", "onnxruntime.dll"]))
        .expect("ONNX Runtime DLL present");
    let ocr_models = env::var_os("CURREN_OCR_MODELS").map(PathBuf::from)
        .or_else(|| first_existing(&bases, &["ocr", "resources/ocr"]))
        .expect("PP-OCRv4 models present");

    // These captures have five training buttons and the knowledge table.
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    engine.attach_runtime_resources(RuntimeResourcePaths { ort_dll: Some(ort_dll), ocr_models: Some(ocr_models) });
    assert!(engine.snapshot().sidecars_ready.ocr_engine);
    engine.load_vision_references_from_dir(&pub_refs).expect("load vision references");
    let obs = DefaultFrameObserver::load_layouts_from_dir(&pub_refs).expect("load control_layouts.json").attach(&engine);

    let lobby_native = load_frame_png(&refs_dir.join("cultivation_lobby.png")).expect("lobby");
    let lobby_720 = bilinear_resize(&lobby_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &lobby_native), ("720x1280", &lobby_720)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let scene = engine.recognize_frame(frame, &mapper);
        assert_eq!(scene, SceneId::CultivationLobby, "lobby scene @ {tag}");
        let c = obs(frame, &mapper, true, scene);
        let hud = c.hud_turn.as_ref().expect("lobby hud_turn");
        assert_eq!(hud.turn, Some(1), "lobby turn @ {tag}");
        assert!(hud.vital_pct.is_some_and(|v| (v - 100.0).abs() <= 1.0), "lobby vital @ {tag}: {:?}", hud.vital_pct);
        assert_eq!(hud.mood, Some(3), "lobby mood @ {tag}");
        assert_eq!(hud.skill_pt, Some(120), "lobby sp @ {tag}");
        assert_eq!(hud.five_status, [Some(110), Some(90), Some(240), Some(108), Some(124)], "lobby stats @ {tag}");
        assert_eq!(c.observed_caps, Some([1500, 1420, 1532, 1318, 1300]), "lobby caps @ {tag}");
        assert_eq!(c.illness, Some(false), "lobby illness @ {tag}");
        assert!(!c.goal_race, "lobby goal_race @ {tag}");
        assert!(c.training_entry.is_some(), "lobby training_entry @ {tag}");
        let trains: Vec<_> = c.turn_options.iter().map(|o| o.train).collect();
        assert!(trains.contains(&6) && trains.contains(&8) && !trains.contains(&9), "lobby turn_options @ {tag}: {trains:?}");
    }

    let train_native = load_frame_png(&refs_dir.join("training.png")).expect("training");
    let train_720 = bilinear_resize(&train_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &train_native), ("720x1280", &train_720)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let scene = engine.recognize_frame(frame, &mapper);
        assert_eq!(scene, SceneId::Training, "training scene @ {tag}");
        let c = obs(frame, &mapper, true, scene);
        let hud = c.hud_turn.as_ref().expect("training hud_turn");
        assert_eq!(hud.turn, Some(1), "training turn @ {tag}");
        assert_eq!(hud.mood, Some(3), "training mood @ {tag}");
        assert_eq!(hud.skill_pt, Some(120), "training sp @ {tag}");
        assert_eq!(hud.five_status, [Some(110), Some(90), Some(240), Some(108), Some(124)], "training stats @ {tag}");
        assert_eq!(c.observed_caps, Some([1500, 1420, 1532, 1318, 1300]), "training caps @ {tag}");
        assert!(c.dismiss_notice.is_some(), "training dismiss @ {tag}");
        assert_eq!(c.selected_training, Some(0), "training selected @ {tag}");
        let trains: Vec<_> = c.turn_options.iter().map(|o| o.train).collect();
        for s in 0..=4 {
            assert!(trains.contains(&s), "training missing slot {s} @ {tag}: {trains:?}");
        }
        let d = c.selected_tile_detail.as_ref().expect("training detail");
        assert_eq!(d.slot, 0, "detail slot @ {tag}");
        assert_eq!(d.stat_gains, [Some(11), Some(0), Some(3), Some(0), Some(0)], "detail gains @ {tag}");
        assert_eq!(d.skill_pt_gain, Some(5), "detail sp @ {tag}");
        assert_eq!(d.fail_rate, Some(0), "detail fail @ {tag}");
        assert_eq!(d.facility_level, Some(1), "detail lv @ {tag}");
        assert!(d.vital_delta_pct.is_some_and(|v| (v - (-16.3)).abs() <= 1.0), "detail delta @ {tag}: {:?}", d.vital_delta_pct);
        assert!(d.partners.is_empty(), "detail partners @ {tag}: {:?}", d.partners);
    }

    let dir = studio_root.join("resources/game_data");
    let tables = uma_vision::read_catalog_members(&dir, &uma_brain::game_data::TABLES).unwrap();
    let catalog = uma_brain::game_data::GameData::decode(&tables).unwrap().catalog;
    let event_native = load_frame_png(&refs_dir.join("event_choice.png")).expect("event_choice");
    let event_720 = bilinear_resize(&event_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &event_native), ("720x1280", &event_720)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let scene = engine.recognize_frame(frame, &mapper);
        assert_eq!(scene, SceneId::EventChoice, "event_choice scene @ {tag}");
        let c = obs(frame, &mapper, true, scene);
        let hud = c.hud_turn.as_ref().expect("event_choice hud_turn");
        assert_eq!(hud.turn, Some(2), "event_choice turn @ {tag}");
        assert_eq!(hud.mood, Some(3), "event_choice mood @ {tag}");
        assert!(
            hud.vital_pct.is_some_and(|v| (75.0..=90.0).contains(&v)),
            "event_choice vital @ {tag}: {:?}",
            hud.vital_pct
        );
        assert_eq!(
            c.event_title_ocr.as_deref(),
            Some("湿了也没关系"),
            "event_choice title @ {tag}"
        );
        let ids: Vec<_> = c.choice_buttons.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![0, 1], "event_choice buttons @ {tag}");
        let decision = uma_brain::EventAdvisor::advise(
            &catalog,
            &uma_brain::EventQuery {
                event_id: None,
                title_ocr: c.event_title_ocr.clone(),
                available_choices: ids,
                ..Default::default()
            },
            &uma_core::EventChoiceConfig::default(),
        );
        assert!(decision.known, "event decision known @ {tag}: {decision:?}");
        assert_eq!(decision.select_index, Some(0), "event choice index @ {tag}");
    }

    let single_native =
        load_frame_png(&refs_dir.join("event_choice_single.png")).expect("event_choice_single");
    let single_720 = bilinear_resize(&single_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &single_native), ("720x1280", &single_720)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let scene = engine.recognize_frame(frame, &mapper);
        assert_eq!(scene, SceneId::EventChoice, "single event scene @ {tag}");
        let c = obs(frame, &mapper, true, scene);
        let hud = c.hud_turn.as_ref().expect("single event hud_turn");
        assert_eq!(hud.turn, Some(2), "single event turn @ {tag}");
        assert_eq!(hud.mood, Some(3), "single event mood @ {tag}");
        assert!(
            hud.vital_pct.is_some_and(|v| (55.0..=75.0).contains(&v)),
            "single event vital @ {tag}: {:?}",
            hud.vital_pct
        );
        assert_eq!(
            c.event_title_ocr.as_deref(),
            Some("梦想的检修工"),
            "single event title @ {tag}"
        );
        let ids: Vec<_> = c.choice_buttons.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![0], "single event buttons @ {tag}");
        assert_eq!(c.event_row_count, Some(1), "single event row count @ {tag}");
        let decision = uma_brain::EventAdvisor::advise_observed(
            &catalog,
            &uma_brain::EventQuery {
                event_id: None,
                title_ocr: c.event_title_ocr.clone(),
                available_choices: ids,
                ..Default::default()
            },
            &c.choice_labels,
            &uma_core::EventChoiceConfig::default(),
            uma_core::EventRewardMode::Smart,
            uma_brain::event_advisor::ObservedEvent { row_count: c.event_row_count, ..Default::default() },
        );
        assert!(decision.known, "single event decision known @ {tag}: {decision:?}");
        assert_eq!(decision.source, "single_choice", "single event decision source @ {tag}");
        assert_eq!(decision.select_index, Some(0), "single event choice index @ {tag}");
    }

    let race_day_native =
        load_frame_png(&refs_dir.join("cultivation_lobby_race_day.png")).expect("race_day");
    let race_day_720 = bilinear_resize(&race_day_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &race_day_native), ("720x1280", &race_day_720)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let scene = engine.recognize_frame(frame, &mapper);
        assert_eq!(scene, SceneId::CultivationLobby, "race_day scene @ {tag}");
        let c = obs(frame, &mapper, true, scene);
        let hud = c.hud_turn.as_ref().expect("race_day hud_turn");
        assert_eq!(hud.turn, Some(12), "race_day turn @ {tag}");
        assert!(c.goal_race, "race_day goal_race @ {tag}");
        assert!(c.turn_options.iter().any(|o| o.train == 9), "race_day slot 9 @ {tag}");
    }

    for file in ["race_entry_confirm.png", "race_entry_paddock.png"] {
        let native = load_frame_png(&refs_dir.join(file)).expect(file);
        let down = bilinear_resize(&native, 720, 1280);
        for (tag, frame) in [("2160x3840", &native), ("720x1280", &down)] {
            let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            let scene = engine.recognize_frame(frame, &mapper);
            assert_eq!(scene, SceneId::RaceEntry, "{file} scene @ {tag}");
            let c = obs(frame, &mapper, true, scene);
            assert!(c.continue_button.is_none() && c.dismiss_notice.is_none());
            if file == "race_entry_confirm.png" {
                let (_, modal) = c.race.confirmation.expect("verified registration form");
                assert_eq!(modal.kind, uma_vision::race_list_scan::RaceConfirmKind::Registration);
                assert!(modal.proceed.is_some_and(|(x, _)| x > (frame.width / 2) as i32));
                assert!(modal.cancel.is_some_and(|(x, _)| x < (frame.width / 2) as i32));
            } else {
                assert!(matches!(c.paddock_navigation, Some(uma_engine::PaddockNavigation::ViewResults((x, _)))
                    if x < (frame.width / 2) as i32), "{file} left advance @ {tag}");
            }
            assert_eq!(c.paid_race, None, "{file} paid_race @ {tag}");
        }
    }
}
