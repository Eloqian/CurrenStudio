//! When a level carried over from an earlier turn counts as read again.
use super::*;

fn career() -> VisionUafHistory {
    let mut h = VisionUafHistory::default();
    h.init_turn1();
    h
}

/// Blue training on the first card, worth five levels.
fn train(h: &mut VisionUafHistory, turn1: u16, fail_rate: u8) {
    h.pending_action = Some(PendingUafAction { turn1, kind: PendingUafActionKind::Train {
        slot: 0, color: Some(UafSportColor::Blue),
        training_colors: [UafSportColor::Blue, UafSportColor::Red, UafSportColor::Red, UafSportColor::Red, UafSportColor::Red].map(Some),
        level_gains: [Some(5); 5], fail_rate: Some(fail_rate), stat_before: Some(100), friend_on_tile: Some(false),
    } });
    h.on_turn_advance(turn1, turn1 + 1, [Some(110); 5]);
}

#[test]
fn a_certain_training_and_matching_totals_need_no_overview() {
    let mut h = career();
    train(&mut h, 1, 0);
    assert!(h.needs_overview_peek(2));
    assert!(h.confirm_levels(2, [Some(10), Some(5), Some(5)]));
    assert_eq!((h.sport_levels[0], h.sport_level_last_turn), (Some(6), [Some(2); 15]));
    assert!(!h.needs_overview_peek(2));
    // One unread total proves nothing about the other two colours.
    train(&mut h, 2, 0);
    assert!(!h.confirm_levels(3, [Some(15), None, Some(5)]));
    assert!(h.needs_overview_peek(3));
}

/// 26 December, turns 18, 21 and 36: the overview was asked for after trainings with a risk of
/// 16, 1 and 6 percent, although the lobby printed the three totals they lead to.
#[test]
fn a_risky_training_is_settled_by_the_totals_of_the_next_page() {
    let mut h = career();
    train(&mut h, 1, 9);
    assert!(h.confirm_levels(2, [Some(10), Some(5), Some(5)]));
    assert!(!h.needs_overview_peek(2));
    // It failed, and an event raised the number that would have proved it.
    let mut h = career();
    train(&mut h, 1, 9);
    h.apply_color_totals(2, [Some(5); 3]);
    assert!(!h.confirm_levels(2, [Some(5); 3]) && h.needs_overview_peek(2));
    h.apply_sport_levels(2, [Some(1); 15], true);
    assert!(!h.needs_overview_peek(2));
    train(&mut h, 2, 0);
    assert!(h.confirm_levels(3, [Some(10), Some(5), Some(5)]), "the overview starts a new chain");
}

#[test]
fn a_card_counts_against_the_levels_until_the_totals_have_settled_them() {
    let mut seen = [None; 15];
    seen[0] = Some(1);
    let carried = || {
        let mut h = career();
        (h.sport_levels[0], h.sport_levels[1]) = (Some(2), Some(0));
        h
    };
    let mut h = carried();
    h.apply_sport_levels(2, seen, false);
    assert!(!h.levels_proved && h.needs_overview_peek(2));
    assert!(h.sport_level_last_turn.iter().skip(1).all(Option::is_none));
    // 26 December, turn 50: the flash of a started training showed a wrong level.
    let mut h = carried();
    assert!(h.confirm_levels(2, [Some(5); 3]));
    assert!(!h.apply_sport_levels(2, seen, false));
    assert!(!h.needs_overview_peek(2));
    // On the next turn the same card counts again.
    h.apply_sport_levels(3, seen, false);
    assert!(h.needs_overview_peek(3));
}

#[test]
fn the_page_after_a_tournament_shows_who_won() {
    // 26 December, turn 25, joined there: 15 wins were printed, and the overview showed these levels.
    let mut levels = [41, 20, 19, 30, 35, 46, 31, 32, 29, 37, 29, 20, 19, 18, 19].map(Some);
    let mut h = VisionUafHistory::default();
    h.apply_sport_levels(25, levels, true);
    assert_eq!(h.comp_color_wins(25)[0], Some([5; 3]));
    levels[14] = Some(9);
    h = Default::default();
    h.apply_sport_levels(25, levels, true);
    assert_eq!(h.comp_color_wins(25)[0], Some([5, 5, 4]));
    assert!(!h.wins_lost(25));
    // A turn later a training can have carried a sport over the target.
    let mut late = VisionUafHistory::default();
    late.apply_sport_levels(26, levels, true);
    assert_eq!((late.comp_color_wins(26)[0], late.wins_lost(26)), (None, true));
    // What the result page said stays.
    h.win_history[0][0][0] = Some(false);
    h.apply_sport_levels(25, levels, true);
    assert_eq!(h.win_history[0][0][0], Some(false));
}

