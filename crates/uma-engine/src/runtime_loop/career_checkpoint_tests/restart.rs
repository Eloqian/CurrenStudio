//! A closed program knows what a running one knows: the same career with and without a restart.
use super::*;
use crate::SessionRunStatus;
use crate::flow::TurnOption;
use crate::vision_uaf_state::{PendingUafActionKind, VisionUafHistory};
use uma_core::{ActionIntent, ConsumableKind, UafSportColor::{Blue, Red}};

const TRAIN: &str = "turn-1-action-0";

/// Turn 1 with every training read.
fn first_turn(dir: &Temp, sick: bool) -> EngineService {
    let e = dir.engine();
    feed(&e, SceneId::PrepConfirm, None, prep());
    let lobby = || ObservedControls { illness: Some(sick), ..hud(1) };
    feed(&e, SceneId::CultivationLobby, None, lobby());
    {
        let mut rt = e.runtime.lock().unwrap();
        let v = &mut rt.vision_tracker;
        v.card_bonds = [24, 27, 27, 39, 36, 17, 0, 14, 8].map(Some);
        v.max_vital = Some(104);
        v.zhong_ma_blue = Some([3, 1, 4, 2, 0]);
        v.uaf.history.training_colors = [Blue, Red, Blue, Red, Red].map(Some);
        v.uaf.history.tile_level_gains = [Some(4); 5];
    }
    sweep(&e);
    feed(&e, SceneId::CultivationLobby, None, lobby());
    e
}

fn act(e: &EngineService, reason: &str, train: i32) {
    let intent = if train == 0 {
        ActionIntent::ConsumableTap {
            x: 1, y: 2, consumable: ConsumableKind::CommitTraining, action_key: TRAIN.into(), reason: TRAIN.into(),
        }
    } else {
        ActionIntent::Tap { x: 1, y: 2, reason: reason.into() }
    };
    let options = [TurnOption { train, target: (1, 2), visual_score: None, consumes: None }];
    let game = e.snapshot().game.unwrap();
    e.runtime.lock().unwrap().note_turn_action(&game, &intent, &options);
}

/// What the next lobby finds in memory. The page itself shows the uses of the consultation.
fn known(e: &EngineService) -> (VisionUafHistory, crate::vision_career::PartnerBonds, Option<u16>, Vec<&'static str>) {
    let rt = e.runtime.lock().unwrap();
    let v = &rt.vision_tracker;
    let mut history = v.uaf.history.clone();
    history.consultations_remaining = None;
    let mut missing = history.build_input(
        v.bundle.as_ref().unwrap(), v.build_rule_turn(), &v.deck_slots, &v.card_bonds, v.zhong_ma_blue, None,
    ).unconfirmed_for_shared();
    missing.retain(|name| !matches!(*name, "conditions" | "training_preview" | "uaf_sport_levels"));
    (history, v.card_bonds, v.max_vital, missing)
}

fn saved(dir: &Temp) -> serde_json::Value {
    serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap()
}

#[test]
fn a_program_closed_right_after_the_tap_knows_the_next_turn_like_one_that_ran_on() {
    let race = crate::vision_race::CONFIRM_REGISTRATION;
    for (name, reason, train, sick, trained) in [
        ("training", "", 0, false, Some(false)),
        ("rest", "select turn option", 6, false, Some(true)),
        ("outing", "select turn option", 7, false, Some(true)),
        ("infirmary", "visit infirmary", 9, true, Some(true)),
        ("race", race, 9, false, Some(true)),
        ("nothing sent", "enter training for vision sweep", 9, false, None),
    ] {
        let [ran_on, restarted, delayed] = [None, Some(false), Some(true)].map(|restart| {
            let dir = Temp::new();
            let mut e = first_turn(&dir, sick);
            act(&e, reason, train);
            if let Some(blank) = restart {
                drop(e);
                e = dir.engine();
                if blank {
                    let mut partial = hud(1);
                    partial.hud_turn.as_mut().unwrap().five_status = [None; 5];
                    feed(&e, SceneId::Training, None, partial);
                }
            }
            feed(&e, SceneId::CultivationLobby, None, hud(2));
            assert!(saved(&dir)["uaf_history"].get("pending_action").is_none(), "{name}: only for its own turn");
            known(&e)
        });
        assert_eq!(ran_on, restarted, "{name}");
        assert_eq!(ran_on, delayed, "the date must advance only once for {name}");
        assert_eq!(restarted.0.last_turn_not_train, trained, "{name}");
        assert_eq!(restarted.1, [24, 27, 27, 39, 36, 17, 0, 14, 8].map(Some), "{name}");
        if trained.is_some() {
            assert_eq!(restarted.3, Vec::<&str>::new(), "{name}");
        }
    }
}

