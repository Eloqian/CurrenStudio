//! Look at the exported document, not the tracker's private fields.
use super::*;
use crate::{
    SessionRunStatus,
    runtime_loop::dispatch::{DispatchFrame, FrameOutcome},
};
use serde_json::{Value, json};
use uma_core::ActionIntent;
use uma_vision::{ObservedPartner, ScreenSnapshot};

fn career(e: &EngineService) -> Value {
    e.export_diagnostics()["career"].take()
}

#[test]
fn absent_malformed_invalid_and_io_errors_have_no_public_paths() {
    let disabled = EngineService::new(Default::default());
    assert_eq!(career(&disabled)["checkpoint"]["enabled"], false);
    for (raw, result) in [(None, "absent"), (Some("{"), "malformed"), (Some("{}"), "invalid")] {
        let dir = Temp::new();
        if let Some(data) = raw {
            fs::write(dir.file(), data).unwrap();
        }
        let report = career(&dir.engine());
        assert_eq!(report["checkpoint_open"]["result"], result);
        assert!(report["first_check"].is_null());
    }
    let dir = Temp::new();
    fs::create_dir(dir.file()).unwrap();
    let e = dir.engine();
    feed(&e, SceneId::PrepConfirm, None, prep());
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    let report = career(&e);
    assert_eq!(report["checkpoint_open"]["result"], "read_error");
    assert_eq!(report["last_write"]["result"], "write_error");
    let text = report.to_string();
    assert!(!text.contains(dir.0.file_name().unwrap().to_str().unwrap()));
    assert!(!text.contains("vision_career_checkpoint"));
}

#[test]
fn the_next_date_without_stats_leaves_the_last_good_record_intact() {
    let dir = Temp::new();
    save(&dir, 58);
    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(58));
    let saved = fs::read(dir.file()).unwrap();
    let mut blank = hud(59);
    blank.hud_turn.as_mut().unwrap().five_status = [None; 5];
    for _ in 0..3 {
        feed(&e, SceneId::CultivationLobby, None, blank.clone());
    }
    let report = career(&e);
    assert_eq!(report["first_check"]["result"], "restored");
    assert_eq!(report["current"]["tracking_from_turn1"], true);
    assert_eq!(report["last_write"]["result"], "skipped");
    assert_eq!(report["last_write"]["reason_code"], "missing_stats");
    assert!(report["last_write"]["discarded_turn"].is_null());
    assert_eq!(report["last_write"]["turn"], 59);
    assert_eq!(report["checkpoint"]["saved_turn"], 58);
    assert_eq!(fs::read(dir.file()).unwrap(), saved);
    feed(&e, SceneId::CultivationLobby, None, hud(59));
    let recovered = career(&e);
    assert_eq!(recovered["last_write"]["result"], "saved");
    assert_eq!(recovered["last_write_problem"], report["last_write"]);
    assert_eq!(recovered["checkpoint"]["saved_turn"], 59);
    assert!(dir.file().exists());
    let file = fs::read(dir.file()).unwrap();
    e.clear_diagnostic_events();
    assert_eq!(fs::read(dir.file()).unwrap(), file);
    assert!(career(&e)["last_write_problem"].is_null());
}

#[test]
fn a_later_clear_frame_cannot_hide_why_a_saved_career_was_rejected() {
    let dir = Temp::new();
    save(&dir, 54);
    let mut old: Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
    let full = [908, 1120, 823, 535, 598].map(Some);
    old["hud_stats"] = json!(full);
    fs::write(dir.file(), old.to_string()).unwrap();
    let e = dir.engine();
    let mut page = hud(54);
    let partial = [None, None, Some(82), Some(535), Some(598)];
    page.hud_turn.as_mut().unwrap().five_status = partial;
    feed(&e, SceneId::CultivationLobby, None, page.clone());
    page.hud_turn.as_mut().unwrap().five_status = full;
    feed(&e, SceneId::CultivationLobby, None, page);
    let report = career(&e);
    let check = &report["first_check"];
    assert_eq!(check["result"], "stats_mismatch");
    assert_eq!(check["saved_stats"], json!(full));
    assert_eq!(check["observed_stats"], json!(partial));
    assert_eq!(report["first_hud"]["stats"], json!(partial));
    assert_eq!(report["current"]["board"]["stats"], json!(full));
    assert_eq!(report["current"]["tracking_from_turn1"], false);
    assert!(report["current"]["blue_factors"].is_null());
    assert!(report["current"]["friend"]["outings_used"].is_null());
    let tournaments = report["current"]["tournaments"].as_array().unwrap();
    assert_eq!(tournaments.len(), uma_core::uaf_completed_tournaments(54));
    assert!(tournaments[0]["results"][0][0].is_null());
}

