use super::*;
use crate::{StateCommitter, flow::TurnOption, runtime_tests::proposal};
use uma_core::{ScenarioKind, StateSource};
use uma_vision::{ObservedTileDetail, VisionTurnObservation};

struct Board {
    game: CommittedSnapshot,
    tracker: VisionCareerTracker,
    controls: ObservedControls,
    sweep: VisionTrainingSweeper,
}

impl Board {
    fn new(scenario: ScenarioKind) -> Self {
        let mut p = proposal("sweep");
        p.scenario = scenario;
        p.max_turn = scenario.max_turn();
        p.turn = 10;
        let game = StateCommitter::new("test", StateSource::Vision)
            .commit(p)
            .unwrap();
        let controls = ObservedControls {
            hud_turn: Some(VisionTurnObservation {
                turn: Some(game.turn),
                vital_pct: Some(80.0),
                five_status: [Some(250); 5],
                mood: Some(4),
                ..Default::default()
            }),
            illness: Some(false),
            turn_options: (0..5)
                .map(|train| TurnOption {
                    train,
                    target: (10 + train, 3),
                    visual_score: None,
                    consumes: None,
                })
                .collect(),
            ..Default::default()
        };
        let mut tracker = VisionCareerTracker::default();
        tracker.observe_frame(
            "test",
            game.identity.source_epoch,
            &game.identity.run_id,
            scenario,
            SceneId::CultivationLobby,
            &controls);
        Self {
            game,
            tracker,
            controls,
            sweep: VisionTrainingSweeper::default(),
        }
    }

    fn select(&mut self, slot: usize, skill: Option<u16>) {
        self.controls.selected_training = Some(slot as i32);
        self.controls.selected_tile_detail = Some(ObservedTileDetail {
            slot,
            stat_gains: [Some(10); 5],
            fail_rate: Some(0),
            skill_pt_gain: skill,
            ..Default::default()
        });
    }

    fn step(&mut self, ms: u64) -> SweepAction {
        let (act, _) = self.sweep.step(
            &self.game,
            SceneId::Training,
            ms,
            ms,
            &self.controls,
            &mut self.tracker,
            Default::default(),
        );
        if let SweepAction::Tap(intent) = &act {
            self.sweep.note_dispatched(ms, ms, &self.game, intent);
        }
        act
    }

    fn bundle(&self) -> &VisionTurnBundle {
        self.tracker.bundle.as_ref().unwrap()
    }
}

#[test]
fn incomplete_lobby_does_not_launch_or_age_the_training_preview() {
    let mut b = Board::new(ScenarioKind::Uaf);
    b.controls.training_entry = Some((21, 40));
    let lobby = |b: &mut Board, ms| {
        b.sweep.step(&b.game, SceneId::CultivationLobby, ms, ms, &b.controls, &mut b.tracker, Default::default()).0
    };
    b.tracker.bundle.as_mut().unwrap().lobby_vital_pct = None;
    assert!(matches!(lobby(&mut b, 0), SweepAction::Wait(_)));
    let turn = b.tracker.bundle.as_mut().unwrap();
    turn.lobby_vital_pct = Some(62.);
    turn.illness = None;
    for t in [1_200, 2_400, 3_600, 5_100] {
        assert!(matches!(lobby(&mut b, t), SweepAction::Wait(_)));
    }
    b.tracker.bundle.as_mut().unwrap().illness = Some(false);
    assert!(matches!(lobby(&mut b, 5_200), SweepAction::Tap(ActionIntent::Tap { x: 21, y: 40, .. })));
    b.select(1, Some(9));
    assert!(matches!(b.step(11_000), SweepAction::Tap(ActionIntent::Tap { .. })));
    assert_eq!(b.bundle().swept_mask, 0b10);
}

#[test]
fn unread_skill_gain_keeps_best_tile_revisitable() {
    let mut b = Board::new(ScenarioKind::Uaf);
    for i in 0..4 {
        b.select(i, Some(0));
        assert!(matches!(
            b.step(i as u64 + 1),
            SweepAction::Tap(ActionIntent::Tap { .. })
        ));
    }
    b.select(4, None);
    assert!(matches!(b.step(4_000), SweepAction::Wait(_)));
    assert_eq!(b.bundle().swept_mask, 0b1111);
    assert!(!b.bundle().sweep_complete);
    assert!(b.bundle().rule_tiles[4].is_none());
    b.select(4, Some(40));
    assert!(matches!(b.step(8_000), SweepAction::Done));
    assert_eq!(b.bundle().swept_mask, 0b11111);
    let turn = b.tracker.build_rule_turn();
    assert_eq!([0, 4].map(|slot| turn.trainings[slot].as_ref().unwrap().skill_points), [0, 40]);
}