#[test]
fn levels_confirmed_on_a_tournament_turn_need_no_second_look() {
    let mut h = career();
    train(&mut h, 34, 0);
    assert!(h.needs_overview_peek(35));
    assert!(h.confirm_levels(35, [Some(10), Some(5), Some(5)]));
    assert!(!h.needs_overview_peek(35));
}

#[test]
fn a_total_misread_after_the_levels_are_confirmed_changes_nothing() {
    let misread = [Some(11), Some(5), Some(5)];
    let mut by_totals = career();
    train(&mut by_totals, 1, 0);
    by_totals.apply_color_totals(2, [Some(10), Some(5), Some(5)]);
    assert!(by_totals.confirm_levels(2, [Some(10), Some(5), Some(5)]));
    let mut by_overview = career();
    train(&mut by_overview, 1, 9);
    let mut levels = [Some(1); 15];
    levels[0] = Some(6);
    by_overview.apply_sport_levels(2, levels, true);
    by_overview.confirm_levels(2, [Some(10), Some(5), Some(5)]);
    for h in [&mut by_totals, &mut by_overview] {
        assert!(!h.apply_color_totals(2, misread));
        assert_eq!((h.color_totals, h.level_drift_dirty), ([Some(10), Some(5), Some(5)], false));
        // Levels that were only carried into the next turn prove nothing against its page.
        train(h, 2, 0);
        assert!(h.apply_color_totals(3, [Some(16), Some(5), Some(5)]));
        assert!(h.level_drift_dirty && h.needs_overview_peek(3));
    }
}

#[test]
fn an_overview_that_contradicts_its_own_totals_confirms_nothing() {
    use crate::ObservedControls;
    use uma_core::SceneId;
    let printed = [Some(10), Some(5), Some(5)];
    let mut tracker = crate::vision_career::VisionCareerTracker::default();
    let mut see = |scene, uaf| {
        let controls = ObservedControls {
            uaf,
            hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(2), ..Default::default() }),
            ..Default::default()
        };
        tracker.observe_frame("local", uma_core::SourceEpoch(1), "run", uma_core::ScenarioKind::Uaf, scene, &controls);
        let h = &tracker.uaf.history;
        (h.levels_confirmed_turn, h.color_totals[0], h.level_drift_dirty)
    };
    let lobby = || crate::UafObservation {
        lobby: Some(uma_vision::UafLobbyObservation { color_totals: printed, ..Default::default() }), ..Default::default()
    };
    let overview = |first| {
        let mut sport_levels = [Some(1); 15];
        sport_levels[0] = Some(first);
        crate::UafObservation {
            overview: Some(uma_vision::UafSportOverviewObservation {
                visible: true, sport_levels, color_totals: printed, ..Default::default()
            }), ..Default::default()
        }
    };
    see(SceneId::CultivationLobby, lobby());
    assert_eq!(see(SceneId::UafSportOverview, overview(6)), (Some(2), Some(10), false));
    // The first level is 6 and was read as 8.
    assert_eq!(see(SceneId::UafSportOverview, overview(8)), (Some(2), Some(10), false));
    assert_eq!(see(SceneId::CultivationLobby, lobby()), (Some(2), Some(10), false));
}

#[test]
fn a_friend_outing_is_confirmed_by_the_next_page() {
    let mut h = career();
    h.pending_action = Some(PendingUafAction { turn1: 1, kind: PendingUafActionKind::Outing { is_friend: Some(true) } });
    h.on_turn_advance(1, 2, [None; 5]);
    // The levels are known without a page, so a page that differs still opens the overview.
    let mut other = h.clone();
    other.apply_color_totals(2, [Some(11), Some(10), Some(10)]);
    assert!(other.level_drift_dirty);
    h.confirm_levels(2, [Some(10); 3]);
    h.apply_color_totals(2, [Some(11), Some(10), Some(10)]);
    assert_eq!((h.color_totals, h.level_drift_dirty), ([Some(10); 3], false));
}