/// A lobby that prints the level totals, each colour raised by this much since turn 1.
fn totals(turn: u16, raised: [Option<u16>; 3]) -> ObservedControls {
    let mut page = hud(turn);
    page.uaf.lobby = Some(uma_vision::UafLobbyObservation {
        color_totals: raised.map(|n| n.map(|n| 5 + n)), ..Default::default()
    });
    page
}

#[test]
fn an_action_the_new_totals_contradict_was_not_made() {
    // Blue trains slots 0 and 2, each for 4 levels.
    for (reason, train, raised, made) in [
        ("select turn option", 6, [0, 0, 0], true),
        ("select turn option", 6, [0, 12, 0], false),
        (crate::vision_race::CONFIRM_REGISTRATION, 9, [8, 0, 0], false),
        ("", 0, [8, 0, 0], true),
        ("", 0, [0, 0, 0], false),
        (crate::scenarios::uaf::PICK_FRIEND, 9, [5, 5, 5], true),
        (crate::scenarios::uaf::PICK_FRIEND, 9, [0, 0, 0], false),
    ] {
        for first in [None, Some(totals(2, [None, None, Some(raised[2])]))] {
            let dir = Temp::new();
            let e = first_turn(&dir, false);
            act(&e, reason, train);
            let sent = e.runtime.lock().unwrap().vision_tracker.uaf.history.clone();
            drop(e);
            let e = dir.engine();
            // The date can be readable before the numbers are.
            feed(&e, SceneId::EventChoice, None, hud(2));
            if let Some(page) = first {
                feed(&e, SceneId::CultivationLobby, None, page);
            }
            feed(&e, SceneId::CultivationLobby, None, totals(2, raised.map(Some)));
            let name = format!("{reason} {train} {raised:?}");
            let (history, bonds, ..) = known(&e);
            assert_eq!(history.last_turn_not_train.is_some(), made, "{name}");
            if made {
                continue;
            }
            assert_eq!((history.sport_levels, history.non_race_turns), (sent.sport_levels, 0), "{name}");
            assert_ne!(history.friend_outings_used, Some(1), "{name}");
            // Totals that are still the old ones show that no level rose.
            assert_eq!(history.level_drift_dirty, raised != [0; 3], "{name}: whether the overview has to be read");
            assert_eq!(bonds[7], Some(14), "{name}");
        }
    }
}

#[test]
fn the_first_page_after_a_restart_may_be_the_training() {
    let dir = Temp::new();
    let e = first_turn(&dir, false);
    act(&e, "", 0);
    drop(e);
    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(2));
    let (history, ..) = known(&e);
    assert_eq!(history.last_turn_not_train, Some(false));
    assert_eq!((history.sport_levels[0], history.sport_levels[2], history.sport_levels[1]), (Some(5), Some(5), Some(1)));
}

