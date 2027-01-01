use super::*;
use uma_core::{ScenarioKind, SourceEpoch, UafSportColor::{Blue, Red, Yellow}};
use uma_vision::{ObservedTileDetail, UafLobbyObservation, UafTrainingObservation, VisionTurnObservation};

#[path = "played_tests/failure.rs"]
mod failure;
#[path = "played_tests/luck.rs"]
mod luck;

const GAINS: [u8; 5] = [5, 4, 6, 3, 7];

/// A career watched from its first turn, one picture at a time, as following does.
struct Watch(Played, VisionCareerTracker);

impl Watch {
    fn show(&mut self, scene: SceneId, controls: &ObservedControls) {
        let Self(played, tracker) = self;
        let run = tracker.resolve_run_id(SourceEpoch(1), ScenarioKind::Uaf, scene, controls.hud_turn.as_ref().and_then(|h| h.turn));
        played.end_turn(tracker, controls);
        tracker.observe_frame("test", SourceEpoch(1), &run, ScenarioKind::Uaf, scene, controls);
        played.begin_turn(tracker);
        played.note(tracker, scene, controls);
    }

    fn lobby(&mut self, turn: u16, speed: u16, color_totals: [Option<u16>; 3]) {
        let mut controls = hud(turn, speed);
        controls.uaf.lobby = Some(UafLobbyObservation { color_totals, ..Default::default() });
        self.show(SceneId::CultivationLobby, &controls);
    }

    /// Speed and stamina are blue, power is red, guts and wit are yellow.
    fn trainings(&mut self, turn: u16, last: usize) {
        for slot in (0..5).chain([last]) {
            let mut controls = hud(turn, 100);
            controls.selected_training = Some(slot as i32);
            controls.uaf.training = Some(UafTrainingObservation {
                training_colors: [Blue, Blue, Red, Yellow, Yellow].map(Some),
                tile_level_gains: GAINS.map(Some),
                ..Default::default()
            });
            self.show(SceneId::Training, &controls);
            self.1.record_swept_tile(slot, ObservedTileDetail {
                slot, stat_gains: [Some(10); 5], skill_pt_gain: Some(3), fail_rate: Some(0), ..Default::default()
            }, None, Default::default());
        }
    }

    /// The levels of blue, red and yellow and whether the last turn went by without a training.
    fn known(&self) -> (Vec<u8>, Option<bool>) {
        let history = &self.1.uaf.history;
        (history.sport_levels.iter().flatten().copied().collect(), history.last_turn_not_train)
    }
}

fn hud(turn: u16, speed: u16) -> ObservedControls {
    ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(turn), five_status: [Some(speed), Some(100), Some(100), Some(100), Some(100)], ..Default::default()
        }),
        ..Default::default()
    }
}

fn first_turn(last: usize) -> Watch {
    let mut watch = Watch(Played::default(), VisionCareerTracker::default());
    watch.lobby(1, 100, [Some(5); 3]);
    watch.trainings(1, last);
    watch
}

/// A date first seen on an event page. The later HUD includes both the
/// training and event gains. Two linked trainings can have identical level gains.
#[test]
fn the_delayed_stats_must_distinguish_the_training_for_luck() {
    use uma_core::{UafAction, UafConsultationKind};
    for (other_speed, joined) in [(30, true), (10, false)] {
        let mut watch = first_turn(0);
        let v = &mut watch.1;
        v.bundle.as_mut().unwrap().tiles[1].as_mut().unwrap().stat_gains[0] = Some(other_speed);
        let mut input = uma_brain::UafTurnInput { turn: 1, skill_pt: Some(120), ..Default::default() };
        input.state.training_colors = v.uaf.history.training_colors;
        input.state.consultations_remaining = v.uaf.history.consultations_remaining;
        let actual = UafAction::Train { consultation: UafConsultationKind::None, slot: 0 };
        let mut answer = crate::vision_uaf_reading::Decided::fixture(uma_core::SnapshotIdentity {
            instance_id: "test".into(), run_id: "first".into(), source_epoch: SourceEpoch(1), commit_seq: uma_core::CommitSeq(1),
        }, UafAction::Rest).decision;
        answer.forecast = Some(uma_brain::uaf_search::UafForecast { baseline: 3000., gains: vec![(actual, -30.), (UafAction::Rest, 0.)] });
        v.forecast(&input, "target", &answer);
        let mut event = hud(2, 110);
        event.hud_turn.as_mut().unwrap().five_status = [None; 5];
        watch.show(SceneId::EventChoice, &event);
        input.turn = 2;
        input.state.color_totals = [Some(14), Some(5), Some(5)];
        input.stats_disp = [110, 110, 110, 115, 115].map(Some);
        let mut page = hud(2, 110);
        page.hud_turn.as_mut().unwrap().five_status = input.stats_disp;
        page.uaf.lobby = Some(UafLobbyObservation { color_totals: input.state.color_totals, ..Default::default() });
        watch.show(SceneId::CultivationLobby, &page);
        let v = &mut watch.1;
        v.forecast(&input, "target", &answer);
        assert_eq!(v.log.luck[1].joined, joined);
        if joined { assert_eq!(v.log.luck[1].total, 30); }
    }
}