#[test]
fn complementary_rewards_finish_only_the_selected_training() {
    let mut b = Board::new(ScenarioKind::Uaf);
    b.select(2, None);
    let first = b.controls.selected_tile_detail.as_mut().unwrap();
    first.facility_level = Some(3);
    first.stat_gains[1] = Some(0);
    let rev = b.bundle().input_rev;
    assert!(matches!(b.step(1), SweepAction::Wait(_)));
    assert_eq!((b.bundle().input_rev, b.bundle().swept_mask), (rev, 0));
    assert!(b.bundle().tiles[2].is_none() && b.bundle().rule_tiles[2].is_none());
    assert_eq!(b.tracker.permanent_levels[2], None);
    b.select(2, Some(0));
    b.controls.selected_tile_detail.as_mut().unwrap().stat_gains[1] = None;
    assert!(matches!(b.step(2), SweepAction::Tap(_)));
    let turn = b.bundle();
    assert_eq!((turn.swept_mask, turn.input_rev), (4, rev + 1));
    let tile = turn.rule_tiles[2].as_ref().unwrap();
    assert_eq!((tile.gains, tile.skill_points, tile.failure_rate), ([10, 0, 10, 10, 10], 0, Some(0)));
    assert_eq!(b.tracker.permanent_levels[2], Some(3));
    assert!(turn.preview_reads[2].is_none());
}

#[test]
fn another_training_or_board_and_late_frames_cannot_complete_a_preview() {
    for case in ["slot", "swap", "date", "run", "late", "same", "conflict", "people"] {
        let mut b = Board::new(ScenarioKind::Uaf);
        b.select(2, None);
        assert!(matches!(b.step(10), SweepAction::Wait(_)));
        b.select(if case == "slot" { 3 } else { 2 }, Some(5));
        let tile = b.controls.selected_tile_detail.as_mut().unwrap();
        tile.stat_gains[0] = None;
        let time = match case {
            "slot" => 11,
            "swap" => { b.tracker.refresh_uaf_board(); 11 }
            "date" => { b.controls.hud_turn.as_mut().unwrap().turn = Some(11); 11 }
            "run" => { b.game.identity.run_id = "another".into(); 11 }
            "late" => 9,
            "same" => 10,
            "conflict" => { tile.stat_gains[1] = Some(20); 11 }
            "people" => { tile.partners.push(Default::default()); 11 }
            _ => unreachable!(),
        };
        assert!(matches!(b.step(time), SweepAction::Wait(_)), "{case}");
        assert_eq!(b.bundle().swept_mask, 0, "{case}");
        if case == "conflict" {
            b.select(2, None);
            b.controls.selected_tile_detail.as_mut().unwrap().stat_gains[1] = Some(20);
            assert!(matches!(b.step(12), SweepAction::Tap(_)));
            assert_eq!(b.bundle().rule_tiles[2].as_ref().unwrap().gains[1], 20);
        }
    }
}

#[test]
fn preview_deadline_without_a_known_selection_taps_nothing_and_keeps_what_was_read() {
    let mut b = Board::new(ScenarioKind::Uaf);
    b.select(0, Some(0));
    assert!(matches!(
        b.step(1),
        SweepAction::Tap(ActionIntent::Tap { .. })
    ));
    b.select(1, None);
    b.controls.selected_training = None;
    assert!(matches!(b.step(1201), SweepAction::Wait(_)));
    assert!(matches!(b.step(5000), SweepAction::Wait(_)));
    for time in [1 + NO_PROGRESS_MS, 60_001] {
        assert!(matches!(b.step(time), SweepAction::Stuck));
        assert_eq!(b.sweep.pending_target_slot(), None);
        assert_eq!(b.bundle().swept_mask, 1);
    }
}