#[test]
fn a_turn_that_is_still_open_drops_a_choice_and_leaves_a_training_to_the_ledger() {
    for (scene, train, kept) in [
        (SceneId::CultivationLobby, 6, false),
        (SceneId::Training, 6, false),
        // The game still plays the turn out.
        (SceneId::EventChoice, 6, true),
        (SceneId::CultivationLobby, 0, true),
    ] {
        let dir = Temp::new();
        let e = first_turn(&dir, false);
        act(&e, "select turn option", train);
        drop(e);
        let e = dir.engine();
        feed(&e, scene, None, hud(1));
        assert_eq!(e.runtime.lock().unwrap().vision_tracker.uaf.history.pending_action.is_some(), kept, "{scene:?} {train}");
    }
    let dir = Temp::new();
    let e = first_turn(&dir, false);
    act(&e, "", 0);
    drop(e);
    let attach = || {
        let e = dir.engine();
        e.attach_device(Arc::new(resume::Accepting), &dir.0.join("ledger.jsonl")).unwrap();
        e
    };
    resume::dispatch(&attach(), ConsumableKind::CommitTraining, TRAIN);
    let e = attach();
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    assert!(resume::pending(&e));
    // The lobby still offers the turn, so the tap never landed.
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    assert!(!resume::pending(&e));
    assert!(e.runtime.lock().unwrap().vision_tracker.uaf.history.pending_action.is_none());
    assert!(saved(&dir)["uaf_history"].get("pending_action").is_none());
}

#[test]
fn a_registration_the_game_did_not_take_is_dropped_by_the_lobby_of_the_same_turn() {
    let dir = Temp::new();
    let e = first_turn(&dir, false);
    act(&e, crate::vision_race::CONFIRM_REGISTRATION, 9);
    feed(&e, SceneId::RaceEntry, None, Default::default());
    assert!(saved(&dir)["uaf_history"].get("pending_action").is_some());
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    assert!(saved(&dir)["uaf_history"].get("pending_action").is_none());
}

/// Pause, another mode or a lost connection right after the tap. The player can act as well then.
#[test]
fn a_choice_sent_before_a_pause_counts_when_the_next_totals_agree() {
    // Blue trains slots 0 and 2, each for 4 levels.
    for (reason, train, raised, made) in [
        ("select turn option", 6, [0, 0, 0], true),
        ("select turn option", 6, [8, 0, 0], false),
        ("select turn option", 7, [0, 0, 0], true),
        (crate::vision_race::CONFIRM_REGISTRATION, 9, [0, 0, 0], true),
        (crate::scenarios::uaf::PICK_FRIEND, 9, [5, 5, 5], true),
        (crate::scenarios::uaf::PICK_FRIEND, 9, [0, 0, 0], false),
        ("", 0, [8, 0, 0], true),
    ] {
        for restart in [false, true] {
            let name = format!("{reason} {train} {raised:?} {restart}");
            let dir = Temp::new();
            let mut e = first_turn(&dir, false);
            act(&e, reason, train);
            e.runtime.lock().unwrap().invalidate_selections();
            assert!(saved(&dir)["uaf_history"].get("pending_action").is_some(), "{name}");
            if restart {
                drop(e);
                e = dir.engine();
            }
            feed(&e, SceneId::CultivationLobby, None, totals(2, raised.map(Some)));
            let history = known(&e).0;
            assert_eq!(history.last_turn_not_train.is_some(), made, "{name}");
            // Levels that stayed the same prove that she did not come along either.
            let used = match raised { [5, 5, 5] => Some(1), [0, 0, 0] => Some(0), _ if made => Some(0), _ => None };
            assert_eq!(history.friend_outings_used, used, "{name}");
        }
    }
}

/// An outing was sent, and the program was closed. The next page has a date but no totals, so
/// the outing is not confirmed yet when the program is closed once more.
#[test]
fn an_action_waits_for_the_totals_over_any_number_of_restarts() {
    for restarts in [0, 1, 2] {
        for went in [false, true] {
            let name = format!("{restarts} {went}");
            let dir = Temp::new();
            let e = first_turn(&dir, false);
            {
                let mut rt = e.runtime.lock().unwrap();
                let history = &mut rt.vision_tracker.uaf.history;
                (history.friend_stage, history.friend_outings_used) = (Some(2), Some(3));
            }
            act(&e, crate::scenarios::uaf::PICK_FRIEND, 9);
            drop(e);
            let mut e = dir.engine();
            feed(&e, SceneId::EventChoice, None, hud(2));
            for _ in 0..restarts {
                drop(e);
                e = dir.engine();
                feed(&e, SceneId::EventChoice, None, hud(2));
            }
            feed(&e, SceneId::CultivationLobby, None, totals(2, [Some(if went { 5 } else { 0 }); 3]));
            let history = known(&e).0;
            assert_eq!(history.friend_outings_used, Some(if went { 4 } else { 3 }), "{name}");
            assert!(saved(&dir).get("before_action").is_none(), "{name}");
        }
    }
}