#[test]
fn the_totals_of_the_next_turn_prove_the_training_the_player_took() {
    let blue = vec![6, 5, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
    // Speed was the last page, and the blue total rose by both blue cards.
    let mut watch = first_turn(0);
    watch.lobby(2, 110, [Some(14), Some(5), Some(5)]);
    assert_eq!(watch.known(), (blue.clone(), Some(false)));
    // The tap on power was the last one seen, but only blue rose.
    let mut watch = first_turn(2);
    watch.lobby(2, 110, [Some(14), Some(5), Some(5)]);
    assert_eq!(watch.known(), (blue.clone(), Some(false)));
    // Nothing rose: the player went back and rested.
    let mut watch = first_turn(2);
    watch.lobby(1, 100, [Some(5); 3]);
    watch.lobby(2, 100, [Some(5); 3]);
    assert_eq!(watch.known(), (vec![1; 15], Some(true)));
    // The totals fade in after the date. Until then the last page counts.
    let mut watch = first_turn(2);
    watch.lobby(2, 110, [None; 3]);
    assert_eq!(watch.known().1, Some(false));
    watch.lobby(2, 110, [Some(5), Some(11), Some(5)]);
    assert_eq!(watch.known().0[5..10], [1, 1, 7, 1, 1]);
}

/// 26 December, turn 25: the levels and the outings with the friend had to be looked up again
/// after the tournament, although every turn had been watched.
#[test]
fn a_tournament_after_the_training_changes_nothing_about_it() {
    let mut watch = Watch(Played::default(), VisionCareerTracker::default());
    watch.lobby(23, 100, [Some(5); 3]);
    let history = &mut watch.1.uaf.history;
    history.apply_sport_levels(23, [Some(1); 15], true);
    (history.friend_stage, history.friend_outings_used) = (Some(2), Some(3));
    watch.trainings(23, 0);
    watch.lobby(24, 110, [Some(14), Some(5), Some(5)]);
    watch.trainings(24, 0);
    // The page of the results, and then the prizes in the stats.
    watch.1.uaf.history.win_history[0] = [[Some(true); 5]; 3];
    watch.lobby(25, 150, [Some(23), Some(5), Some(5)]);
    let history = &watch.1.uaf.history;
    assert_eq!((history.friend_outings_used, watch.known().0[..5].to_vec()), (Some(3), vec![11, 9, 1, 1, 1]));
    assert!(!history.needs_overview_peek(25));
}

#[test]
fn totals_nothing_explains_leave_the_turn_unknown() {
    let mut watch = first_turn(0);
    watch.lobby(2, 110, [Some(9), Some(9), Some(9)]);
    assert_eq!(watch.known().1, None);
    assert!(watch.1.uaf.history.needs_overview_peek(2));
    // Two turns at once are not explained by one action either.
    let mut watch = first_turn(0);
    watch.lobby(3, 110, [Some(14), Some(5), Some(5)]);
    assert_eq!(watch.known().1, None);
}

#[test]
fn the_flash_of_a_started_training_does_not_take_its_worth_away() {
    let mut watch = first_turn(4);
    watch.1.invalidate_current_turn_sweep();
    watch.1.uaf.history.tile_level_gains = [None; 5];
    watch.lobby(2, 110, [Some(5), Some(5), Some(15)]);
    assert_eq!(watch.known().0[10..], [1, 1, 1, 4, 8]);
}

#[test]
fn a_swap_to_a_capped_sport_keeps_the_new_board_through_the_flash() {
    for (level, total) in [(100u8, 351), (99, 344)] {
        let mut w = Watch(Played::default(), VisionCareerTracker::default());
        w.lobby(66, 100, [240 + u16::from(level), 300, 300].map(Some));
        let mut levels = [Some(60); 15];
        levels[1] = Some(level);
        w.1.uaf.history.apply_sport_levels(66, levels, true);
        let mut page = hud(66, 100);
        page.selected_training = Some(0);
        for (left, color, gain) in [(3, Red, Some(4)), (2, Blue, None)] {
            page.uaf.training = Some(UafTrainingObservation {
                consultations_remaining: Some(left), training_colors: [Blue, color, color, Yellow, Yellow].map(Some),
                tile_level_gains: [Some(5), gain, Some(6), Some(3), Some(7)], ..Default::default()
            });
            w.show(SceneId::Training, &page);
        }
        w.1.uaf.history.tile_level_gains = [None; 5];
        w.lobby(67, 110, [total, 300, 300].map(Some));
        if level == 100 {
            assert_eq!(w.known().0[..5], [65, 100, 66, 60, 60]);
            assert!(!w.1.uaf.history.needs_overview_peek(67));
        } else {
            assert!(w.1.uaf.history.needs_overview_peek(67), "only the discarded board explains +5");
        }
    }
}

/// 26 December, turns 10, 18, 21 and 36 of a career joined halfway: each colour rose by five.
#[test]
fn a_rise_of_one_in_every_sport_is_an_outing_with_the_friend_even_before_the_deck_is_known() {
    let mut watch = first_turn(0);
    watch.show(SceneId::Outing, &hud(1, 100));
    watch.lobby(2, 100, [Some(10); 3]);
    assert_eq!(watch.known(), (vec![2; 15], Some(true)));
    // Without the totals nobody is supposed to have come along.
    let mut watch = first_turn(0);
    watch.show(SceneId::Outing, &hud(1, 100));
    watch.lobby(2, 100, [None; 3]);
    assert_eq!(watch.known().0, vec![1; 15]);
}

/// The program had just sent a rest or an outing when the player switched to following.
#[test]
fn what_the_program_sent_before_the_player_took_over_is_the_first_answer() {
    let sent = |kind: Kind, trained: bool, totals: [Option<u16>; 3]| {
        let mut watch = Watch(Played::default(), VisionCareerTracker::default());
        watch.lobby(1, 100, [Some(5); 3]);
        if trained {
            watch.trainings(1, 2);
        }
        let history = &mut watch.1.uaf.history;
        (history.friend_stage, history.friend_outings_used) = (Some(2), Some(1));
        history.pending_action = Some(PendingUafAction { turn1: 1, kind });
        watch.1.on_uaf_handoff(false);
        watch.0 = Played::default();
        if trained {
            watch.trainings(1, 2);
        }
        watch.lobby(2, 110, totals);
        let history = &watch.1.uaf.history;
        (history.last_turn_not_train, history.friend_outings_used)
    };
    let outing = |friend| Kind::Outing { is_friend: Some(friend) };
    for unread in [[Some(5); 3], [None; 3]] {
        assert_eq!(sent(Kind::Rest, false, unread), (Some(true), Some(1)));
        assert_eq!(sent(outing(false), false, unread), (Some(true), Some(1)));
        assert_eq!(sent(Kind::RegisteredRace, false, unread), (Some(true), Some(1)));
    }
    assert_eq!(sent(outing(true), false, [Some(10); 3]), (Some(true), Some(2)));
    // The game did not take it, and the player trained power.
    assert_eq!(sent(Kind::Rest, true, [Some(5), Some(11), Some(5)]), (Some(false), Some(1)));
    // Nothing explains these totals, so the turn stays unknown.
    assert_eq!(sent(Kind::Rest, false, [Some(5), Some(11), Some(5)]), (None, None));
}

/// Turn 50 of a career recorded on 29 December. The blue levels on record were nine behind the
/// printed total, and the list had just shown three outings.
fn before_the_fourth_outing() -> Watch {
    three_outings_done_by(50)
}

fn three_outings_done_by(turn: u16) -> Watch {
    let mut watch = Watch(Played::default(), VisionCareerTracker::default());
    watch.lobby(turn, 100, [314, 283, 213].map(Some));
    watch.1.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
        slot, card_id: Some(if slot == 0 { 30188 } else { 30110 }), limit_break: Some(4), live_vector: None,
    }));
    let history = &mut watch.1.uaf.history;
    history.sport_levels = [56, 58, 80, 32, 79, 47, 69, 65, 49, 53, 35, 58, 43, 36, 41].map(Some);
    history.sport_level_last_turn = [Some(turn); 15];
    (history.levels_proved, history.level_drift_dirty) = (false, true);
    let mut list = hud(turn, 100);
    list.outing = uma_vision::ObservedOutingModal { friend_listed: Some(true), friend_done: Some(3), ..Default::default() };
    watch.show(SceneId::Outing, &list);
    watch
}

