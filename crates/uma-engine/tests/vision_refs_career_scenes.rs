//! Multi-resolution career scene & OCR-fallback verification against live reference captures.

use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use uma_core::{AppConfig, Frame, SceneId, ViewportMapper};
use uma_device::load_frame_png;
use uma_engine::{DefaultFrameObserver, EngineService, RuntimeResourcePaths};

fn uma_studio_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("Curren Studio root")
}

fn corpus_root() -> PathBuf {
    env::var_os("CURREN_PRIVATE_CORPUS_DIR").or_else(|| env::var_os("CURREN_DATA_DIR"))
        .map(PathBuf::from).filter(|p| p.is_dir()).expect("set CURREN_PRIVATE_CORPUS_DIR")
}

fn first_existing(bases: &[PathBuf], rels: &[&str]) -> Option<PathBuf> {
    bases.iter().flat_map(|b| rels.iter().map(move |r| b.join(r))).find(|p| p.exists())
}

fn bilinear_resize(frame: &Frame, dst_w: u32, dst_h: u32) -> Frame {
    let (ch, src_w, src_h) = (frame.channels(), frame.width as usize, frame.height as usize);
    let mut out = vec![0u8; dst_w as usize * dst_h as usize * ch];
    for dy in 0..dst_h {
        let sy = ((dy as f64 + 0.5) * src_h as f64 / dst_h as f64 - 0.5).clamp(0.0, (src_h - 1) as f64);
        let (y0, wy) = (sy.floor() as usize, sy.fract());
        let y1 = (y0 + 1).min(src_h - 1);
        for dx in 0..dst_w {
            let sx = ((dx as f64 + 0.5) * src_w as f64 / dst_w as f64 - 0.5).clamp(0.0, (src_w - 1) as f64);
            let (x0, wx) = (sx.floor() as usize, sx.fract());
            let x1 = (x0 + 1).min(src_w - 1);
            let dst = (dy as usize * dst_w as usize + dx as usize) * ch;
            for c in 0..ch {
                let p = |x, y| f64::from(frame.bytes[(y * src_w + x) * ch + c]);
                let v = (p(x0, y0) * (1.0 - wx) + p(x1, y0) * wx) * (1.0 - wy)
                    + (p(x0, y1) * (1.0 - wx) + p(x1, y1) * wx) * wy;
                out[dst + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Frame { frame_id: frame.frame_id, width: dst_w, height: dst_h, format: frame.format, captured_at_ms: frame.captured_at_ms, bytes: Arc::from(out) }
}

/// The same labeled button spans different numbers of pixels on a 720
/// viewport and on the original capture. Check the physical center and fill.
fn assert_center_button(frame: &Frame, (x, y): (i32, i32), target_y: i32, file: &str) {
    let scale = frame.width as i32 / 720;
    let caption = uma_core::StageRect {
        x: (x - 37 * scale) as u32, y: (y - 15 * scale) as u32,
        width: (74 * scale) as u32, height: (30 * scale) as u32,
    };
    assert!((x - 360 * scale).abs() <= 4 * scale && (y - target_y * scale).abs() <= 4 * scale,
        "{file} @ {}: ({x},{y})", frame.width);
    assert!(uma_vision::is_green_button(frame, caption), "{file} @ {}", frame.width);
}

fn ocr_engine(bases: &[PathBuf]) -> Arc<EngineService> {
    let ort_dll = env::var_os("CURREN_OCR_DLL").map(PathBuf::from)
        .or_else(|| first_existing(bases, &["sidecars/onnxruntime.dll", "onnxruntime.dll"])).expect("ORT DLL");
    let ocr_models = env::var_os("CURREN_OCR_MODELS").map(PathBuf::from)
        .or_else(|| first_existing(bases, &["ocr", "resources/ocr"])).expect("PP-OCRv4 models");
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    engine.attach_runtime_resources(RuntimeResourcePaths { ort_dll: Some(ort_dll), ocr_models: Some(ocr_models), });
    assert!(engine.snapshot().sidecars_ready.ocr_engine);
    engine
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn race_result_rank_overlay_recognizes_via_template_and_ocr_fallback_multi_resolution() {
    let corpus = corpus_root();
    let pub_refs = uma_studio_root().join("resources/vision_refs");
    let bases = [uma_studio_root(), corpus.clone()];
    let refs_dir = corpus.join("vision_refs");
    let full = ocr_engine(&bases);
    full.load_vision_references_from_dir(&pub_refs).expect("load refs");
    let obs = DefaultFrameObserver::load_layouts_from_dir(&pub_refs).expect("layouts").attach(&full);
    let ocr_only = ocr_engine(&bases);

    let native = load_frame_png(&refs_dir.join("race_result_rank1.png")).expect("race_result_rank1");
    let down = bilinear_resize(&native, 720, 1280);
    for (tag, frame) in [("2160x3840", &native), ("720x1280", &down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceResult, "full @ {tag}");
        assert_eq!(ocr_only.recognize_frame(frame, &mapper), SceneId::RaceResult, "ocr_only @ {tag}");
        let btn = obs(frame, &mapper, true, SceneId::RaceResult).continue_button.expect("tap");
        let (ex, ey) = ((frame.width / 2) as i32, (frame.height as f32 * 0.82).round() as i32);
        assert!((btn.0 - ex).abs() <= 4 && (btn.1 - ey).abs() <= 4, "{tag}: {btn:?} vs ({ex},{ey})");
    }

    let standings_native = load_frame_png(&refs_dir.join("race_result_standings.png")).expect("standings");
    let standings_down = bilinear_resize(&standings_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &standings_native), ("720x1280", &standings_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceResult, "standings @ {tag}");
        let btn = obs(frame, &mapper, true, SceneId::RaceResult).continue_button.expect("next page");
        assert!(btn.0 > (frame.width / 2) as i32 && btn.1 > (frame.height * 85 / 100) as i32, "standings btn @ {tag}: {btn:?}");
    }

    for file in ["race_result_rewards.png", "race_result_rewards_rain.png"] {
        let rewards_native = load_frame_png(&refs_dir.join(file)).expect(file);
        let rewards_down = bilinear_resize(&rewards_native, 720, 1280);
        for (tag, frame) in [("2160x3840", &rewards_native), ("720x1280", &rewards_down)] {
            let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceResult, "{file} @ {tag}");
            let btn = obs(frame, &mapper, true, SceneId::RaceResult).continue_button.expect("next step");
            assert!(btn.0 > (frame.width / 2) as i32 && btn.1 > (frame.height * 90 / 100) as i32, "{file} btn @ {tag}: {btn:?}");
        }
    }

    for file in [
        "race_result_goal_achieved.png",
        "race_result_goal_list.png",
        "race_result_gm_milestone.png",
        "race_result_all_goals_achieved.png",
    ] {
        let goal_native = load_frame_png(&refs_dir.join(file)).expect(file);
        let goal_down = bilinear_resize(&goal_native, 720, 1280);
        for (tag, frame) in [("2160x3840", &goal_native), ("720x1280", &goal_down)] {
            let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceResult, "{file} @ {tag}");
            let btn = obs(frame, &mapper, true, SceneId::RaceResult).continue_button.expect("goal continue");
            assert_center_button(frame, btn, 1111, file);
        }
    }

    let deficit_native = load_frame_png(&refs_dir.join("race_entry_fan_deficit.png")).expect("deficit");
    let deficit_down = bilinear_resize(&deficit_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &deficit_native), ("720x1280", &deficit_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceEntry, "deficit @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::RaceEntry);
        let btn = c.continue_button.expect("deficit go race");
        assert!(btn.0 > (frame.width / 2) as i32, "deficit btn @ {tag}: {btn:?}");
        assert!(c.dismiss_notice.is_some(), "deficit cancel @ {tag}");
        assert_eq!(c.paid_race, None, "deficit paid @ {tag}");
    }

    for file in [
        "race_entry_list.png",
        "race_entry_list_night.png",
        "race_entry_list_finals.png",
    ] {
        let list_native = load_frame_png(&refs_dir.join(file)).expect(file);
        let list_down = bilinear_resize(&list_native, 720, 1280);
        for (tag, frame) in [("2160x3840", &list_native), ("720x1280", &list_down)] {
            let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceEntry, "{file} @ {tag}");
            let c = obs(frame, &mapper, true, SceneId::RaceEntry);
            let btn = c.continue_button.expect("list enter");
            assert_center_button(frame, btn, 1082, file);
            assert!(c.dismiss_notice.is_some(), "{file} back @ {tag}");
            assert!(c.race_list.as_ref().is_some_and(|list| list.enter_button.is_some() && !list.cards.is_empty()));
            assert_eq!(c.paid_race, Some(false), "{file} paid @ {tag}");
        }
    }

    let consec_native = load_frame_png(&refs_dir.join("race_entry_consecutive.png")).expect("consec");
    let consec_down = bilinear_resize(&consec_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &consec_native), ("720x1280", &consec_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceEntry, "consec @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::RaceEntry);
        let (fid, warning) = c.race.confirmation.expect("consecutive warning");
        assert_eq!(fid, frame.frame_id);
        assert_eq!(warning.kind, uma_vision::race_list_scan::RaceConfirmKind::ConsecutiveSummary);
        assert_eq!((warning.displayed_title, warning.streak), (None, Some(3)));
        let btn = warning.proceed.expect("consec confirm");
        assert!(btn.0 > (frame.width / 2) as i32, "consec btn @ {tag}: {btn:?}");
        assert!(warning.cancel.is_some_and(|(x, _)| x < (frame.width / 2) as i32));
        assert_eq!((c.continue_button, c.dismiss_notice), (None, None));
        assert_eq!(c.paid_race, None, "consec paid @ {tag}");
    }

    for file in ["race_entry_gur.png", "race_entry_wbc.png"] {
        let gur_native = load_frame_png(&refs_dir.join(file)).expect(file);
        let gur_down = bilinear_resize(&gur_native, 720, 1280);
        for (tag, frame) in [("2160x3840", &gur_native), ("720x1280", &gur_down)] {
            let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceEntry, "{file} @ {tag}");
            let c = obs(frame, &mapper, true, SceneId::RaceEntry);
            let btn = c.continue_button.expect("tournament btn");
            assert!(btn.0 > (frame.width / 2) as i32 && btn.1 > (frame.height * 80 / 100) as i32, "{file} btn @ {tag}: {btn:?}");
            assert_eq!(c.paid_race, None, "{file} paid @ {tag}");
        }
    }

    let gur_c_native = load_frame_png(&refs_dir.join("race_entry_gur_confirm.png")).expect("gur_c");
    let gur_c_down = bilinear_resize(&gur_c_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &gur_c_native), ("720x1280", &gur_c_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceEntry, "gur_c @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::RaceEntry);
        let (_, modal) = c.race.confirmation.expect("GUR registration");
        assert_eq!(modal.kind, uma_vision::race_list_scan::RaceConfirmKind::Registration);
        let btn = modal.proceed.expect("gur_c btn");
        assert!(btn.0 > (frame.width / 2) as i32 && btn.1 > (frame.height * 88 / 100) as i32, "gur_c btn @ {tag}: {btn:?}");
        assert!(modal.cancel.is_some(), "gur_c cancel @ {tag}");
        assert_eq!((c.continue_button, c.dismiss_notice), (None, None));
        assert_eq!(c.paid_race, None, "gur_c paid @ {tag}");
    }

    let power_native = load_frame_png(&refs_dir.join("training_power.png")).expect("training_power");
    let power_down = bilinear_resize(&power_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &power_native), ("720x1280", &power_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::Training, "training_power @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::Training);
        let hud = c.hud_turn.as_ref().expect("training_power hud");
        assert_eq!(hud.turn, Some(25), "training_power turn @ {tag}");
        assert_eq!(hud.mood, Some(5), "training_power mood @ {tag}");
        assert_eq!(hud.skill_pt, Some(606), "training_power sp @ {tag}");
        assert_eq!(
            hud.five_status,
            [Some(225), Some(184), Some(466), Some(273), Some(220)],
            "training_power stats @ {tag}"
        );
        assert_eq!(c.selected_training, Some(2), "training_power selected @ {tag}");
        let trains: Vec<_> = c.turn_options.iter().map(|o| o.train).collect();
        for s in 0..=4 {
            assert!(trains.contains(&s), "training_power missing slot {s} @ {tag}: {trains:?}");
        }
        let d = c.selected_tile_detail.as_ref().expect("training_power detail");
        assert_eq!(d.slot, 2, "detail slot @ {tag}");
        assert_eq!(d.stat_gains, [Some(0), Some(5), Some(23), Some(0), Some(0)], "detail gains @ {tag}");
        assert_eq!(d.fail_rate, Some(27), "detail fail @ {tag}");
        assert_eq!(d.facility_level, Some(3), "detail lv @ {tag}");
        assert_eq!(d.skill_pt_gain, Some(6), "detail sp @ {tag}");
        assert!(d.vital_delta_pct.is_some_and(|v| (-25.0..=-12.0).contains(&v)), "power vital delta @ {tag}: {:?}", d.vital_delta_pct);
    }

    let wit_native = load_frame_png(&refs_dir.join("training_wit.png")).expect("training_wit");
    let wit_down = bilinear_resize(&wit_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &wit_native), ("720x1280", &wit_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::Training, "training_wit @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::Training);
        let hud = c.hud_turn.as_ref().expect("training_wit hud");
        assert_eq!(hud.turn, Some(25), "training_wit turn @ {tag}");
        assert_eq!(hud.mood, Some(5), "training_wit mood @ {tag}");
        assert_eq!(hud.skill_pt, Some(606), "training_wit sp @ {tag}");
        assert_eq!(c.selected_training, Some(4), "training_wit selected @ {tag}");
        let trains: Vec<_> = c.turn_options.iter().map(|o| o.train).collect();
        for s in 0..=4 {
            assert!(trains.contains(&s), "training_wit missing slot {s} @ {tag}: {trains:?}");
        }
        let d = c.selected_tile_detail.as_ref().expect("training_wit detail");
        assert_eq!(d.slot, 4, "wit slot @ {tag}");
        assert_eq!(d.stat_gains, [Some(4), Some(0), Some(0), Some(0), Some(14)], "wit gains @ {tag}");
        assert_eq!(d.skill_pt_gain, Some(7), "wit sp @ {tag}");
        assert_eq!(d.fail_rate, Some(0), "wit fail @ {tag}");
        assert_eq!(d.facility_level, Some(1), "wit lv @ {tag}");
        assert!(d.vital_delta_pct.is_some_and(|v| (2.0..=10.0).contains(&v)), "wit vital delta @ {tag}: {:?}", d.vital_delta_pct);
    }

    for file in ["inheritance.png", "inheritance_senior.png"] {
        let inh_native = load_frame_png(&refs_dir.join(file)).expect(file);
        let inh_down = bilinear_resize(&inh_native, 720, 1280);
        for (tag, frame) in [("2160x3840", &inh_native), ("720x1280", &inh_down)] {
            let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(full.recognize_frame(frame, &mapper), SceneId::Inheritance, "{file} @ {tag}");
            let btn = obs(frame, &mapper, true, SceneId::Inheritance)
                .continue_button
                .expect("inheritance advance");
            let (ex, ey) = ((frame.width / 2) as i32, (frame.height as f32 * 0.8225).round() as i32);
            assert!((btn.0 - ex).abs() <= 6 && (btn.1 - ey).abs() <= 6, "{file} btn @ {tag}: {btn:?} vs ({ex},{ey})");
        }
    }

    let summer_native = load_frame_png(&refs_dir.join("cultivation_lobby_summer.png")).expect("summer");
    let summer_down = bilinear_resize(&summer_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &summer_native), ("720x1280", &summer_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::CultivationLobby, "summer @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::CultivationLobby);
        let hud = c.hud_turn.as_ref().expect("summer hud");
        assert_eq!(hud.turn, Some(37), "summer turn @ {tag}");
        assert_eq!(hud.vital_pct, Some(0.0), "summer vital @ {tag}");
        assert_eq!(hud.mood, Some(4), "summer mood @ {tag}");
        assert_eq!(hud.skill_pt, Some(1041), "summer sp @ {tag}");
        assert_eq!(c.illness, Some(false), "summer illness @ {tag}");
        assert!(c.training_entry.is_some(), "summer training_entry @ {tag}");
        let trains: Vec<_> = c.turn_options.iter().map(|o| o.train).collect();
        for s in [6, 8, 9] {
            assert!(trains.contains(&s), "summer missing slot {s} @ {tag}: {trains:?}");
        }
    }

    let senior_native = load_frame_png(&refs_dir.join("cultivation_lobby_senior.png")).expect("senior");
    let senior_down = bilinear_resize(&senior_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &senior_native), ("720x1280", &senior_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::CultivationLobby, "senior @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::CultivationLobby);
        let hud = c.hud_turn.as_ref().expect("senior hud");
        assert_eq!(hud.turn, Some(49), "senior turn @ {tag}");
        assert_eq!(hud.mood, Some(1), "senior mood @ {tag}");
        assert!(hud.vital_pct.is_some_and(|v| (28.0..=33.0).contains(&v)), "senior vital @ {tag}: {:?}", hud.vital_pct);
        assert_eq!(hud.skill_pt, Some(1563), "senior sp @ {tag}");
        assert!(c.illness == Some(false), "senior illness @ {tag}");
        let trains: Vec<_> = c.turn_options.iter().map(|o| o.train).collect();
        for s in [6, 8, 9] {
            assert!(trains.contains(&s), "senior missing slot {s} @ {tag}: {trains:?}");
        }
    }

    let gm_fin_native = load_frame_png(&refs_dir.join("cultivation_lobby_gm_finals.png")).expect("gm_finals");
    let gm_fin_down = bilinear_resize(&gm_fin_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &gm_fin_native), ("720x1280", &gm_fin_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::CultivationLobby, "gm_finals @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::CultivationLobby);
        let hud = c.hud_turn.as_ref().expect("gm_finals hud");
        assert_eq!(hud.turn, Some(73), "gm_finals turn @ {tag}");
        assert_eq!(hud.mood, Some(1), "gm_finals mood @ {tag}");
        assert_eq!(hud.skill_pt, Some(2487), "gm_finals sp @ {tag}");
        assert_eq!(c.illness, Some(true), "gm_finals illness @ {tag}");
        assert!(c.infirmary_button.is_some(), "gm_finals infirmary @ {tag}");
        assert!(c.training_entry.is_some(), "gm_finals training @ {tag}");
        let trains: Vec<_> = c.turn_options.iter().map(|o| o.train).collect();
        assert!(trains.contains(&6) && trains.contains(&8) && !trains.contains(&9), "gm_finals opts @ {tag}: {trains:?}");
    }

    let alarm_native = load_frame_png(&refs_dir.join("alarm_prompt.png")).expect("alarm_prompt");
    let alarm_down = bilinear_resize(&alarm_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &alarm_native), ("720x1280", &alarm_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::AlarmPrompt, "alarm @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::AlarmPrompt);
        let use_btn = c.alarm_button.expect("alarm retry btn");
        let cancel_btn = c.continue_button.expect("alarm cancel btn");
        assert!(use_btn.0 > (frame.width / 2) as i32, "retry btn @ {tag}: {use_btn:?}");
        assert!(cancel_btn.0 < (frame.width / 2) as i32, "cancel btn @ {tag}: {cancel_btn:?}");
        assert_eq!(c.alarm.used_in_run, Some(0), "alarm used_in_run @ {tag}");
    }

    let hub_native = load_frame_png(&refs_dir.join("skill_end_hub.png")).expect("skill_end_hub");
    let hub_down = bilinear_resize(&hub_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &hub_native), ("720x1280", &hub_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::SkillPurchase, "end_hub @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::SkillPurchase);
        let hud = c.hud_turn.as_ref().expect("end_hub hud");
        assert_eq!(hud.skill_pt, Some(2600), "end_hub sp @ {tag}");
        let open = c.skill_open.expect("end_hub skill_open");
        let cont = c.continue_button.expect("end_hub finish");
        assert!(open.0 < (frame.width / 2) as i32, "skill_open @ {tag}: {open:?}");
        assert!(cont.0 > (frame.width / 2) as i32, "finish @ {tag}: {cont:?}");
        assert!(c.skill_shop.is_none(), "end_hub must not match skill_shop @ {tag}");
        assert!(c.dismiss_notice.is_none(), "end_hub must not match dismiss @ {tag}");
    }

    let dir = uma_studio_root().join("resources/game_data");
    let tables = uma_vision::read_catalog_members(&dir, &uma_brain::game_data::TABLES).unwrap();
    let catalog = uma_brain::game_data::GameData::decode(&tables).unwrap().catalog;
    let shop_native = load_frame_png(&refs_dir.join("skill_shop.png")).expect("skill_shop");
    let shop_down = bilinear_resize(&shop_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &shop_native), ("720x1280", &shop_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::SkillPurchase, "shop @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::SkillPurchase);
        assert!(
            c.skill_open.is_none() && c.continue_button.is_none() && c.dismiss_notice.is_none(),
            "shop leaked hub/modal controls @ {tag}"
        );
        let shop = c.skill_shop.as_ref().expect("shop observed");
        assert!(shop.scrollbar.has_bar && shop.scrollbar.at_top && !shop.scrollbar.at_bottom, "shop scrollbar @ {tag}: {:?}", shop.scrollbar);
        assert_eq!(shop.skill_pt, Some(2600), "shop sp @ {tag}");
        assert_eq!(c.hud_turn.as_ref().and_then(|h| h.skill_pt), Some(2600), "shop hud sp @ {tag}");
        assert!(shop.confirm_tap.is_none() && shop.back_tap.is_some(), "shop buttons @ {tag}: {shop:?}");
        assert_eq!(shop.cards.len(), 3, "shop cards @ {tag}: {:?}", shop.cards);
        assert_eq!(shop.cards[0].state, uma_vision::SkillPlusState::Acquired, "card 0 acquired @ {tag}");
        assert_eq!((shop.cards[1].cost, shop.cards[1].state), (Some(140), uma_vision::SkillPlusState::Available), "card 1 @ {tag}");
        assert_eq!((shop.cards[2].cost, shop.cards[2].state), (Some(140), uma_vision::SkillPlusState::Available), "card 2 @ {tag}");
        assert_eq!(catalog.find_skill_by_ocr(&shop.cards[1].name_ocr, true).map(|s| s.id), Some(900051));
        assert_eq!(catalog.find_skill_by_ocr(&shop.cards[2].name_ocr, true).map(|s| s.id), Some(910041));

    }

    let confirm_native = load_frame_png(&refs_dir.join("skill_purchase_confirm.png")).expect("skill_purchase_confirm");
    let confirm_down = bilinear_resize(&confirm_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &confirm_native), ("720x1280", &confirm_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::SkillPurchase, "skill_confirm @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::SkillPurchase);
        assert!(c.skill_shop.is_none() && c.skill_open.is_none(), "skill_confirm leaked shop/open @ {tag}");
        let accept = c.continue_button.expect("skill_confirm accept");
        let cancel = c.dismiss_notice.expect("skill_confirm cancel");
        assert!(accept.0 > (frame.width / 2) as i32, "skill_confirm accept right @ {tag}: {accept:?}");
        assert!(cancel.0 < (frame.width / 2) as i32, "skill_confirm cancel left @ {tag}: {cancel:?}");
    }

    let acquired_native = load_frame_png(&refs_dir.join("skill_purchase_acquired.png")).expect("skill_purchase_acquired");
    let acquired_down = bilinear_resize(&acquired_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &acquired_native), ("720x1280", &acquired_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::SkillPurchase, "skill_acquired @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::SkillPurchase);
        assert!(
            c.skill_shop.is_none()
                && c.skill_open.is_none()
                && c.continue_button.is_none()
                && c.dismiss_notice.is_none(),
            "skill_acquired leaked shop/open/continue/dismiss @ {tag}"
        );
        let close = c.skill_acquired_close.expect("skill_acquired close");
        assert!(
            close.0 > (frame.width * 3 / 10) as i32 && close.0 < (frame.width * 7 / 10) as i32,
            "skill_acquired close center @ {tag}: {close:?}"
        );
    }

    let end_confirm_native = load_frame_png(&refs_dir.join("skill_end_confirm.png")).expect("skill_end_confirm");
    let end_confirm_down = bilinear_resize(&end_confirm_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &end_confirm_native), ("720x1280", &end_confirm_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::SkillPurchase, "skill_end_confirm @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::SkillPurchase);
        assert!(c.skill_shop.is_none() && c.skill_open.is_none(), "skill_end_confirm leaked shop/open @ {tag}");
        let finish = c.continue_button.expect("skill_end_confirm complete");
        let cancel = c.dismiss_notice.expect("skill_end_confirm cancel");
        assert!(finish.0 > (frame.width / 2) as i32, "skill_end_confirm complete right @ {tag}: {finish:?}");
        assert!(cancel.0 < (frame.width / 2) as i32, "skill_end_confirm cancel left @ {tag}: {cancel:?}");
    }

    let rank_native = load_frame_png(&refs_dir.join("career_rank.png")).expect("career_rank");
    let rank_down = bilinear_resize(&rank_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &rank_native), ("720x1280", &rank_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::RaceResult, "career_rank @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::RaceResult);
        let btn = c.continue_button.expect("career_rank next button");
        assert!(
            btn.0 > (frame.width * 3 / 10) as i32 && btn.0 < (frame.width * 7 / 10) as i32 && btn.1 > (frame.height * 88 / 100) as i32,
            "career_rank center bottom btn @ {tag}: {btn:?}"
        );
    }

    let fuzzy_native = load_frame_png(&refs_dir.join("event_choice_fuzzy_title.png")).expect("fuzzy_title");
    let fuzzy_down = bilinear_resize(&fuzzy_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &fuzzy_native), ("720x1280", &fuzzy_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::EventChoice, "fuzzy_event @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::EventChoice);
        assert!(c.event_title_ocr.is_some(), "event_title_ocr missing @ {tag}");
        assert_eq!(c.choice_buttons.len(), 2, "choice_buttons len @ {tag}");
        assert!(c.choice_labels.iter().any(|(i, l)| *i == 0 && l == "那肯定不行吧"), "label 0 @ {tag}: {:?}", c.choice_labels);
        assert!(c.choice_labels.iter().any(|(i, l)| *i == 1 && l == "好，我们开始吧！"), "label 1 @ {tag}: {:?}", c.choice_labels);
        let dec = uma_brain::EventAdvisor::advise_with_labels(
            &catalog,
            &uma_brain::EventQuery {
                event_id: None,
                title_ocr: c.event_title_ocr.clone(),
                available_choices: c.choice_buttons.iter().map(|(id, _)| *id).collect(),
                scenario: Some(uma_core::ScenarioKind::Uaf),
                trainee_id: Some(105302),
                ..Default::default()
            },
            &c.choice_labels,
            &uma_core::EventChoiceConfig::default(),
        );
        assert!(dec.known, "advisor unknown @ {tag} title={:?}: {dec:?}", c.event_title_ocr);
        assert_eq!((dec.matched_event_id, dec.select_index), (Some(501053714), Some(1)), "advisor choice @ {tag}");
    }

    for file in [
        "cultivation_lobby.png",
        "training.png",
        "race_entry_paddock.png",
        "skill_shop.png",
        "skill_end_hub.png",
        "factor_result.png",
        "alarm_prompt.png",
        "event_choice.png",
        "home.png",
    ] {
        let frame = load_frame_png(&refs_dir.join(file)).expect(file);
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(ocr_only.recognize_frame(&frame, &mapper), SceneId::Unknown, "{file} leaked universal/rank fallback");
    }
    // Preparation has a dedicated OCR header even without scene templates.
    let prep = load_frame_png(&refs_dir.join("prep_confirm.png")).unwrap();
    let mapper = ViewportMapper::from_size(prep.width, prep.height).unwrap();
    assert_eq!(ocr_only.recognize_frame(&prep, &mapper), SceneId::PrepConfirm);
}

#[path = "vision_refs_career_scenes/factors.rs"]
mod factors;
