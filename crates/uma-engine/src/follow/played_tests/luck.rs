//! A prediction on T1, an event, and a T2 lobby that may belong to a race.
//! The actual training is intentionally different from the recommendation.
use super::*;
use uma_brain::{UafDecision, UafTurnInput, uaf_search::UafForecast};
use uma_core::{UafAction, UafConsultationKind};

const BLUE: [u16; 3] = [14, 5, 5];
const SPEED: [u16; 5] = [110, 100, 102, 100, 100];

struct Trial {
    watch: Watch,
    input: UafTurnInput,
    answer: UafDecision,
}

fn train(slot: u8) -> UafAction {
    UafAction::Train { consultation: UafConsultationKind::None, slot }
}

fn start(slot: usize) -> Trial {
    trial(slot, false)
}

fn trial(slot: usize, saved_preview: bool) -> Trial {
    let mut watch = first_turn(slot);
    let v = &mut watch.1;
    let b = v.bundle.as_mut().unwrap();
    b.caps = [Some(1600); 5];
    b.tiles[0].as_mut().unwrap().stat_gains = [10, 0, 2, 0, 0].map(Some);
    b.tiles[1].as_mut().unwrap().stat_gains = [0, 12, 0, 3, 0].map(Some);
    let mut input = UafTurnInput { turn: 1, skill_pt: Some(120), ..Default::default() };
    input.state.training_colors = v.uaf.history.training_colors;
    input.state.consultations_remaining = v.uaf.history.consultations_remaining;
    input.is_racing_turn[1] = true;
    if saved_preview {
        input.stats_disp = b.stats;
        input.tiles = std::array::from_fn(|i| Some(uma_brain::uaf_input::UafTileObservation {
            stat_gains: b.tiles[i].as_ref()?.stat_gains.map(|g| i32::from(g.unwrap())),
            level_gain: Some(GAINS[i]), ..Default::default()
        }));
    }
    let mut answer = crate::vision_uaf_reading::Decided::fixture(uma_core::SnapshotIdentity {
        instance_id: "test".into(), run_id: "first".into(), source_epoch: SourceEpoch(1),
        commit_seq: uma_core::CommitSeq(1),
    }, UafAction::Rest).decision;
    answer.forecast = Some(UafForecast {
        baseline: 3000.,
        gains: vec![
            (train(0), 10.), (train(2), -20.), (UafAction::Rest, 0.), (UafAction::Outing, 5.),
            (UafAction::Train { consultation: UafConsultationKind::RedToBlue, slot: 0 }, 40.),
        ],
    });
    v.forecast(&input, "target", &answer);
    Trial { watch, input, answer }
}

impl Trial {
    fn event(&mut self) {
        let mut e = hud(2, 110);
        e.hud_turn.as_mut().unwrap().five_status = [None; 5];
        self.watch.show(SceneId::EventChoice, &e);
    }

    fn read(&mut self, stats: [u16; 5], totals: [u16; 3], sp: u32, forced: bool) {
        let mut page = hud(2, 110);
        let top = page.hud_turn.as_mut().unwrap();
        top.five_status = stats.map(Some);
        top.skill_pt = Some(sp);
        page.goal_race = forced;
        page.uaf.lobby = Some(UafLobbyObservation { color_totals: totals.map(Some), ..Default::default() });
        self.watch.show(SceneId::CultivationLobby, &page);
    }

    fn race(&mut self, ranked: bool) {
        self.watch.show(SceneId::RaceEntry, &hud(2, 110));
        if ranked {
            let mut result = hud(2, 110);
            result.uaf.race_rank_visible = true;
            self.watch.show(SceneId::RaceResult, &result);
        }
    }