#[test]
fn preview_deadline_repeats_a_lost_tap_and_leaves_out_an_unread_training() {
    // Still on the first card, or on the second one with a value missing.
    for (selection, next, deferred) in [(0, 11, 0), (1, 12, 2)] {
        let mut b = Board::new(ScenarioKind::Uaf);
        b.select(0, Some(0));
        assert!(matches!(b.step(1), SweepAction::Tap(ActionIntent::Tap { x: 11, .. })));
        b.select(1, None);
        b.controls.selected_training = Some(selection);
        assert!(matches!(b.step(1201), SweepAction::Wait(_)));
        assert!(matches!(b.step(5000), SweepAction::Wait(_)));
        let expiry = if selection == 1 { 1201 } else { 1 } + NO_PROGRESS_MS;
        assert!(matches!(b.step(expiry), SweepAction::Tap(ActionIntent::Tap { x, .. }) if x == next));
        assert_eq!((b.bundle().swept_mask, b.bundle().target_mask, b.bundle().unread_mask), (1, 31, deferred));
    }
}

#[test]
fn out_of_range_selection_never_becomes_a_training_tile() {
    let mut b = Board::new(ScenarioKind::Uaf);
    b.controls.selected_training = Some(5);
    b.controls.turn_options.push(TurnOption {
        train: 5,
        target: (15, 3),
        visual_score: None,
        consumes: None,
    });
    assert!(matches!(b.step(1), SweepAction::Wait(_)));
    b.select(0, Some(1));
    b.controls.selected_training = Some(5);
    assert!(matches!(b.step(2), SweepAction::Wait(_)));
    assert_eq!(b.bundle().swept_mask, 0);
    assert!(!b.bundle().sweep_complete);

}

#[test]
fn first_verified_selection_renews_the_deadline_only_once() {
    let mut b = Board::new(ScenarioKind::Uaf);
    assert!(matches!(b.step(0), SweepAction::Wait(_)));
    b.select(0, None);
    assert!(matches!(b.step(4_000), SweepAction::Wait(_)));
    b.controls.selected_training = None;
    assert!(matches!(b.step(6_000), SweepAction::Wait(_)));
    b.select(0, None);
    assert!(matches!(b.step(8_999), SweepAction::Wait(_)));
    assert!(matches!(b.step(9_000), SweepAction::Tap(ActionIntent::Tap { x: 11, .. })));
    assert_eq!(b.bundle().swept_mask, 0);
}

#[test]
fn resumed_sweep_restarts_deadline_and_requires_a_fresh_selection() {
    for restart in [false, true] {
        let svc = crate::EngineService::new(Default::default());
        let mut b = Board::new(ScenarioKind::Uaf);
        svc.try_set_run_status(crate::SessionRunStatus::Running).unwrap();
        b.select(0, Some(0));
        b.step(1);
        b.controls.selected_training = None;
        assert!(matches!(b.step(5001), SweepAction::Stuck));
        svc.runtime.lock().unwrap().vision_sweeper = b.sweep;
        let stop = if restart {
            crate::SessionRunStatus::Idle
        } else {
            crate::SessionRunStatus::paused("expired")
        };
        svc.try_set_run_status(stop).unwrap();
        svc.try_set_run_status(crate::SessionRunStatus::Running).unwrap();
        b.sweep = std::mem::take(&mut svc.runtime.lock().unwrap().vision_sweeper);
        assert!(matches!(b.step(60_000), SweepAction::Wait(_)));
        b.select(1, Some(5));
        assert!(matches!(b.step(60_001), SweepAction::Tap(ActionIntent::Tap { x: 12, .. })));
    }
}

#[test]
fn a_false_group_badge_on_ryoka_does_not_hold_the_sweep_for_a_ring() {
    let mut b = Board::new(ScenarioKind::Uaf);
    let cards = [30137, 30173, 30010, 30178, 30183, 30187];
    b.tracker.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
        slot, card_id: Some(cards[slot]), limit_break: Some(4), live_vector: None,
    }));
    let index: uma_vision::CardSignatureIndex =
        serde_json::from_str(include_str!("../../../../resources/vision_refs/partner_portrait_signatures.json")).unwrap();
    let refs = crate::PartnerReferences { cards: Some(crate::runtime_tests::packaged_cards()), portraits: Some(&index), deck_seen: true };
    b.select(1, Some(9));
    b.controls.selected_tile_detail.as_mut().unwrap().partners.push(uma_vision::ObservedPartner {
        occupied: true, card_type: Some(6), bond_pct: Some(8), ring: None,
        portrait_vector: Some(index.entry_vectors(104).next().unwrap().to_vec()), ..Default::default()
    });
    let (_, recorded) = b.sweep.step(&b.game, SceneId::Training, 1, 1, &b.controls, &mut b.tracker, refs);
    assert!(recorded);
    assert_eq!(b.bundle().tiles[1].as_ref().unwrap().partners[0].npc_slot, Some(2));
    assert_eq!(b.tracker.card_bonds[8], Some(8));
}