/// 24 December, turns 61 and 66: a wide 99 or 100 stayed unread, and the career stopped although the
/// record held every level and each colour added up to its printed total.
#[test]
fn a_level_the_overview_hides_is_the_recorded_one_that_fits_the_printed_total() {
    let levels = [58, 57, 58, 57, 58, 63, 62, 63, 62, 63, 61, 60, 60, 60, 61];
    let totals = [Some(288), Some(313), Some(302)];
    let mut h = VisionUafHistory { sport_levels: levels.map(Some), sport_level_last_turn: [Some(60); 15], ..Default::default() };
    let hide = |slots: &[usize]| { let mut seen = levels.map(Some); slots.iter().for_each(|&i| seen[i] = None); seen };
    let two = hide(&[1, 3, 9]);
    assert_eq!(h.fill_levels(two, totals), levels.map(Some));
    // The page prints another total, or a level that differs from the record.
    assert_eq!(h.fill_levels(two, [Some(289), None, Some(302)]), two);
    let mut other = two;
    other[0] = Some(60);
    assert_eq!(h.fill_levels(other, totals)[1], None);
    // Without a record the total settles one level, never two, and none outside the scale.
    h.sport_levels = [None; 15];
    assert_eq!(h.fill_levels(hide(&[4]), totals), levels.map(Some));
    assert_eq!(h.fill_levels(two, totals)[..5], two[..5]);
    assert_eq!(h.fill_levels(hide(&[4]), [Some(400), None, None])[4], None);
    // Filled levels count as read and end the doubt that holds back some card bonuses.
    (h.sport_levels, h.level_drift_dirty) = (levels.map(Some), true);
    let filled = h.fill_levels(two, totals);
    h.apply_color_totals(61, totals);
    h.apply_sport_levels(61, filled, true);
    assert_eq!((h.sport_level_last_turn, h.level_drift_dirty, h.levels_proved), ([Some(61); 15], false, true));
}

/// 25 December, turn 67: Lv 最大 has no +N, and its words were not read.
#[test]
fn a_sport_at_its_limit_gains_nothing() {
    let mut h = VisionUafHistory { training_colors: [Some(UafSportColor::Red); 5], ..Default::default() };
    h.sport_levels = [Some(100); 15];
    h.sport_level_last_turn = [Some(67); 15];
    assert_eq!(h.level_gain(0, 67), Some(0));
    assert_eq!(h.level_gain(0, 68), None, "the level belongs to an earlier turn");
    h.sport_levels[5] = Some(99);
    assert_eq!(h.level_gain(0, 67), None);
    h.tile_level_gains[0] = Some(1);
    assert_eq!(h.level_gain(0, 67), Some(1));
}

/// 27 December, finals: every level was on record and fitted the totals 436, 395 and 342, but the
/// player was sent to the overview, because the turn before had not been watched.
#[test]
fn totals_that_fit_the_record_settle_a_turn_nobody_watched() {
    let levels = [96, 100, 74, 86, 80, 100, 76, 54, 100, 65, 100, 61, 52, 71, 58];
    let totals = [Some(436), Some(395), Some(342)];
    let unwatched = |to: u16| {
        let mut h = VisionUafHistory::default();
        h.apply_sport_levels(70, levels.map(Some), true);
        h.on_turn_advance(70, to, [None; 5]);
        h
    };
    for to in [71, 74] {
        let mut h = unwatched(to);
        h.apply_color_totals(to, totals);
        assert!(h.confirm_levels(to, totals));
        assert!(!h.needs_overview_peek(to) && h.levels_proved && !h.level_drift_dirty);
        assert_eq!((h.sport_levels, h.color_totals), (levels.map(Some), totals));
    }
    // A training was taken unseen. The card that rose settles it, one of two does not.
    for (rose, settled) in [(5, true), (9, false)] {
        let mut h = unwatched(71);
        let after = [Some(436 + rose), totals[1], totals[2]];
        h.apply_color_totals(71, after);
        assert!(!h.confirm_levels(71, after) && h.needs_overview_peek(71));
        let mut seen = [None; 15];
        seen[2] = Some(79);
        h.apply_sport_levels(71, seen, false);
        assert_eq!((h.confirm_levels(71, after), h.needs_overview_peek(71)), (settled, !settled));
    }
}