    fn finish(mut self, turn: u16, stats: [u16; 5], totals: [u16; 3]) -> Option<i32> {
        if turn == 3 { self.watch.lobby(3, stats[0], totals.map(Some)); }
        self.input.turn = turn;
        self.input.stats_disp = stats.map(Some);
        self.input.state.color_totals = totals.map(Some);
        self.input.skill_pt = Some(200);
        self.answer.forecast.as_mut().unwrap().baseline = 3050.;
        let v = &mut self.watch.1;
        v.forecast(&self.input, "target", &self.answer);
        v.forecast(&self.input, "target", &self.answer);
        assert_eq!(v.log.luck.len(), 2);
        let p = &v.log.luck[1];
        assert_eq!(p.projected_score, Some(3050));
        assert_eq!(p.gap.is_none(), p.joined);
        p.joined.then_some(p.total)
    }
}

#[test]
fn event_before_race_can_be_settled_only_on_the_pre_race_board() {
    for ranked in [true, false] {
        for reward in [0, 15, 50] {
            let mut t = start(0);
            t.event();
            t.read(SPEED, BLUE, 130, true);
            t.race(ranked);
            assert_eq!(t.finish(3, SPEED.map(|n| n + reward), BLUE), Some(40));
        }
    }
}

#[test]
fn race_rewards_cannot_stand_in_for_the_training_result() {
    for missing in [true, false] {
        let mut t = start(0);
        t.event();
        if !missing {
            t.read([100; 5], BLUE, 130, true);
        }
        t.race(true);
        assert_eq!(t.finish(3, SPEED, BLUE), None);
    }
}

#[test]
fn a_visible_skill_point_loss_cannot_be_hidden_by_the_race_reward() {
    let mut t = start(0);
    t.read(SPEED, BLUE, 135, true);
    t.read(SPEED, BLUE, 85, true);
    t.race(true);
    assert_eq!(t.finish(3, SPEED, BLUE), None);
}

#[test]
fn a_forced_race_with_its_pages_skipped_does_not_look_like_a_rest() {
    for forced in [true, false] {
        let mut t = start(0);
        t.event();
        t.read(SPEED, BLUE, 130, forced);
        assert_eq!(t.finish(3, SPEED, BLUE), forced.then_some(40));
    }
}

#[test]
fn a_unique_colour_can_prove_training_despite_a_stat_loss() {
    let mut t = start(2);
    t.event();
    let stats = [99, 100, 110, 100, 100];
    let red = [5, 11, 5];
    t.read(stats, red, 135, false);
    assert_eq!(t.finish(2, stats, red), Some(70));
}

#[test]
fn another_linked_training_must_be_ruled_out_even_when_the_numbers_fit() {
    for delayed in [false, true] {
        let mut t = start(0);
        t.watch.1.bundle.as_mut().unwrap().tiles[1] = None;
        if delayed { t.event(); }
        t.read(SPEED, BLUE, 135, false);
        assert_eq!(t.finish(2, SPEED, BLUE), None, "delayed={delayed}");
    }
}

#[test]
fn after_a_swap_only_fresh_previews_of_the_linked_trainings_count() {
    for (read, same, expected) in [(false, false, None), (true, true, None), (true, false, Some(10))] {
        let mut t = trial(0, true);
        let mut page = hud(1, 100);
        page.uaf.training = Some(UafTrainingObservation {
            training_colors: [Blue, Blue, Blue, Yellow, Yellow].map(Some), consultations_remaining: Some(2),
            tile_level_gains: GAINS.map(Some), ..Default::default()
        });
        let slots: &[usize] = if read { &[1, 2, 0] } else { &[0] };
        for &slot in slots {
            page.selected_training = Some(slot as i32);
            t.watch.show(SceneId::Training, &page);
            let gains = match slot {
                1 if !same => [0, 16, 0, 3, 0],
                2 => [0, 3, 20, 0, 0],
                _ => [10, 0, 2, 0, 0],
            };
            t.watch.1.record_swept_tile(slot, ObservedTileDetail {
                slot, stat_gains: gains.map(Some), skill_pt_gain: Some(3), fail_rate: Some(0), ..Default::default()
            }, None, Default::default());
        }
        assert_eq!(t.watch.1.uaf.history.consultations_remaining, Some(2));
        assert_eq!(t.watch.1.bundle.as_ref().unwrap().tiles[1].is_some(), read);
        t.event();
        t.read(SPEED, [20, 5, 5], 130, false);
        assert_eq!(t.finish(2, SPEED, [20, 5, 5]), expected, "read={read}, same={same}");
    }
}