/// The list or two totals have settled her part of the turn before, and one total is still unread.
#[test]
fn what_a_turn_has_shown_about_her_outlasts_a_restart() {
    for by_list in [true, false] {
        for restart in [false, true] {
            for next_turn in [false, true] {
                let name = format!("{by_list} {restart} {next_turn}");
                let dir = Temp::new();
                let mut e = first_turn(&dir, false);
                feed(&e, SceneId::CultivationLobby, None, totals(35, [Some(155); 3]));
                {
                    let mut rt = e.runtime.lock().unwrap();
                    rt.vision_tracker.deck_slots[0].as_mut().unwrap().card_id = Some(30188);
                    let history = &mut rt.vision_tracker.uaf.history;
                    (history.friend_stage, history.friend_outings_used) = (Some(2), Some(3));
                }
                let (reason, train, raised, used) = if by_list { ("select turn option", 6, 155, 3) }
                    else { (crate::scenarios::uaf::PICK_FRIEND, 9, 160, 4) };
                act(&e, reason, train);
                e.runtime.lock().unwrap().invalidate_selections();
                feed(&e, SceneId::CultivationLobby, None, totals(36, [Some(raised), Some(raised), None]));
                if by_list {
                    let mut list = hud(36);
                    list.outing = uma_vision::ObservedOutingModal { friend_done: Some(3), friend_listed: Some(true), ..Default::default() };
                    feed(&e, SceneId::Outing, None, list);
                }
                let known = |e: &EngineService, turn| {
                    let rt = e.runtime.lock().unwrap();
                    (rt.vision_tracker.uaf.history.friend_outings_used, rt.vision_tracker.friend_unproven(turn))
                };
                assert_eq!(known(&e, 36), (Some(used), false), "{name}");
                if next_turn {
                    act(&e, "select turn option", 6);
                    e.runtime.lock().unwrap().invalidate_selections();
                }
                if restart {
                    drop(e);
                    e = dir.engine();
                }
                // Neither page shows a total that could settle it anew.
                let turn = if next_turn { 37 } else { 36 };
                feed(&e, SceneId::CultivationLobby, None, totals(turn, [None; 3]));
                assert_eq!(known(&e, turn).0, Some(used), "{name}");
                assert!(next_turn || !known(&e, turn).1, "{name}");
            }
        }
    }
}

/// The same, but the player goes on without the program before any total was read.
#[test]
fn an_action_that_was_never_confirmed_is_a_turn_nobody_saw() {
    let dir = Temp::new();
    let e = first_turn(&dir, false);
    {
        let mut rt = e.runtime.lock().unwrap();
        let history = &mut rt.vision_tracker.uaf.history;
        (history.friend_stage, history.friend_outings_used) = (Some(2), Some(3));
    }
    act(&e, crate::scenarios::uaf::PICK_FRIEND, 9);
    drop(e);
    let e = dir.engine();
    feed(&e, SceneId::EventChoice, None, hud(2));
    drop(e);
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, totals(4, [None; 3]));
    assert_eq!(known(&e).0.friend_outings_used, None);
    // The outing was not taken. Levels as they were before it are no other career.
    feed(&e, SceneId::CultivationLobby, None, totals(4, [Some(0); 3]));
    assert!(e.runtime.lock().unwrap().vision_tracker.uaf.history.needs_overview_peek(4));
    let mut page = hud(4);
    page.uaf.overview = Some(uma_vision::UafSportOverviewObservation {
        visible: true, color_totals: [Some(5); 3], sport_levels: [Some(1); 15], ..Default::default()
    });
    feed(&e, SceneId::UafSportOverview, None, page);
    let history = known(&e).0;
    assert_eq!((history.friend_stage, history.friend_outings_used), (Some(2), Some(3)));
}