#[test]
fn only_the_group_in_a_mixed_deck_needs_its_ring_even_with_an_unreadable_badge() {
    let mut b = Board::new(ScenarioKind::Uaf);
    let ids = [30137, 30188, 30010, 30178, 30183, 30187];
    b.tracker.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
        slot, card_id: Some(ids[slot]), limit_break: Some(4), live_vector: None,
    }));
    let index: uma_vision::CardSignatureIndex =
        serde_json::from_str(include_str!("../../../../resources/vision_refs/partner_portrait_signatures.json")).unwrap();
    let refs = crate::PartnerReferences { cards: Some(crate::runtime_tests::packaged_cards()), portraits: Some(&index), deck_seen: true };
    for (badge, expected) in [(Some(5), Some(1)), (Some(6), Some(0)), (None, None)] {
        let mut detail = uma_vision::ObservedTileDetail {
            partners: vec![uma_vision::ObservedPartner { occupied: true, card_type: badge, ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(refs.partners_unsettled(&b.tracker, &detail), expected == Some(0));
        refs.resolve_tile_partners(&b.tracker.deck_slots, &mut Default::default(), &mut detail);
        assert_eq!(detail.partners[0].deck_slot, expected);
    }
    for id in [30188, 30137, 30178, 102] {
        for badge in [None, Some(5), Some(6)] {
            let p = uma_vision::ObservedPartner {
                occupied: true, card_type: badge, bond_pct: Some(60), portrait_vector: Some(index.entry_vectors(id).next().unwrap().to_vec()),
                ..Default::default()
            };
            let detail = uma_vision::ObservedTileDetail { partners: vec![p], ..Default::default() };
            assert_eq!(refs.partners_unsettled(&b.tracker, &detail), id == 30137, "{id} {badge:?}");
        }
    }
}

/// The ring of a group card fades in after the numbers. The same page is looked at until it is there.
#[test]
fn a_group_card_whose_ring_is_not_settled_keeps_the_training_open() {
    let look = |first: u32, ring| {
        let mut b = Board::new(ScenarioKind::Uaf);
        b.tracker.deck_slots[0] = Some(uma_vision::ObservedDeckSlot { slot: 0, card_id: Some(first), limit_break: Some(4), live_vector: None });
        b.select(1, Some(9));
        b.controls.selected_tile_detail.as_mut().unwrap().partners = vec![uma_vision::ObservedPartner {
            occupied: true, card_type: Some(6), bond_pct: Some(40), ring, ..Default::default()
        }];
        let refs = crate::PartnerReferences { cards: Some(crate::runtime_tests::packaged_cards()), portraits: None, deck_seen: true };
        let (action, recorded) = b.sweep.step(&b.game, SceneId::Training, 1, 1, &b.controls, &mut b.tracker, refs);
        (matches!(action, SweepAction::Wait(_)), recorded, b.bundle().swept_mask)
    };
    assert_eq!(look(30137, None), (true, false, 0));
    for ring in [Some(true), Some(false)] {
        assert_eq!(look(30137, ring), (false, true, 0b10));
    }
    assert_eq!(look(30188, None), (false, true, 0b10), "no group in the deck");
}

/// An unreadable bond does not finish this training. The next picture
/// of the same selection can supply it without another tap.
#[test]
fn the_visible_scenario_friend_needs_her_current_bond() {
    let mut b = Board::new(ScenarioKind::Uaf);
    let ids = [30173, 30010, 30178, 30179, 30183, 30187];
    b.tracker.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
        slot, card_id: Some(ids[slot]), limit_break: Some(4), live_vector: None,
    }));
    b.tracker.card_bonds[8] = Some(0);
    let index: uma_vision::CardSignatureIndex =
        serde_json::from_str(include_str!("../../../../resources/vision_refs/partner_portrait_signatures.json")).unwrap();
    let refs = crate::PartnerReferences { cards: Some(crate::runtime_tests::packaged_cards()), portraits: Some(&index), deck_seen: true };
    b.select(2, Some(10));
    b.controls.selected_tile_detail.as_mut().unwrap().partners.push(uma_vision::ObservedPartner {
        occupied: true, portrait_vector: Some(index.entry_vectors(104).next().unwrap().to_vec()), ..Default::default()
    });
    let tile = b.controls.selected_tile_detail.as_mut().unwrap();
    tile.fail_rate = None;
    tile.partners[0].bond_pct = Some(18);
    assert!(!b.sweep.step(&b.game, SceneId::Training, 1, 1, &b.controls, &mut b.tracker, refs).1);
    let tile = b.controls.selected_tile_detail.as_mut().unwrap();
    tile.fail_rate = Some(0);
    tile.partners[0].bond_pct = None;
    for ms in [100, 200] {
        let (action, recorded) = b.sweep.step(&b.game, SceneId::Training, ms, ms, &b.controls, &mut b.tracker, refs);
        assert!(matches!(action, SweepAction::Wait(_)) && !recorded);
        assert_eq!(b.bundle().swept_mask, 0);
        assert_eq!(b.tracker.card_bonds[8], Some(0));
    }
    let tile = b.controls.selected_tile_detail.as_mut().unwrap();
    tile.partners[0].bond_pct = Some(8);
    tile.skill_pt_gain = None;
    let (_, recorded) = b.sweep.step(&b.game, SceneId::Training, 300, 300, &b.controls, &mut b.tracker, refs);
    assert!(recorded);
    assert_eq!(b.bundle().swept_mask, 1 << 2);
    assert_eq!(b.tracker.card_bonds[8], Some(8));
}

