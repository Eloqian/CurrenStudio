use super::*;

fn previous_action_bits(w: &Watch) -> [f32; 2] {
    let v = &w.1;
    let input = v.uaf.history.build_input(v.bundle.as_ref().unwrap(), Default::default(),
        &v.deck_slots, &v.card_bonds, v.zhong_ma_blue, None);
    let goal = uma_brain::compile_objective(&Default::default());
    let encoded = uma_brain::encode_uaf_nn_v2(&input, &goal, &uma_brain::legal_action_mask(&input));
    [encoded[419], encoded[583]]
}

// A turn can end without gaining a single sport level. The last visible training
// and the change of its main stat distinguish a failed attempt from a rest.
fn risk_board(rate: Option<u8>) -> Watch {
    let mut w = Watch(Played::default(), VisionCareerTracker::default());
    w.lobby(1, 100, [Some(5); 3]);
    let mut page = hud(1, 100);
    page.selected_training = Some(0);
    page.uaf.training = Some(UafTrainingObservation {
        training_colors: [Blue, Blue, Red, Yellow, Yellow].map(Some),
        tile_level_gains: GAINS.map(Some), ..Default::default()
    });
    w.1.record_swept_tile(0, ObservedTileDetail {
        slot: 0, stat_gains: [10, 0, 0, 0, 0].map(Some), skill_pt_gain: Some(3),
        fail_rate: rate, ..Default::default()
    }, None, Default::default());
    w.show(SceneId::Training, &page);
    w
}

#[test]
fn failed_training_does_not_earn_the_rest_bonus_or_credit_a_rest() {
    use uma_core::{UafAction, UafConsultationKind};
    for (after, expected, delta) in [(95, Some(false), Some(-250)), (100, None, None)] {
        let mut w = risk_board(Some(20));
        let v = &mut w.1;
        let mut input = uma_brain::UafTurnInput { turn: 1, skill_pt: Some(120), ..Default::default() };
        input.state.training_colors = v.uaf.history.training_colors;
        input.state.consultations_remaining = v.uaf.history.consultations_remaining;
        let train = UafAction::Train { consultation: UafConsultationKind::None, slot: 0 };
        let mut answer = crate::vision_uaf_reading::Decided::fixture(uma_core::SnapshotIdentity {
            instance_id: "test".into(), run_id: "risk".into(), source_epoch: SourceEpoch(1), commit_seq: uma_core::CommitSeq(1),
        }, train).decision;
        answer.forecast = Some(uma_brain::uaf_search::UafForecast {
            baseline: 3000., gains: vec![(train, 50.), (UafAction::Rest, -80.)],
        });
        v.forecast(&input, "target", &answer);
        w.lobby(2, after, [Some(5); 3]);
        assert_eq!(w.known(), (vec![1; 15], expected));
        assert_eq!(previous_action_bits(&w), [0., if expected.is_some() { 1. } else { 0. }]);
        input.turn = 2;
        input.stats_disp = [after, 100, 100, 100, 100].map(Some);
        input.state.color_totals = [Some(5); 3];
        answer.forecast.as_mut().unwrap().baseline = 2800.;
        w.1.forecast(&input, "target", &answer);
        let point = &w.1.log.luck[1];
        assert_eq!(point.joined.then_some(point.total), delta);
    }
}

#[test]
fn an_unresolved_training_or_rest_can_be_read_from_the_next_board() {
    for (gains, rested) in [([3; 5], false), ([6; 5], true)] {
        let mut w = risk_board(Some(20));
        w.lobby(2, 100, [Some(5); 3]);
        assert_eq!(w.known().1, None);
        let mut page = hud(2, 100);
        page.uaf.training = Some(UafTrainingObservation {
            training_colors: [Blue, Blue, Red, Yellow, Yellow].map(Some),
            tile_level_gains: gains.map(Some), color_totals: [Some(5); 3], ..Default::default()
        });
        w.show(SceneId::Training, &page);
        for slot in 0..5 {
            w.1.record_swept_tile(slot, ObservedTileDetail { slot, ..Default::default() }, None, Default::default());
        }
        w.1.read_previous_turn(None);
        assert_eq!(w.known().1, Some(rested));
        assert_eq!(previous_action_bits(&w), [if rested { 1. } else { 0. }, 1.]);
    }
}

#[test]
fn a_risk_on_a_preview_is_not_evidence_of_failure() {
    let mut w = risk_board(Some(20));
    w.lobby(1, 100, [Some(5); 3]);
    w.lobby(2, 100, [Some(5); 3]);
    assert_eq!(w.known().1, Some(true), "the player went back to the lobby");
    assert_eq!(previous_action_bits(&w), [1., 1.]);
    let mut w = risk_board(Some(20));
    w.lobby(2, 110, [Some(14), Some(5), Some(5)]);
    assert_eq!(w.known().1, Some(false));
    assert_eq!(w.known().0[..2], [6, 5]);
    let mut w = risk_board(None);
    w.lobby(2, 95, [Some(5); 3]);
    assert_eq!(w.known().1, None, "risk unread");
    let mut w = risk_board(Some(20));
    let mut event = hud(2, 100);
    event.hud_turn.as_mut().unwrap().five_status = [None; 5];
    w.show(SceneId::EventChoice, &event);
    w.lobby(2, 95, [Some(5); 3]);
    assert_eq!(w.known().1, Some(false), "the date changed before the stats appeared");
}

#[test]
fn missing_stats_or_a_capped_sport_do_not_prove_failure() {
    let mut w = risk_board(Some(10));
    let mut page = hud(2, 100);
    page.hud_turn.as_mut().unwrap().five_status[0] = None;
    page.uaf.lobby = Some(UafLobbyObservation { color_totals: [Some(5); 3], ..Default::default() });
    w.show(SceneId::CultivationLobby, &page);
    assert_eq!(w.known().1, None);
    let mut w = risk_board(Some(10));
    let h = &mut w.1.uaf.history;
    h.sport_levels[0..5].fill(Some(100));
    h.color_totals[0] = Some(500);
    w.lobby(2, 110, [500, 5, 5].map(Some));
    assert_eq!(w.known().1, Some(false), "the preview was gained at the level cap");
    assert_eq!(w.known().0[..5], [100; 5]);
}