/// The fourth outing was sent on the last turn before the camp. The camp turn after it shows
/// a date only, and the next one shows the levels.
#[test]
fn an_unconfirmed_outing_stays_unconfirmed_when_the_next_turns_allow_none() {
    for restart in [false, true] {
        for went in [false, true] {
            let dir = Temp::new();
            let mut e = first_turn(&dir, false);
            feed(&e, SceneId::CultivationLobby, None, hud(36));
            {
                let mut rt = e.runtime.lock().unwrap();
                let history = &mut rt.vision_tracker.uaf.history;
                history.apply_sport_levels(36, [Some(32); 15], true);
                history.confirm_levels(36, [Some(160); 3]);
                (history.friend_stage, history.friend_outings_used) = (Some(2), Some(3));
            }
            act(&e, crate::scenarios::uaf::PICK_FRIEND, 9);
            e.runtime.lock().unwrap().invalidate_selections();
            feed(&e, SceneId::EventChoice, None, hud(37));
            if restart {
                drop(e);
                e = dir.engine();
            }
            let level = if went { 33 } else { 32 };
            feed(&e, SceneId::CultivationLobby, None, hud(38));
            let mut page = hud(38);
            page.uaf.overview = Some(uma_vision::UafSportOverviewObservation {
                visible: true, color_totals: [Some(5 * u16::from(level)); 3], sport_levels: [Some(level); 15], ..Default::default()
            });
            feed(&e, SceneId::UafSportOverview, None, page);
            assert_eq!(known(&e).0.friend_outings_used, Some(if went { 4 } else { 3 }), "{restart} {went}");
        }
    }
}

/// The game still plays the turn out when the program comes back.
#[test]
fn a_restart_within_the_turn_does_not_make_the_choice_certain() {
    for (raised, used) in [([5; 3], Some(4)), ([0; 3], Some(3)), ([8, 0, 0], None)] {
        let dir = Temp::new();
        let e = first_turn(&dir, false);
        {
            let mut rt = e.runtime.lock().unwrap();
            let history = &mut rt.vision_tracker.uaf.history;
            (history.friend_stage, history.friend_outings_used) = (Some(2), Some(3));
        }
        act(&e, crate::scenarios::uaf::PICK_FRIEND, 9);
        e.runtime.lock().unwrap().invalidate_selections();
        drop(e);
        let e = dir.engine();
        feed(&e, SceneId::EventChoice, None, hud(1));
        feed(&e, SceneId::CultivationLobby, None, totals(2, raised.map(Some)));
        assert_eq!(known(&e).0.friend_outings_used, used, "{raised:?}");
    }
}

#[test]
fn a_file_without_the_action_still_brings_the_bonds_into_the_next_turn() {
    let dir = Temp::new();
    drop(first_turn(&dir, false));
    assert!(saved(&dir)["uaf_history"].get("pending_action").is_none());
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, hud(2));
    let (history, bonds, max_vital, missing) = known(&e);
    assert_eq!((bonds[6], bonds[7], max_vital), (Some(0), Some(14), Some(104)));
    assert_eq!(history.last_turn_not_train, None);
    assert!(missing.contains(&"previous_turn_action") && !missing.contains(&"npc_bonds"), "{missing:?}");
}

#[test]
fn an_action_of_another_turn_is_never_written() {
    let dir = Temp::new();
    let e = first_turn(&dir, false);
    let game = e.snapshot().game.unwrap();
    let mut rt = e.runtime.lock().unwrap();
    rt.vision_tracker.uaf.history.pending_action =
        Some(crate::vision_uaf_state::PendingUafAction { turn1: 5, kind: PendingUafActionKind::Rest });
    rt.persist_reviewed_career(&game);
    assert!(saved(&dir)["uaf_history"].get("pending_action").is_none());
}
