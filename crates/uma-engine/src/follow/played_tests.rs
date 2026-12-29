use super::*;
use uma_core::{ScenarioKind, SourceEpoch, UafSportColor::{Blue, Red, Yellow}};
use uma_vision::{ObservedTileDetail, UafLobbyObservation, UafTrainingObservation, VisionTurnObservation};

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
