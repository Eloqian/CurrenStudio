//! Multi-resolution Home, 2x skip/shorten bar, and multi-race `赛事一览` integration verification.

use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use uma_core::{AppConfig, Frame, SceneId, ViewportMapper};
use uma_device::load_frame_png;
use uma_engine::{DefaultFrameObserver, EngineService, RuntimeResourcePaths, match_card_to_catalog};
use uma_vision::{ObservedRaceGrade, ShortenState, SkipSpeedState, chrome::probe_career_bar};

fn studio_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("Curren Studio root")
}

fn corpus_root() -> PathBuf {
    env::var_os("CURREN_PRIVATE_CORPUS_DIR").or_else(|| env::var_os("CURREN_DATA_DIR"))
        .map(PathBuf::from).filter(|p| p.is_dir()).expect("set CURREN_PRIVATE_CORPUS_DIR")
}

fn find(bases: &[PathBuf], rels: &[&str]) -> Option<PathBuf> {
    bases.iter().flat_map(|b| rels.iter().map(move |r| b.join(r))).find(|p| p.exists())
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
    let ort_dll = env::var_os("CURREN_OCR_DLL").map(PathBuf::from)
        .or_else(|| find(bases, &["sidecars/onnxruntime.dll", "onnxruntime.dll"])).expect("ORT DLL");
    let ocr_models = env::var_os("CURREN_OCR_MODELS").map(PathBuf::from)
        .or_else(|| find(bases, &["ocr", "resources/ocr"])).expect("OCR models");
    let engine = Arc::new(EngineService::new(AppConfig::default()));
    engine.attach_runtime_resources(RuntimeResourcePaths { ort_dll: Some(ort_dll), ocr_models: Some(ocr_models), });
    assert!(engine.snapshot().sidecars_ready.ocr_engine);
    engine
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR"]
fn home_skip_bar_and_multi_race_list_work_across_resolutions() {
    let corpus = corpus_root();
    let bases = [studio_root(), corpus.clone()];
    let refs_dir = corpus.join("vision_refs");
    let full = ocr_engine(&bases);
    full.load_vision_references_from_dir(&studio_root().join("resources/vision_refs")).expect("load refs");
    let layouts = DefaultFrameObserver::load_layouts_from_dir(&studio_root().join("resources/vision_refs")).expect("layouts");
    assert!(!layouts.layouts.get(&SceneId::Home).expect("home layout").stability_regions.is_empty());
    let obs = layouts.attach(&full);
    let dir = studio_root().join("resources/game_data");
    let tables = uma_vision::read_catalog_members(&dir, &uma_brain::game_data::TABLES).unwrap();
    let catalog = uma_brain::game_data::GameData::decode(&tables).unwrap().catalog;

    let home = load_frame_png(&refs_dir.join("home_live_full.png")).expect("home_live_full");
    let home_down = resize(&home, 720, 1280);
    for (tag, frame) in [("2160x3840", &home), ("720x1280", &home_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::Home, "home @ {tag}");
        let btn = obs(frame, &m, true, SceneId::Home).continue_button.expect("home button");
        let (nx, ny) = (f64::from(btn.0) / f64::from(frame.width), f64::from(btn.1) / f64::from(frame.height));
        assert!((0.44..=0.88).contains(&nx) && (0.825..=0.885).contains(&ny), "home btn @ {tag}: {btn:?}");
    }

    let lobby = load_frame_png(&refs_dir.join("cultivation_lobby.png")).expect("lobby");
    let lobby_down = resize(&lobby, 720, 1280);
    for (tag, frame) in [("2160x3840", &lobby), ("720x1280", &lobby_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let bar = probe_career_bar(frame, &m).expect("lobby skip bar");
        assert_eq!((bar.skip, bar.shorten), (Some(SkipSpeedState::OneX), Some(ShortenState::On)), "lobby skip @ {tag}");
    }

    let ev = load_frame_png(&refs_dir.join("event_choice.png")).expect("event_choice");
    let ev_down = resize(&ev, 720, 1280);
    for (tag, frame) in [("2160x3840", &ev), ("720x1280", &ev_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let bar = probe_career_bar(frame, &m).expect("event skip bar");
        assert_eq!((bar.skip, bar.shorten), (Some(SkipSpeedState::OneX), None), "event skip @ {tag}");
    }

    let rlist = load_frame_png(&refs_dir.join("race_entry_list.png")).expect("race_entry_list");
    let rlist_down = resize(&rlist, 720, 1280);
    for (tag, frame) in [("2160x3840", &rlist), ("720x1280", &rlist_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let c = obs(frame, &m, true, SceneId::RaceEntry);
        assert_eq!(c.paid_race, Some(false), "race_entry_list paid @ {tag}");
        assert_eq!(probe_career_bar(frame, &m).and_then(|b| b.skip), Some(SkipSpeedState::TwoX), "race_entry_list 2x @ {tag}");
        let rl = c.race_list.expect("race_list");
        assert_eq!(rl.goal_fans_remaining, Some(1775), "goal_fans_remaining @ {tag}");
        assert_eq!(rl.cards.len(), 2, "cards len @ {tag}");
        assert_eq!((rl.cards[0].name_ocr.as_str(), rl.cards[0].grade, rl.cards[0].is_selected), ("东京体育杯初级锦标赛", Some(ObservedRaceGrade::G3), true));
        assert_eq!((rl.cards[1].name_ocr.as_str(), rl.cards[1].grade, rl.cards[1].is_selected), ("京都初级锦标赛", Some(ObservedRaceGrade::G3), false));
    }

    let night = load_frame_png(&refs_dir.join("race_entry_list_night.png")).expect("night");
    let night_down = resize(&night, 720, 1280);
    for (tag, frame) in [("2160x3840", &night), ("720x1280", &night_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let rl = obs(frame, &m, true, SceneId::RaceEntry).race_list.expect("night race_list");
        assert_eq!(rl.current_fans, Some(100_122), "night fans @ {tag}");
        assert_eq!((rl.cards[0].name_ocr.as_str(), rl.cards[0].grade, rl.cards[0].aptitude_stars, rl.cards[0].is_selected), ("全国泥地德比", Some(ObservedRaceGrade::G1), 2, true));
        assert_eq!((rl.cards[1].name_ocr.as_str(), rl.cards[1].grade, rl.cards[1].is_selected), ("中部广播奖", Some(ObservedRaceGrade::G3), false));
        assert_eq!(match_card_to_catalog(&rl.cards[0], 37, &catalog), Some(1102), "catalog G1 @ {tag}");
        assert_eq!(match_card_to_catalog(&rl.cards[1], 37, &catalog), Some(3035), "catalog G3 @ {tag}");

    }

    let finals = load_frame_png(&refs_dir.join("race_entry_list_finals.png")).expect("finals");
    let finals_down = resize(&finals, 720, 1280);
    for (tag, frame) in [("2160x3840", &finals), ("720x1280", &finals_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let rl = obs(frame, &m, true, SceneId::RaceEntry).race_list.expect("finals race_list");
        assert!(rl.is_race_day && rl.cards[0].is_goal && rl.cards[0].is_selected, "finals @ {tag}: {rl:?}");
    }

    for file in ["race_entry_consecutive.png", "race_entry_fan_deficit.png"] {
        let f = load_frame_png(&refs_dir.join(file)).expect(file);
        let d = resize(&f, 720, 1280);
        for (tag, frame) in [("2160x3840", &f), ("720x1280", &d)] {
            let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(full.recognize_frame(frame, &m), SceneId::RaceEntry, "{file} @ {tag}");
            let c = obs(frame, &m, true, SceneId::RaceEntry);
            assert_eq!(c.paid_race, None, "{file} paid @ {tag}");
            if file == "race_entry_consecutive.png" {
                let (_, warning) = c.race.confirmation.expect("dedicated consecutive warning");
                assert_eq!(warning.streak, Some(3));
                assert!(warning.proceed.is_some() && warning.cancel.is_some());
                assert!(c.continue_button.is_none() && c.dismiss_notice.is_none());
            } else {
                assert!(c.continue_button.is_some(), "{file} continue @ {tag}");
            }
        }
    }

    let fp = load_frame_png(&refs_dir.join("prep_friend_pick.png")).expect("prep_friend_pick");
    let fp_down = resize(&fp, 720, 1280);
    for (tag, frame) in [("2160x3840", &fp), ("720x1280", &fp_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::PrepDeck, "friend pick @ {tag}");
        let c = obs(frame, &m, true, SceneId::PrepDeck);
        assert!(c.continue_button.is_none(), "friend pick advance hidden @ {tag}");
        assert!(c.prep_ocr_boxes.iter().any(|b| b.text.contains("选择好友协助卡")), "friend pick ocr @ {tag}");
    }

    let cs = load_frame_png(&refs_dir.join("career_cutscene_skip.png")).expect("career_cutscene_skip");
    let cs_down = resize(&cs, 720, 1280);
    for (tag, frame) in [("2160x3840", &cs), ("720x1280", &cs_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let btn = uma_vision::chrome::probe_cutscene_skip(frame, &m).expect("cutscene skip btn");
        let (nx, ny) = (f64::from(btn.0) / f64::from(frame.width), f64::from(btn.1) / f64::from(frame.height));
        assert!((0.875..=0.935).contains(&nx) && (0.940..=0.968).contains(&ny), "cutscene btn @ {tag}: {btn:?}");
    }

    let se = load_frame_png(&refs_dir.join("modal_shorten_events.png")).expect("modal_shorten_events");
    let se_down = resize(&se, 720, 1280);
    for (tag, frame) in [("2160x3840", &se), ("720x1280", &se_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::RaceResult, "shorten events @ {tag}");
        let btn = obs(frame, &m, true, SceneId::RaceResult).continue_button.expect("shorten events confirm");
        let (nx, ny) = (f64::from(btn.0) / f64::from(frame.width), f64::from(btn.1) / f64::from(frame.height));
        assert!((0.40..=0.60).contains(&nx) && (0.68..=0.76).contains(&ny), "shorten events btn @ {tag}: {btn:?}");
    }

    let dlg = load_frame_png(&refs_dir.join("career_dialogue_skip_off.png")).expect("career_dialogue_skip_off");
    let dlg_down = resize(&dlg, 720, 1280);
    for (tag, frame) in [("2160x3840", &dlg), ("720x1280", &dlg_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let facts = uma_vision::chrome::probe_chrome(frame, &m);
        let btn = facts.clear_career_bar().and_then(|bar| bar.skip_tap).expect("dialogue skip tap");
        let (nx, ny) = (f64::from(btn.0) / f64::from(frame.width), f64::from(btn.1) / f64::from(frame.height));
        assert!((0.255..=0.460).contains(&nx) && (0.955..=0.995).contains(&ny), "dialogue skip btn @ {tag}: {btn:?}");
    }

    let pool = load_frame_png(&refs_dir.join("training_pool_cyan_bg.png")).expect("training_pool_cyan_bg");
    let pool_down = resize(&pool, 720, 1280);
    for (tag, frame) in [("2160x3840", &pool), ("720x1280", &pool_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::Training, "pool @ {tag}");
        let c = obs(frame, &m, true, SceneId::Training);
        assert_eq!(c.selected_training, Some(1), "pool selected @ {tag}");
        let d = c.selected_tile_detail.expect("pool tile detail");
        assert_eq!(d.stat_gains, [Some(0), Some(8), Some(0), Some(6), Some(0)], "pool gains @ {tag}");
        assert_eq!((d.skill_pt_gain, d.fail_rate), (Some(5), Some(0)), "pool sp/fail @ {tag}");
    }

    let bottle = load_frame_png(&refs_dir.join("training_bottle_orange_bg.png")).expect("training_bottle_orange_bg");
    let bottle_down = resize(&bottle, 720, 1280);
    for (tag, frame) in [("2160x3840", &bottle), ("720x1280", &bottle_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::Training, "bottle @ {tag}");
        let c = obs(frame, &m, true, SceneId::Training);
        assert_eq!(c.selected_training, Some(4), "bottle selected @ {tag}");
        let d = c.selected_tile_detail.expect("bottle tile detail");
        assert_eq!(d.stat_gains, [Some(2), Some(0), Some(0), Some(0), Some(10)], "bottle gains @ {tag}");
        assert_eq!((d.skill_pt_gain, d.fail_rate), (Some(6), Some(0)), "bottle sp/fail @ {tag}");
    }

    let alarm_f = load_frame_png(&refs_dir.join("alarm_prompt.png")).expect("alarm_prompt");
    let alarm_down = resize(&alarm_f, 720, 1280);
    for (tag, frame) in [("2160x3840", &alarm_f), ("720x1280", &alarm_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let c = obs(frame, &m, true, SceneId::AlarmPrompt);
        assert!(c.alarm.free_daily_available, "free daily alarm @ {tag}");
    }

    // Hold the banner constant but substitute a real 1302 -> 1301 debit.
    let debit = load_frame_png(&refs_dir.join("alarm_prompt_optional.png")).expect("stock decrement");
    let mut conflict = alarm_f.clone();
    let pixels = Arc::make_mut(&mut conflict.bytes);
    for y in 2220..2370 {
        let offset = (y * 2160 + 1188) * 4;
        pixels[offset..offset + 608 * 4].copy_from_slice(&debit.bytes[offset..offset + 608 * 4]);
    }
    for frame in [&conflict, &debit, &resize(&conflict, 720, 1280)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let c = obs(frame, &m, true, SceneId::AlarmPrompt);
        assert!(!c.alarm.free_daily_available, "debit must veto the daily banner");
    }

    let stand_f = load_frame_png(&refs_dir.join("race_result_standings.png")).expect("race_result_standings");
    let stand_down = resize(&stand_f, 720, 1280);
    for (tag, frame) in [("2160x3840", &stand_f), ("720x1280", &stand_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let c = obs(frame, &m, true, SceneId::RaceResult);
        assert!(c.alarm_button.is_none(), "disabled standings retry hidden @ {tag}");
    }

    let pad_f = load_frame_png(&refs_dir.join("race_entry_paddock.png")).expect("race_entry_paddock");
    let pad_down = resize(&pad_f, 720, 1280);
    for (tag, frame) in [("2160x3840", &pad_f), ("720x1280", &pad_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::RaceEntry, "paddock @ {tag}");
        let c = obs(frame, &m, true, SceneId::RaceEntry);
        assert!(
            matches!(
                c.paddock,
                Some(uma_vision::ObservedPaddock::PaddockView {
                    current_style: uma_core::RunningStyle::Late,
                    front_runners: Some(1),
                    ..
                })
            ),
            "paddock @ {tag}: {:?}", c.paddock
        );
    }

    for file in ["cultivation_lobby_senior.png", "cultivation_lobby_summer.png"] {
        let lf = load_frame_png(&refs_dir.join(file)).expect(file);
        let ld = resize(&lf, 720, 1280);
        for (tag, frame) in [("2160x3840", &lf), ("720x1280", &ld)] {
            let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            let c = obs(frame, &m, true, SceneId::CultivationLobby);
            assert!(c.skill_open.is_some(), "{file} skill_open @ {tag}");
        }
    }

    let out_f = load_frame_png(&refs_dir.join("outing_picker.png")).expect("outing_picker");
    let out_down = resize(&out_f, 720, 1280);
    for (tag, frame) in [("2160x3840", &out_f), ("720x1280", &out_down)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        let c = obs(frame, &m, true, SceneId::Outing);
        let pt = c.continue_button.expect("outing continue");
        let ny = f64::from(pt.1) / f64::from(frame.height);
        assert!((0.30..=0.40).contains(&ny), "outing row0 @ {tag}: {pt:?}");
        assert_eq!(c.outing.buttons.len(), 2, "outing buttons @ {tag}");
    }

    let gm3_f = load_frame_png(&refs_dir.join("event_choice_gm_3goddess.png")).expect("gm3");
    let gm3_d = resize(&gm3_f, 720, 1280);
    for (tag, frame) in [("2160x3840", &gm3_f), ("720x1280", &gm3_d)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::EventChoice, "gm3 @ {tag}");
        let c = obs(frame, &m, true, SceneId::EventChoice);
        assert!(c.event_title_ocr.as_deref().is_some_and(|t| t.contains("当代跑者的始祖们")), "gm3 title @ {tag}: {:?}", c.event_title_ocr);
        assert_eq!(c.choice_buttons.len(), 3, "gm3 choices @ {tag}");
        for label in ["达利阿拉伯", "高多芬柏布", "拜耶尔土耳其"] {
            assert!(c.choice_labels.iter().any(|(_, t)| t.contains(label)), "gm3 label {label} @ {tag}: {:?}", c.choice_labels);
        }
    }

    let finals_l = load_frame_png(&refs_dir.join("cultivation_lobby_gm_finals.png")).expect("gm_finals");
    let finals_d = resize(&finals_l, 720, 1280);
    for (tag, frame) in [("2160x3840", &finals_l), ("720x1280", &finals_d)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::CultivationLobby, "gm finals @ {tag}");
        let c = obs(frame, &m, true, SceneId::CultivationLobby);
        let hud = c.hud_turn.as_ref().expect("gm finals hud");
        assert_eq!((hud.turn, hud.skill_pt), (Some(73), Some(2487)), "gm finals hud @ {tag}");
    }

    for (file, want) in [
        ("event_choice.png", Some((SceneId::EventChoice, 0xF670))),
        ("event_choice_gm_3goddess.png", Some((SceneId::EventChoice, 0xF670))),
        ("skill_shop.png", None),
        ("skill_purchase_confirm.png", None),
    ] {
        let lf = load_frame_png(&refs_dir.join(file)).expect(file);
        let ld = resize(&lf, 720, 1280);
        for (tag, frame) in [("2160x3840", &lf), ("720x1280", &ld)] {
            let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(uma_vision::structural_screen::probe_fast_scene(frame, &m), want, "fast probe {file} @ {tag}");
        }
    }

    let opt_alarm_l = load_frame_png(&refs_dir.join("alarm_prompt_optional.png")).expect("alarm_prompt_optional");
    let opt_alarm_d = resize(&opt_alarm_l, 720, 1280);
    for (tag, frame) in [("2160x3840", &opt_alarm_l), ("720x1280", &opt_alarm_d)] {
        let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &m), SceneId::AlarmPrompt, "opt_alarm @ {tag}");
        let c = obs(frame, &m, true, SceneId::AlarmPrompt);
        assert!(c.continue_button.is_some(), "opt_alarm continue @ {tag}");
        assert!(c.alarm_button.is_some(), "opt_alarm alarm_button @ {tag}");
        assert_eq!(c.alarm.used_in_run, Some(3), "opt_alarm used @ {tag}");
        assert!(!c.alarm.free_daily_available, "opt_alarm not free @ {tag}");
    }

    for file in ["training_akikawa.png", "training.png"] {
        let tf = load_frame_png(&refs_dir.join(file)).expect(file);
        let td = resize(&tf, 720, 1280);
        for (tag, frame) in [("2160x3840", &tf), ("720x1280", &td)] {
            let m = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
            assert_eq!(full.recognize_frame(frame, &m), SceneId::Training, "{file} @ {tag}");
            let _c = obs(frame, &m, true, SceneId::Training);
        }
    }
}