/// Every picture of the training page hid one total under an effect, but not the same one.
#[test]
fn totals_read_from_several_pictures_of_a_turn_confirm_the_outing_together() {
    let after = |pictures: &[[Option<u16>; 3]]| {
        let mut watch = before_the_fourth_outing();
        for &color_totals in pictures {
            let mut page = hud(51, 114);
            page.selected_training = Some(4);
            page.uaf.training = Some(UafTrainingObservation { color_totals, ..Default::default() });
            watch.show(SceneId::Training, &page);
        }
        let open = watch.1.uaf.before_restored_action.is_some();
        watch.show(SceneId::EventChoice, &hud(52, 136));
        (open, watch.1.uaf.history.friend_outings_used)
    };
    let (blue, red) = ([Some(319), None, Some(218)], [None, Some(288), Some(218)]);
    assert_eq!(after(&[blue, red]), (false, Some(4)));
    assert_eq!(after(&[red, red, blue]), (false, Some(4)));
    // The third total could still deny it.
    assert_eq!(after(&[red, red]), (true, Some(4)), "a training raises one colour only");
    let yellow = [None, None, Some(218)];
    assert_eq!(after(&[yellow, yellow]), (true, None), "one colour alone can be a training");
}

/// She stood on the list, but the trainee went out alone.
#[test]
fn levels_that_are_behind_do_not_make_an_outing_hers() {
    for (totals, used) in [([319, 288, 218], 4), ([314, 283, 213], 3)] {
        let mut watch = before_the_fourth_outing();
        watch.lobby(51, 114, totals.map(Some));
        assert_eq!(watch.1.uaf.history.friend_outings_used, Some(used), "{totals:?}");
    }
    let mut watch = before_the_fourth_outing();
    watch.lobby(51, 114, [Some(314), None, Some(213)]);
    watch.lobby(51, 114, [None, Some(283), Some(213)]);
    assert_eq!(watch.1.uaf.history.friend_outings_used, None, "not hers, and too little was read to say more");
}