#[test]
fn overview_a_single_hidden_level_can_rise_but_not_fall_or_overflow() {
    let mut h = career();
    h.sport_levels = [Some(10); 15];
    let mut flash = h.sport_levels;
    (flash[0], flash[4]) = (Some(9), None);
    assert_eq!(h.fill_levels(flash, [Some(50); 3])[4], None);
    h.sport_levels = [Some(1); 15];
    h.sport_levels[0] = Some(99);
    let mut seen = [Some(1); 15];
    seen[0] = None;
    for (total, expected) in [(104, Some(100)), (102, None), (105, None)] {
        assert_eq!(h.fill_levels(seen, [Some(total), Some(5), Some(5)])[0], expected);
    }
}

#[test]
fn overview_rejects_a_bad_row_before_it_can_settle_a_tournament_or_trigger_heat() {
    use uma_core::SceneId;
    let mut t = crate::vision_career::VisionCareerTracker::default();
    let mut see = |scene, page| {
        let controls = crate::ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(25), ..Default::default() }),
            uaf: crate::UafObservation { overview: page, ..Default::default() }, ..Default::default()
        };
        t.observe_frame("local", uma_core::SourceEpoch(1), "run", uma_core::ScenarioKind::Uaf, scene, &controls);
        t.uaf.history.clone()
    };
    see(SceneId::CultivationLobby, None);
    let page = |first| {
        let mut levels = [Some(10); 15];
        levels[0] = Some(first);
        Some(uma_vision::UafSportOverviewObservation {
            visible: true, sport_levels: levels, color_totals: [Some(50); 3], ..Default::default()
        })
    };
    let h = see(SceneId::UafSportOverview, page(9));
    assert_eq!(h.win_history[0][0], [None; 5]);
    assert_eq!((h.buff_activated[0], h.color_totals[0]), (None, None));
    assert_eq!(h.win_history[0][1], [Some(true); 5]);
    assert!(h.needs_overview_peek(25));
    let h = see(SceneId::UafSportOverview, page(10));
    assert_eq!(h.comp_color_wins(25)[0], Some([5; 3]));
    assert!(!h.needs_overview_peek(25));
}

#[test]
fn overview_totals_from_complementary_frames_only_confirm_their_own_turn() {
    use uma_core::SceneId;
    let mut t = crate::vision_career::VisionCareerTracker::default();
    t.uaf.history.init_turn1();
    let mut show = |turn, totals| {
        let controls = crate::ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(turn), ..Default::default() }),
            uaf: crate::UafObservation {
                lobby: Some(uma_vision::UafLobbyObservation { color_totals: totals, ..Default::default() }),
                ..Default::default()
            }, ..Default::default()
        };
        t.observe_frame("local", uma_core::SourceEpoch(1), "run", uma_core::ScenarioKind::Uaf, SceneId::CultivationLobby, &controls);
        t.uaf.history.levels_confirmed_turn
    };
    assert_eq!(show(1, [Some(5), Some(5), None]), None);
    assert_eq!(show(2, [None, None, Some(5)]), None);
    assert_eq!(show(2, [Some(6), Some(5), None]), None);
    assert_eq!(show(2, [Some(5), None, None]), Some(2));
}

#[test]
fn overview_only_completes_a_row_from_the_same_turn() {
    let mut h = VisionUafHistory::default();
    let mut evidence = TurnEvidence::default();
    let mut see = |first: usize, end: usize| {
        let mut ov = uma_vision::UafSportOverviewObservation { visible: true, color_totals: [Some(50); 3], ..Default::default() };
        ov.sport_levels[first..end].fill(Some(10));
        evidence.totals = evidence.read_overview(&ov);
        h.reconcile_levels(25, &evidence);
        h.clone()
    };
    let left = see(0, 2);
    assert_eq!(left.win_history[0][0], [None; 5]);
    assert!(left.needs_overview_peek(25));
    let done = see(2, 15);
    assert_eq!(done.comp_color_wins(25)[0], Some([5; 3]));
    assert!(!done.needs_overview_peek(25));
}