#[test]
fn a_pending_file_and_each_rejection_have_distinct_observations() {
    for expected in [
        "instance_mismatch",
        "turn_earlier",
        "deck_mismatch",
        "trainee_mismatch",
        "new_preparation",
        "invalid_turn",
        "restored",
    ] {
        let dir = Temp::new();
        save(&dir, 62);
        let mut cfg = AppConfig::default();
        if expected == "instance_mismatch" {
            cfg.device.instance_index += 1;
        }
        let e = EngineService::new(cfg);
        e.set_vision_checkpoint_dir(&dir.0);
        let pending = career(&e);
        assert_eq!(pending["checkpoint_open"]["result"], "loaded");
        assert_eq!(pending["checkpoint"]["pending_turn"], 62);
        assert!(pending["first_hud"].is_null());
        let mut p = hud(62);
        match expected {
            "turn_earlier" => p = hud(61),
            "invalid_turn" => p = hud(79),
            "trainee_mismatch" => p.observed_uma_id = Some(101601),
            "deck_mismatch" => {
                p.formation_summary = true;
                p.deck_slots = prep().deck_slots;
                p.deck_slots.as_mut().unwrap()[0].card_id = Some(30188);
            }
            "new_preparation" => {
                feed(&e, SceneId::PrepConfirm, None, prep());
                p = hud(1);
            }
            "restored" => {
                let mut faint = p.clone();
                faint.hud_turn.as_mut().unwrap().five_status = [None; 5];
                feed(&e, SceneId::CultivationLobby, None, faint);
                assert!(career(&e)["first_check"].is_null());
            }
            _ => {}
        }
        feed(&e, SceneId::CultivationLobby, None, p);
        let report = career(&e);
        let check = &report["first_check"];
        assert_eq!(check["result"], expected, "{check}");
        assert_eq!(check["saved_turn"], 62);
        assert_eq!(check["source"], "startup");
        assert!(report["checkpoint"]["pending_turn"].is_null());
        if expected == "instance_mismatch" {
            assert!(check.get("saved_card_ids").is_none() && check.get("saved_trainee_id").is_none());
        }
        if expected == "restored" {
            assert_eq!(report["current"]["tracking_from_turn1"], true);
            assert_eq!(report["first_hud"]["turn"], 62);
        }
    }
}

#[test]
fn a_suspension_and_a_turn_gap_keep_the_first_hud_and_original_check() {
    let dir = Temp::new();
    save(&dir, 62);
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, hud(62));
    e.reset_capture_instance(&AppConfig::default());
    assert_eq!(career(&e)["checkpoint"]["pending_source"], "suspended");
    feed(&e, SceneId::Training, None, hud(62));
    feed(&e, SceneId::CultivationLobby, None, hud(71));
    let report = career(&e);
    assert_eq!(report["first_check"]["source"], "startup");
    assert_eq!(report["last_check"]["source"], "suspended");
    assert_eq!(report["last_check"]["result"], "restored");
    assert_eq!(report["first_hud"]["turn"], 62);
    assert!(
        report["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["event"] == "turn_gap" && m["from"] == 62 && m["turn"] == 71)
    );
    assert_eq!(report["current"]["deck"][3]["card_id"], IDS[3]);
    assert_eq!(report["current"]["deck"][3]["limit_break"], 3);
    assert_eq!(report["current"]["npc_bonds"][2], 8);
    assert!(!fs::read_to_string(dir.file()).unwrap().contains("timeline"));
}