/// The totals alone tell whether she came along, also when the levels were never read.
#[test]
fn an_outing_is_hers_only_when_the_totals_rose() {
    let after = |levels: [Option<u8>; 15], before: u16, first: Option<[Option<u16>; 3]>, now: [u16; 3]| {
        let mut watch = before_the_fourth_outing();
        let history = &mut watch.1.uaf.history;
        (history.sport_levels, history.color_totals) = (levels, [Some(before); 3]);
        // A page with a date only comes first.
        match first {
            None => {}
            Some([None, None, None]) => watch.show(SceneId::EventChoice, &hud(51, 114)),
            Some(totals) => watch.lobby(51, 114, totals),
        }
        watch.lobby(51, 114, now.map(Some));
        watch.show(SceneId::EventChoice, &hud(52, 136));
        watch.1.uaf.history.friend_outings_used
    };
    for (levels, before) in [([None; 15], 314), ([Some(99); 15], 496)] {
        for first in [None, Some([None; 3]), Some([Some(before), None, None])] {
            assert_ne!(after(levels, before, first, [before; 3]), Some(4), "{before} {first:?}");
        }
        for first in [None, Some([None; 3]), Some([Some(before + 3), None, None])] {
            assert_eq!(after(levels, before, first, [before + 3; 3]), Some(4), "{before} {first:?}");
        }
        assert_ne!(after(levels, before, Some([None; 3]), [before + 4, before, before]), Some(4), "a training");
    }
}

