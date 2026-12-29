use super::*;
use crate::vision_uaf_state::UafRaceResult;

fn resume(dir: &Temp) -> EngineService {
    let e = EngineService::new(AppConfig::default());
    e.set_vision_checkpoint_dir(&dir.0);
    e
}

#[test]
fn pending_uaf_result_is_consumed_once_by_the_next_hud_and_retracted_by_a_retry() {
    for retry in [false, true] {
        let dir = Temp::new();
        let e = resume(&dir);
        feed(&e, SceneId::PrepConfirm, None, prep());
        feed(&e, SceneId::CultivationLobby, None, hud(16));
        let game = e.snapshot().game.unwrap();
        let receipt = UafRaceResult {
            turn: 16,
            entry: Some((1019, Some(uma_vision::ObservedRaceGrade::G1))),
            rank: 2,
        };
        {
            let mut rt = e.runtime.lock().unwrap();
            rt.vision_race.restore_uaf_finish(&game, receipt);
            rt.persist_reviewed_career(&game);
        }
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
        assert_eq!(saved["uaf_finish"]["rank"], 2);
        drop(e);
        if retry {
            let first_restart = resume(&dir);
            feed(&first_restart, SceneId::RaceEntry, None, ObservedControls::default());
            let saved: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
            assert!(saved.get("uaf_finish").is_none());
            assert!(saved.get("uaf_history").is_some());
        }
        let next = resume(&dir);
        feed(&next, SceneId::CultivationLobby, None, hud(17));
        feed(&next, SceneId::CultivationLobby, None, hud(17));
        let rt = next.runtime.lock().unwrap();
        let history = &rt.vision_tracker.uaf.history;
        assert_eq!(history.races.get(&16).copied(), (!retry).then_some(receipt));
        assert_eq!(history.races.len(), usize::from(!retry));
    }
}

#[test]
fn a_restarted_hud_must_match_the_saved_date_and_stats() {
    for (turn, stat, valid) in [(24, 180 - 51, false), (24, 180 + 400, true), (25, 180 + 15, true), (23, 180, false)] {
        let dir = Temp::new();
        save(&dir, 24);
        let engine = resume(&dir);
        let mut controls = hud(turn);
        let live = controls.hud_turn.as_mut().unwrap();
        live.five_status[0] = Some(stat);
        feed(&engine, SceneId::CultivationLobby, None, controls);
        let rt = engine.runtime.lock().unwrap();
        assert_eq!(rt.vision_tracker.uma_id, valid.then_some(100201), "{turn} {stat}");
        assert_eq!(dir.file().exists(), valid);
    }
}

#[test]
fn inherited_blue_factors_follow_the_current_pair_through_launch_and_checkpoint() {
    use SceneId::*;
    let dir = Temp::new();
    let e = dir.engine();
    let factors = |engine: &EngineService| engine.runtime.lock().unwrap().vision_tracker.zhong_ma_blue;
    let pair = |blue| ObservedControls { prep_legacy_blue: Some(blue), ..Default::default() };
    let selected = [3, 1, 4, 2, 0];
    feed(&e, PrepLegacy, None, pair([2, 6, 9, 0, 0]));
    feed(&e, PrepDeck, None, Default::default());
    assert_eq!(factors(&e), Some([2, 6, 9, 0, 0]));
    feed(&e, PrepTrainee, None, Default::default());
    assert_eq!(factors(&e), None);
    feed(&e, PrepLegacy, None, pair(selected));
    feed(&e, PrepLegacy, None, Default::default());
    assert_eq!(factors(&e), Some(selected), "the page fades after its bubbles");
    let run = e.snapshot().game.unwrap().identity.run_id;
    for (scene, controls) in [
        (PrepDeck, Default::default()), (PrepConfirm, prep()),
        (StaminaRecovery, Default::default()), (SystemModal, Default::default()),
        (PrepConfirm, prep()), (CareerPlayback, Default::default()), (CultivationLobby, hud(1)),
    ] {
        feed(&e, scene, None, controls);
        assert_eq!(e.snapshot().game.unwrap().identity.run_id, run);
        assert_eq!(factors(&e), Some(selected), "{scene:?}");
    }
    drop(e);
    let e = dir.engine();
    feed(&e, CultivationLobby, None, hud(1));
    assert_eq!(factors(&e), Some(selected));
    e.try_set_run_status(crate::SessionRunStatus::Running).unwrap();
    feed(&e, CultivationLobby, None, hud(1));
    assert_eq!(factors(&e), Some(selected));
    feed(&e, PrepScenario, None, Default::default());
    assert_eq!(factors(&e), None);
}