#[test]
fn overview_missing_total_is_confirmed_in_the_lobby_without_a_second_visit() {
    use uma_core::SceneId;
    let mut t = crate::vision_career::VisionCareerTracker::default();
    let mut see = |scene, totals| {
        let controls = crate::ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(25), ..Default::default() }),
            uaf: crate::UafObservation {
                lobby: (scene == SceneId::CultivationLobby).then(|| uma_vision::UafLobbyObservation {
                    color_totals: totals, ..Default::default()
                }),
                overview: (scene == SceneId::UafSportOverview).then(|| uma_vision::UafSportOverviewObservation {
                    visible: true, sport_levels: [Some(10); 15], color_totals: totals, ..Default::default()
                }),
                ..Default::default()
            }, ..Default::default()
        };
        t.observe_frame("local", uma_core::SourceEpoch(1), "run", uma_core::ScenarioKind::Uaf, scene, &controls);
        t.uaf.history.needs_overview_peek(25)
    };
    let partial = [Some(50), Some(50), None];
    assert!(see(SceneId::CultivationLobby, partial));
    assert!(see(SceneId::UafSportOverview, partial));
    assert!(!see(SceneId::CultivationLobby, [Some(50); 3]));
    assert_eq!(t.uaf.history.comp_color_wins(25)[0], Some([5; 3]));
}

#[test]
fn overview_waits_for_training_totals_only_when_the_record_can_explain_them() {
    use crate::{ObservedControls, vision_career::VisionCareerTracker, vision_career_uaf::drive_uaf_overview_peek};
    use crate::vision_sweep::{SweepAction, VisionTrainingSweeper};
    use uma_core::{ScenarioKind, SceneId, SourceEpoch};
    use uma_vision::{UafLobbyObservation, VisionTurnObservation};
    let mut tracker = VisionCareerTracker::default();
    let mut sweeper = VisionTrainingSweeper::default();
    tracker.uaf.history.init_turn1();
    let mut lobby = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(2), ..Default::default() }),
        ..Default::default()
    };
    lobby.uaf.lobby = Some(UafLobbyObservation {
        sport_overview_button: Some((100, 200)), color_totals: [Some(5), None, Some(5)], ..Default::default()
    });
    let home = SceneId::CultivationLobby;
    tracker.observe_frame("local", SourceEpoch(1), "run", ScenarioKind::Uaf, home, &lobby);
    assert!(drive_uaf_overview_peek(home, &lobby, &mut tracker, &mut sweeper, 0).is_none());
    tracker.bundle.as_mut().unwrap().swept_mask = 31;
    assert!(matches!(drive_uaf_overview_peek(home, &lobby, &mut tracker, &mut sweeper, 1), Some(SweepAction::Tap(_))));
}

#[test]
fn overview_never_balances_a_conflicting_partial_row_with_a_guessed_loss() {
    let mut h = VisionUafHistory::default();
    let mut evidence = TurnEvidence::default();
    let mut show = |blue: [Option<u8>; 5]| {
        let mut page = uma_vision::UafSportOverviewObservation {
            visible: true, sport_levels: [Some(10); 15], color_totals: [Some(50); 3], ..Default::default()
        };
        page.sport_levels[..5].copy_from_slice(&blue);
        evidence.totals = evidence.read_overview(&page);
        h.reconcile_levels(25, &evidence);
        h.comp_color_wins(25)[0]
    };
    assert_eq!(show([Some(9), Some(11), None, None, None]), None);
    assert_eq!(show([None, Some(10), Some(10), Some(10), None]), None);
    assert_eq!(show([Some(10); 5]), Some([5; 3]));
}

#[test]
fn overview_fragments_with_different_totals_never_join() {
    let mut evidence = TurnEvidence::default();
    let mut page = uma_vision::UafSportOverviewObservation {
        visible: true, color_totals: [Some(49), Some(50), Some(50)], ..Default::default()
    };
    page.sport_levels[..3].copy_from_slice(&[Some(9), Some(10), Some(10)]);
    evidence.totals = evidence.read_overview(&page);
    page.sport_levels = [None; 15];
    page.sport_levels[3] = Some(10);
    page.color_totals[0] = Some(50);
    evidence.totals = evidence.read_overview(&page);
    assert_eq!(evidence.overview, page.sport_levels);
    let mut h = VisionUafHistory::default();
    h.reconcile_levels(25, &evidence);
    assert_eq!(h.win_history[0][0], [None; 5]);
}