/// With every colour at its limit the totals are the same whoever came along.
#[test]
fn at_the_limit_an_open_list_proves_neither_of_the_two() {
    for (used, kept) in [(3, None), (5, Some(5))] {
        let mut watch = before_the_fourth_outing();
        let history = &mut watch.1.uaf.history;
        (history.sport_levels, history.color_totals) = ([Some(100); 15], [Some(500); 3]);
        history.friend_outings_used = Some(used);
        watch.lobby(51, 114, [Some(500); 3]);
        watch.show(SceneId::EventChoice, &hud(52, 136));
        assert_eq!(watch.1.uaf.history.friend_outings_used, kept);
    }
}

/// One total that fits is no proof, so the count is not given to the network. The list settles it
/// for good, also when it takes the outing back.
#[test]
fn an_outing_that_is_not_proved_waits_for_the_list() {
    for listed in [4, 3] {
        let mut watch = before_the_fourth_outing();
        let mut page = hud(51, 114);
        page.selected_training = Some(4);
        page.uaf.training = Some(UafTrainingObservation { color_totals: [None, None, Some(218)], ..Default::default() });
        watch.show(SceneId::Training, &page);
        assert_eq!(watch.1.uaf.history.friend_outings_used, Some(4));
        assert!(watch.1.friend_unproven(51));
        let mut list = hud(51, 114);
        list.outing = uma_vision::ObservedOutingModal { friend_listed: Some(true), friend_done: Some(listed), ..Default::default() };
        watch.show(SceneId::Outing, &list);
        assert_eq!(watch.1.uaf.history.friend_outings_used, Some(listed));
        assert!(!watch.1.friend_unproven(51));
        watch.show(SceneId::Training, &page);
        assert_eq!(watch.1.uaf.history.friend_outings_used, Some(listed), "the list holds for the turn");
    }
}

/// A rest was sent before a pause, and the next page shows a date only.
#[test]
fn a_camp_day_leaves_nothing_open_about_her() {
    for (turn, open) in [(35, true), (36, true), (37, false), (40, false), (41, true), (64, false)] {
        let mut watch = three_outings_done_by(turn);
        watch.1.uaf.history.pending_action = Some(PendingUafAction { turn1: turn, kind: Kind::Rest });
        watch.1.on_uaf_handoff(false);
        watch.0 = Played::default();
        watch.show(SceneId::EventChoice, &hud(turn + 1, 114));
        assert!(watch.1.uaf.before_restored_action.is_some(), "{turn}");
        assert_eq!((watch.1.friend_unproven(turn + 1), watch.1.uaf.history.friend_outings_used), (open, Some(3)), "{turn}");
    }
}

/// The first picture of a turn can show a wrong digit. The totals that follow count.
#[test]
fn two_colours_prove_her_company_only_until_a_later_total_denies_it() {
    let mut watch = before_the_fourth_outing();
    watch.lobby(51, 114, [Some(319), Some(288), None]);
    assert_eq!(watch.1.uaf.history.friend_outings_used, Some(4));
    assert!(!watch.1.friend_unproven(51));
    watch.lobby(51, 114, [319, 283, 213].map(Some));
    assert_ne!(watch.1.uaf.history.friend_outings_used, Some(4));
    assert_eq!(watch.1.uaf.history.last_turn_not_train, None);
    // Without a denial the proof lasts over the turn.
    let mut watch = before_the_fourth_outing();
    watch.lobby(51, 114, [Some(319), Some(288), None]);
    watch.show(SceneId::EventChoice, &hud(52, 136));
    assert_eq!(watch.1.uaf.history.friend_outings_used, Some(4));
}

/// The list tells her outings and nothing about a rest that was sent.
#[test]
fn the_list_settles_her_outings_but_not_the_rest_of_the_turn() {
    for (raised, rested) in [(0, Some(true)), (5, None)] {
        let mut watch = three_outings_done_by(20);
        let history = &mut watch.1.uaf.history;
        history.pending_action = Some(PendingUafAction { turn1: 20, kind: Kind::Rest });
        watch.1.on_uaf_handoff(false);
        watch.0 = Played::default();
        watch.lobby(21, 100, [None; 3]);
        let mut list = hud(21, 100);
        list.outing = uma_vision::ObservedOutingModal { friend_listed: Some(true), friend_done: Some(3), ..Default::default() };
        watch.show(SceneId::Outing, &list);
        assert!(!watch.1.friend_unproven(51));
        watch.lobby(21, 100, [314 + raised, 283, 213].map(Some));
        let history = &watch.1.uaf.history;
        assert_eq!((history.friend_outings_used, history.last_turn_not_train), (Some(3), rested), "{raised}");
        assert!(watch.1.uaf.before_restored_action.is_none());
    }
}