#[test]
fn a_capped_competitor_is_not_eliminated_by_its_unclipped_preview() {
    let mut t = start(0);
    t.watch.1.bundle.as_mut().unwrap().caps[1] = Some(105);
    t.event();
    let stats = [110, 105, 102, 103, 100];
    t.read(stats, BLUE, 130, false);
    assert_eq!(t.finish(2, stats, BLUE), None);
}

#[test]
fn delayed_friend_outing_needs_the_levels_of_all_three_colours() {
    for gains in [[10, 10, 10], [10, 10, 5]] {
        let mut t = start(0);
        t.watch.1.deck_slots[0] = Some(uma_vision::ObservedDeckSlot {
            slot: 0, card_id: Some(30188), limit_break: Some(4), live_vector: None,
        });
        t.watch.1.uaf.history.friend_stage = Some(2);
        t.watch.show(SceneId::Outing, &hud(1, 100));
        t.event();
        t.read([100;5], gains, 125, false);
        assert_eq!(t.finish(2, [100;5], gains), (gains == [10;3]).then_some(45));
    }
}

#[test]
fn the_last_flash_does_not_erase_a_preview_on_the_same_board() {
    for changed in ["same", "other colours", "other levels", "other stats", "other count", "conflict"] {
        let mut t = trial(0, true);
        let b = t.watch.1.bundle.as_mut().unwrap();
        let gains = &mut b.tiles[0].as_mut().unwrap().stat_gains;
        gains[0] = None;
        match changed {
            "other colours" => t.watch.1.uaf.history.training_colors[4] = Some(Red),
            "other levels" => t.watch.1.uaf.history.tile_level_gains[4] = Some(9),
            "other stats" => b.stats[0] = Some(99),
            "other count" => t.watch.1.uaf.history.consultations_remaining = Some(1),
            "conflict" => gains[0] = Some(9),
            _ => {}
        }
        t.watch.0.keep_board(&t.watch.1, 1);
        t.event();
        t.read(SPEED, BLUE, 135, false);
        assert_eq!(t.finish(2, SPEED, BLUE), (changed == "same").then_some(40), "{changed}");
    }
}

#[test]
fn a_late_reading_within_the_date_can_complete_or_correct_a_result() {
    for first in [[Some(14), None, None], [Some(13), Some(5), Some(5)]] {
        let mut t = start(0);
        t.event();
        let mut page = hud(2, 110);
        page.hud_turn.as_mut().unwrap().five_status = SPEED.map(Some);
        page.uaf.lobby = Some(UafLobbyObservation { color_totals: first, ..Default::default() });
        t.watch.show(SceneId::CultivationLobby, &page);
        page.uaf.lobby.as_mut().unwrap().color_totals = if first.contains(&None) {
            [None, Some(5), Some(5)]
        } else { BLUE.map(Some) };
        t.watch.show(SceneId::CultivationLobby, &page);
        t.race(true);
        assert_eq!(t.finish(3, SPEED, BLUE), Some(40));
    }
}

#[test]
fn the_projected_totals_cannot_confirm_their_own_training() {
    let mut t = start(0);
    t.event();
    let mut page = hud(2, 110);
    page.hud_turn.as_mut().unwrap().five_status = SPEED.map(Some);
    page.uaf.lobby = Some(UafLobbyObservation { color_totals: [Some(14), None, None], ..Default::default() });
    t.watch.show(SceneId::CultivationLobby, &page);
    assert_eq!(t.finish(2, SPEED, BLUE), None);
}