#[test]
fn later_checks_do_not_bury_the_first_when_the_history_is_full() {
    let dir = Temp::new();
    save(&dir, 62);
    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(62));
    let report = career(&e);
    let mut frame = Frame {
        frame_id: 0, captured_at_ms: 0, width: 90, height: 160,
        format: PixelFormat::Rgba8, bytes: vec![0; 90 * 160 * 4].into(),
    };
    for n in 1..=75 {
        frame.frame_id = 1000 + n;
        let snapshot = e.snapshot();
        let mut rt = e.runtime.lock().unwrap();
        let intent = ActionIntent::Tap {
            x: 10,
            y: 25,
            reason: "preview training slot 1".into(),
        };
        rt.vision_tracker
            .trace_input(n, snapshot.game.as_ref(), SceneId::Training, &frame, &intent, "sent");
        rt.vision_tracker.trace_event("paused");
        rt.vision_tracker.trace_event("resume");
    }
    let after = career(&e);
    assert_eq!(after["first_hud"], report["first_hud"]);
    assert_eq!(after["first_check"], report["first_check"]);
    assert_eq!(after["timeline"].as_array().unwrap().len(), 64);
    let taps = after["recent_inputs"].as_array().unwrap();
    assert_eq!(taps.len(), 64);
    assert_eq!(taps[0]["ts_ms"], 12);
    assert_eq!(taps[0]["frame_id"], 1012);
    assert_eq!(taps[63]["frame_id"], 1075);
    assert_eq!(taps[63]["width"], 90);
    assert_eq!(taps[63]["height"], 160);
    assert_eq!(taps[63]["x"], 10);
    assert_eq!(taps[63]["y"], 25);
    assert_eq!(taps[63]["turn"], 62);
    e.clear_diagnostic_events();
    assert_eq!(career(&e)["recent_inputs"], json!([]));
}

#[test]
fn an_unread_preview_includes_numbers_but_neither_portraits_nor_recognized_text() {
    let e = EngineService::new(Default::default());
    let mut p = hud(62);
    p.selected_training = Some(3);
    p.selected_tile_detail = Some(ObservedTileDetail {
        slot: 3,
        stat_gains: [Some(0), None, Some(3), Some(14), Some(0)],
        skill_pt_gain: Some(7),
        partners: vec![ObservedPartner {
            occupied: true,
            card_type: Some(5),
            bond_pct: Some(24),
            ring: None,
            portrait_vector: Some(vec![0.1234567; 768]),
            portrait_shifted_vectors: vec![vec![0.654321; 768]],
            ..Default::default()
        }],
        ..Default::default()
    });
    p.event_title_ocr = Some("private_ocr".into());
    feed(&e, SceneId::Training, None, p);
    let report = career(&e);
    let board = &report["current"]["board"];
    assert!(board["tiles"][3].is_null());
    let preview = &report["current"]["page"]["previews"][3];
    assert_eq!(preview["selected"], 3);
    assert_eq!(preview["detail"]["stat_gains"], json!([0, null, 3, 14, 0]));
    assert_eq!(preview["detail"]["partners"][0]["bond"], 24);
    assert!(preview["detail"]["partners"][0]["ring"].is_null());
    let mut evo = hud(62);
    evo.skill_evolution = Some(uma_vision::ObservedSkillEvolution {
        has_unreadable_row: true,
        modal_skill_labels: vec!["private_label".into()],
        ..Default::default()
    });
    feed(&e, SceneId::SystemModal, None, evo);
    let report = e.export_diagnostics();
    let details = &report["career"]["current"]["page"]["last_evolution"];
    assert!(details["scrollbar"].is_null());
    assert_eq!(details["unreadable_row"], true);
    let text = report.to_string();
    for private in [
        "private_label",
        "private_ocr",
        "vector",
        "0.1234567",
        "0.654321",
        "account_id",
        "viewer_id",
    ] {
        assert!(!text.contains(private), "{private}");
    }
    feed(&e, SceneId::Training, None, hud(63));
    assert!(career(&e)["current"]["page"]["previews"][3].is_null());
}