#[test]
fn a_confirmed_change_of_card_replaces_previews_even_when_the_counter_was_wrong() {
    use uma_core::UafSportColor::{Blue, Red};
    let mut b = Board::new(ScenarioKind::Uaf);
    let turn = b.game.turn;
    let show = |b: &mut Board, color, level| {
        b.controls.uaf.training = Some(uma_vision::UafTrainingObservation {
            training_colors: [Some(color); 5], consultations_remaining: Some(2),
            tile_sport_levels: [level; 5], ..Default::default()
        });
        b.tracker.observe_frame("test", b.game.identity.source_epoch, &b.game.identity.run_id,
            ScenarioKind::Uaf, SceneId::Training, &b.controls);
    };
    show(&mut b, Red, Some(12));
    b.select(0, Some(5));
    b.step(1);
    b.select(1, None);
    b.step(2);
    assert_eq!(b.bundle().swept_mask, 1);
    assert!(b.bundle().preview_reads[1].is_some());
    show(&mut b, Blue, None);
    assert_eq!(b.bundle().swept_mask, 1, "a flash does not replace a card");
    b.tracker.on_uaf_handoff(false);
    assert!(b.bundle().preview_reads[1].is_none());
    assert_eq!(b.bundle().swept_mask, 1);
    b.step(3);
    assert!(b.bundle().preview_reads[1].is_some());
    show(&mut b, Blue, Some(13));
    assert_eq!(b.bundle().turn, turn);
    assert_eq!(b.bundle().swept_mask, 0);
    assert!(b.bundle().tiles.iter().all(Option::is_none));
    assert!(b.bundle().preview_reads.iter().all(Option::is_none));
    b.select(1, Some(5));
    b.controls.selected_tile_detail.as_mut().unwrap().stat_gains[0] = None;
    assert!(matches!(b.step(4), SweepAction::Wait(_)));
}

#[test]
fn correcting_one_of_five_matching_cards_is_distinct_from_swapping_a_lone_card() {
    use uma_core::UafSportColor::{Blue, Red};
    let mut b = Board::new(ScenarioKind::Uaf);
    let show = |b: &mut Board, colors| {
        b.controls.uaf.training = Some(uma_vision::UafTrainingObservation {
            training_colors: colors, consultations_remaining: Some(2),
            tile_sport_levels: [Some(12); 5], ..Default::default()
        });
        b.tracker.observe_frame("test", b.game.identity.source_epoch, &b.game.identity.run_id,
            ScenarioKind::Uaf, SceneId::Training, &b.controls);
    };
    show(&mut b, [Some(Blue); 5]);
    b.select(0, Some(5));
    b.step(1);
    let corrected = [Blue, Blue, Blue, Red, Blue].map(Some);
    show(&mut b, corrected);
    assert_eq!(b.tracker.uaf.history.training_colors, corrected);
    assert_eq!(b.bundle().swept_mask, 1);
    b.tracker.on_uaf_handoff(false);
    show(&mut b, [Some(Blue); 5]);
    assert_eq!(b.tracker.uaf.history.training_colors, [Some(Blue); 5]);
    assert_eq!(b.bundle().swept_mask, 0);
}