#[test]
fn an_isolated_skill_point_misread_does_not_ruin_the_comparison() {
    for bad in [15, 8135] {
        let mut t = start(0);
        t.event();
        for sp in [135, 135, bad, 135, 135] { t.read(SPEED, BLUE, sp, true); }
        t.race(true);
        assert_eq!(t.finish(3, SPEED, BLUE), Some(40));
    }
}

#[test]
fn a_purchase_before_training_cannot_be_hidden_by_the_new_turn() {
    let mut t = start(0);
    let mut page = hud(1, 100);
    page.selected_training = Some(0);
    page.hud_turn.as_mut().unwrap().skill_pt = Some(80);
    for _ in 0..2 { t.watch.show(SceneId::Training, &page); }
    t.event();
    t.read(SPEED, BLUE, 130, false);
    assert_eq!(t.finish(2, SPEED, BLUE), None);
}

#[test]
fn two_full_colours_can_leave_an_outing_indistinguishable_from_training() {
    let mut t = start(2);
    let v = &mut t.watch.1;
    v.deck_slots[0] = Some(uma_vision::ObservedDeckSlot {
        slot: 0, card_id: Some(30188), limit_break: Some(4), live_vector: None,
    });
    let h = &mut v.uaf.history;
    h.friend_stage = Some(2);
    h.sport_levels[..5].fill(Some(100));
    h.sport_levels[10..].fill(Some(100));
    h.color_totals = [500, 5, 500].map(Some);
    h.tile_level_gains[2] = Some(5);
    t.watch.0.keep_board(v, 1);
    t.event();
    t.read([110;5], [500,10,500], 135, false);
    assert_eq!(t.finish(2, [110;5], [500,10,500]), None);
}

#[test]
fn the_selected_training_can_reach_a_known_cap_when_nothing_else_fits() {
    let mut t = start(0);
    t.watch.1.bundle.as_mut().unwrap().caps[0] = Some(108);
    let after = [108, 100, 102, 100, 100];
    t.event();
    t.read(after, BLUE, 135, false);
    assert_eq!(t.finish(2, after, BLUE), Some(40));
}

#[test]
fn a_lobby_with_no_level_change_does_not_identify_rest() {
    for lobby in [true, false] {
        for (ill, badge, rest) in [(false, false, None), (true, true, None), (false, true, Some(50))] {
            let mut t = start(0);
            let v = &mut t.watch.1;
            v.uaf.history.friend_stage = Some(2);
            v.uaf.history.friend_badge = Some(badge);
            v.uaf.history.friend_badge_seen = badge;
            v.bundle.as_mut().unwrap().illness = Some(ill);
            if lobby { t.watch.show(SceneId::CultivationLobby, &hud(1, 100)); }
            t.read([100;5], [5;3], 120, false);
            assert_eq!(t.watch.1.uaf.history.last_turn_not_train, Some(true));
            assert_eq!(t.finish(2, [100;5], [5;3]), rest);
        }
    }
}

#[test]
fn a_rest_result_is_for_one_date_and_needs_matching_levels() {
    for (seen, total, still_on_turn, expected) in [
        (1, [5;3], false, Some(50)), (1, BLUE, false, None),
        (0, [5;3], false, None), (1, [5;3], true, None),
    ] {
        let mut t = start(0);
        t.watch.1.uaf.history.friend_stage = Some(2);
        t.watch.1.uaf.history.friend_outings_used = Some(5);
        t.watch.show(SceneId::CultivationLobby, &hud(1, 100));
        t.watch.0.rested = Some(seen);
        if still_on_turn { t.watch.show(SceneId::CultivationLobby, &hud(1, 100)); }
        t.event();
        t.read([100;5], total, 120, false);
        assert_eq!(t.finish(2, [100;5], total), expected);
    }
}

#[test]
fn a_race_result_cannot_supply_missing_pre_race_numbers_on_the_same_date() {
    let mut t = start(0);
    t.event();
    t.race(true);
    t.read(SPEED, BLUE, 170, true);
    assert_eq!(t.finish(3, SPEED, BLUE), None);
}