/// Two trainings of one colour leave the same totals. The five numbers tell which one it was.
#[test]
fn a_training_beside_hers_is_not_a_meeting_with_her() {
    let after = |speed: u16| {
        let mut watch = Watch(Played::default(), VisionCareerTracker::default());
        watch.lobby(1, 100, [Some(5); 3]);
        watch.1.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
            slot, card_id: Some(if slot == 0 { 30188 } else { 30110 }), limit_break: Some(4), live_vector: None,
        }));
        watch.trainings(1, 0);
        for (slot, gains) in [(0, [20, 5, 0, 0, 0]), (1, [5, 20, 0, 0, 0])] {
            let partners = if slot == 0 {
                vec![uma_vision::ObservedPartner { occupied: true, deck_slot: Some(0), ..Default::default() }]
            } else { vec![] };
            watch.1.record_swept_tile(slot, ObservedTileDetail {
                slot, stat_gains: gains.map(Some), skill_pt_gain: Some(3), fail_rate: Some(0), partners, ..Default::default()
            }, None, Default::default());
        }
        let mut page = hud(1, 100);
        page.selected_training = Some(0);
        watch.show(SceneId::Training, &page);
        let mut next = hud(2, 100 + speed);
        next.hud_turn.as_mut().unwrap().five_status[1] = Some(125 - speed);
        next.uaf.lobby = Some(UafLobbyObservation { color_totals: [Some(14), Some(5), Some(5)], ..Default::default() });
        watch.show(SceneId::CultivationLobby, &next);
        watch.1.uaf.history.friend_stage
    };
    assert_eq!(after(20), Some(1));
    assert_eq!(after(5), Some(0));
}

/// The first turn ended with the two free sports rising to 7 and 5. An event
/// changed the stats, so neither preview is an exact match.
#[test]
fn linked_trainings_without_ryoka_keep_the_known_first_encounter_state() {
    for (other, expected) in [(Some(1), Some(0)), (Some(3), None), (None, None)] {
        let mut w = Watch(Played::default(), VisionCareerTracker::default());
        w.lobby(1, 100, [Some(5); 3]);
        w.1.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
            slot, card_id: Some(if slot == 3 { 30188 } else { 30110 }), limit_break: Some(4), live_vector: None,
        }));
        let mut page = hud(1, 100);
        page.uaf.training = Some(UafTrainingObservation {
            training_colors: [Yellow, Blue, Red, Red, Yellow].map(Some),
            tile_level_gains: [6, 4, 4, 4, 4].map(Some), ..Default::default()
        });
        for (slot, deck_slot) in [(0, Some(0)), (4, other), (2, Some(2))] {
            w.1.record_swept_tile(slot, ObservedTileDetail {
                slot, stat_gains: [Some(10); 5], fail_rate: Some(0),
                partners: vec![uma_vision::ObservedPartner { occupied: true, deck_slot, ..Default::default() }],
                ..Default::default()
            }, None, Default::default());
            page.selected_training = Some(slot as i32);
            w.show(SceneId::Training, &page);
        }
        w.lobby(2, 121, [5, 5, 15].map(Some));
        let h = &w.1.uaf.history;
        assert_eq!(h.friend_stage, expected, "other partner {other:?}");
        assert_eq!(h.friend_outings_used, Some(0));
        assert_eq!(h.doubt.lost.is_some(), expected.is_none());
    }
}

/// The fifth outing was the last one, and the totals of the turn before were read in part only.
#[test]
fn a_button_without_a_badge_settles_the_last_outing_whatever_the_totals_say() {
    for (stage, badge, known) in [(2, Some(false), true), (2, Some(true), false), (2, None, false), (1, Some(false), false)] {
        let mut watch = before_the_fourth_outing();
        let history = &mut watch.1.uaf.history;
        (history.friend_stage, history.friend_outings_used, history.color_totals) = (Some(stage), Some(4), [Some(314), None, None]);
        let mut page = hud(51, 114);
        page.uaf.lobby = Some(UafLobbyObservation { color_totals: [319, 288, 218].map(Some), friend_badge: badge, ..Default::default() });
        watch.show(SceneId::CultivationLobby, &page);
        assert!(watch.1.friend_unproven(51));
        assert_eq!(watch.1.friend_finished(), known, "{stage} {badge:?}");
    }
}