/// An automatic stop invalidates the choice. The export must still show what was missing.
#[test]
fn the_failing_board_survives_resume_log_rotation_and_tracker_replacement_until_clear() {
    let dir = Temp::new();
    let e = dir.engine();
    e.attach_device(Arc::new(resume::Accepting), &dir.0.join("ledger.jsonl"))
        .unwrap();
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    feed(&e, SceneId::CultivationLobby, None, hud(62));
    sweep(&e);
    {
        let mut rt = e.runtime.lock().unwrap();
        let r = &mut rt.vision_tracker.uaf.reading;
        r.reread = true;
        r.missing = ["blue_factors", "friend_stage", "tournament_wins_lost"]
            .map(|code| crate::follow::FollowMissing {
                code: code.into(),
                slot: None,
                blocking: true,
            })
            .to_vec();
    }
    let snap = e.snapshot();
    let frame = Frame {
        frame_id: 1,
        captured_at_ms: 15,
        width: 90,
        height: 160,
        format: PixelFormat::Rgba8,
        bytes: vec![0; 90 * 160 * 4].into(),
    };
    let dispatch = DispatchFrame {
        controls: &Default::default(),
        receipt: None,
        account: Some("private_id"),
        raw_frame: &frame,
        game: snap.game.as_ref(),
        screen: ScreenSnapshot {
            frame_id: 1,
            scene: SceneId::Training,
            confidence: 1.,
            stable: true,
        },
        scene_subpage: None,
        daily_obs: None,
        flow_input: &Default::default(),
        cfg: &AppConfig::default(),
        run_st: snap.run_status,
        now_ms: 15,
        started: std::time::Instant::now(),
    };
    let stop = ActionIntent::Stop {
        reason: "uaf_input_incomplete:blue_factors,friend_stage,tournament_wins".into(),
    };
    e.runtime_bridge()
        .finish_frame(dispatch, FrameOutcome::simple(None, stop, None), false);
    assert!(matches!(e.snapshot().run_status, SessionRunStatus::Paused { .. }));
    for i in 0..300 {
        if i % 100 == 0 {
            e.diagnostic_events();
        }
        feed(&e, SceneId::CultivationLobby, None, hud(62));
    }
    let rotated = e.export_diagnostics();
    assert_eq!(rotated["events"].as_array().unwrap().len(), 256);
    assert!(rotated["evicted_events"].as_u64().unwrap() >= 45);
    assert!(!rotated.to_string().contains("private_id"));
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    e.try_set_run_status(SessionRunStatus::paused("User paused")).unwrap();
    e.reset_capture_instance(&AppConfig::default());
    feed(&e, SceneId::CultivationLobby, None, hud(71));
    let report = career(&e);
    assert_eq!(report["current"]["turn"], 71);
    assert_eq!(report["run_first_hud"]["turn"], 71);
    assert_eq!(report["first_hud"]["turn"], 62);
    let pause = &report["last_pause"];
    assert_eq!(pause["reason_code"], "uaf_input_incomplete");
    assert_eq!(pause["turn"], 62);
    assert_eq!(pause["reading"]["read_again"], true);
    assert_eq!(pause["reading"]["board"]["swept_mask"], 31);
    assert_eq!(pause["reading"]["missing"][2]["code"], "tournament_wins_lost");
    assert_eq!(report["current"]["missing"], json!([]));
    e.clear_diagnostic_events();
    let cleared = e.export_diagnostics();
    assert_eq!(cleared["events"], json!([]));
    assert_eq!(cleared["evicted_events"], 0);
    assert_eq!(cleared["career"]["timeline"], json!([]));
    assert!(cleared["career"]["first_check"].is_null() && cleared["career"]["last_pause"].is_null());
    assert_eq!(cleared["career"]["current"]["turn"], 71);
}