fn migrate_and_restore(raw: &[u8], mode: &str, next_turn: bool) {
    use uma_core::{ScenarioKind, UafSearchProfile};
    let mut old = serde_json::json!(AppConfig::default());
    old["scenario_extras"]["uaf_model"] = mode.into();
    let config: AppConfig = serde_json::from_value(old).unwrap();
    let expected = if mode == "shared_r82_search" { UafSearchProfile::Full } else { UafSearchProfile::Fast };
    assert_eq!(config.scenario_extras.uaf_model, expected);

    // Never open the actual checkpoint for writing. The store owns only this copy.
    let dir = Temp::new();
    fs::write(dir.file(), raw).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(raw).unwrap();
    let engine = EngineService::new(config);
    engine.set_vision_checkpoint_dir(&dir.0);
    let mut rt = engine.runtime.lock().unwrap();
    let turn: u16 = serde_json::from_value(saved["last_turn"].clone()).unwrap();
    let mut controls = ObservedControls::default();
    let tracker = &mut rt.vision_tracker;
    let id = saved["instance_id"].as_str().unwrap();
    let scene = SceneId::Training;
    assert!(tracker.restore_checkpoint(id, ScenarioKind::Uaf, scene, &controls).is_none());
    assert!(tracker.uma_id.is_none());
    controls.hud_turn = Some(VisionTurnObservation {
        turn: Some(turn + u16::from(next_turn)),
        five_status: serde_json::from_value(saved["hud_stats"].clone()).unwrap(),

        ..Default::default()
    });
    assert!(tracker.restore_checkpoint(id, ScenarioKind::Uaf, scene, &controls).is_some());
    assert!(serde_json::json!(tracker.uma_id) == saved["uma_id"]);
    assert_eq!(serde_json::json!(&tracker.card_bonds[..8]), saved["card_bonds"]);
    assert_eq!(serde_json::json!(tracker.card_bonds[8]), saved["ryoka_npc_bond"]);
    assert!(serde_json::json!(tracker.zhong_ma_blue) == saved["zhong_ma_blue"]);
    for (slot, before) in tracker.deck_slots.iter().zip(saved["deck_slots"].as_array().unwrap()) {
        let card = slot.as_ref().expect("known deck");
        assert!(serde_json::json!(card.card_id) == before["card_id"]);
        assert!(serde_json::json!(card.limit_break) == before["limit_break"]);
    }
    assert!(tracker.bundle.is_none());
    assert!(tracker.restore_checkpoint(id, ScenarioKind::Uaf, scene, &controls).is_none());
}

#[test]
fn an_r82_career_resumes_on_a_matching_hud_after_switching_to_r83() {
    let dir = Temp::new();
    save(&dir, 12);
    let raw = fs::read(dir.file()).unwrap();
    for mode in ["shared_r82_search_fast", "shared_r82_search"] {
        for next_turn in [false, true] {
            migrate_and_restore(&raw, mode, next_turn);
        }
    }
}

#[test]
#[ignore = "requires a private, offline copy of an R8.2 checkpoint in CURREN_R82_CHECKPOINT"]
fn restore_an_offline_r82_checkpoint_with_the_new_profile() {
    let raw = fs::read(std::env::var_os("CURREN_R82_CHECKPOINT").expect("offline checkpoint")).unwrap();
    migrate_and_restore(&raw, "shared_r82_search_fast", false);
    migrate_and_restore(&raw, "shared_r82_search_fast", true);
}
