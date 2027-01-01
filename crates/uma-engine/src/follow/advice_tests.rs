use super::super::FollowMissing;
use super::*;
use uma_brain::{UafCandidate, UafDecisionSource};

fn decision(action: UafAction, points: &[(UafAction, Option<f64>)]) -> UafDecision {
    UafDecision {
        forecast: None,
        source: UafDecisionSource::Search { revision: "test".into(), rollouts: 1 },
        action, value_mean: 0., value_stdev: 0., value: 0., elapsed_ms: 1.,
        top_candidates: points.iter().map(|&(action, behind)| UafCandidate { action, policy_prob: 0., score: 0., behind }).collect(),
    }
}

fn train(slot: u8, consultation: UafConsultationKind) -> UafAction {
    UafAction::Train { slot, consultation }
}

#[test]
fn a_training_with_and_without_its_swap_is_one_line_and_the_chosen_one_comes_first() {
    use UafConsultationKind::{None as Plain, RedToBlue};
    let mut input = UafTurnInput::default();
    input.state.training_colors = [UafSportColor::Red, UafSportColor::Blue, UafSportColor::Red, UafSportColor::Yellow, UafSportColor::Blue].map(Some);
    input.state.consultations_remaining = Some(2);
    let advice = FollowAdvice::of_decision(&decision(train(0, RedToBlue), &[
        (train(1, Plain), None), (train(3, Plain), Some(90.)), (UafAction::Rest, Some(4.)), (train(0, Plain), Some(70.)), (train(0, RedToBlue), Some(0.)),
    ]), &input);
    let swap = FollowSwap { from: UafSportColor::Red, to: UafSportColor::Blue };
    assert_eq!((advice.kind, advice.slot, &advice.swaps[..]), (FollowKind::Consult, Some(0), &[swap][..]));
    let lines: Vec<_> = advice.options.iter().map(|o| (o.kind, o.slot, o.behind, o.chosen)).collect();
    assert_eq!(lines, [
        (FollowKind::Consult, Some(0), Some(0.), true), (FollowKind::Rest, None, Some(4.), false),
        (FollowKind::Train, Some(3), Some(90.), false), (FollowKind::Train, Some(1), None, false),
    ]);
    // Red joins the two blue ones.
    assert!(advice.reasons.contains(&reason("linked", Some(4.))));
    assert!(advice.reasons.contains(&reason("consultations_left", Some(2.))));
}

#[test]
fn the_next_step_is_one_page_and_never_a_second_tap_on_the_selected_training() {
    let missing = |codes: &[(&str, Option<usize>)]| FollowStatus {
        missing: codes.iter().map(|&(code, slot)| FollowMissing::new(code, slot, true)).collect(), ..Default::default()
    };
    let showing = |color_totals, scene, selected: Option<i32>, status: &FollowStatus| {
        let mut controls = ObservedControls { selected_training: selected, ..Default::default() };
        controls.uaf.lobby = Some(uma_vision::UafLobbyObservation { color_totals, ..Default::default() });
        next_step(scene, &controls, status, [1; 5], &Default::default()).map(|step| (step.code, step.slot))
    };
    let on = |scene, selected, status: &FollowStatus| showing([Some(158), Some(175), Some(101)], scene, selected, status);
    let named = |code: &str, slot| Some((code.to_owned(), slot));
    let two = missing(&[("training_slot", Some(1)), ("training_gain", Some(3))]);
    assert_eq!(on(SceneId::CultivationLobby, None, &two), named("open_training", None));
    assert_eq!(on(SceneId::Training, Some(0), &two), named("view_training", Some(1)));
    assert_eq!(on(SceneId::Training, Some(1), &two), named("view_training", Some(3)));
    assert_eq!(on(SceneId::Training, Some(3), &missing(&[("training_gain", Some(3))])), named("hold", Some(3)));
    let levels = missing(&[("training_slot", Some(1)), ("sport_level", None)]);
    assert_eq!(on(SceneId::CultivationLobby, None, &levels), named("open_overview", None));
    // The totals fade in last, and most often they settle the levels.
    assert_eq!(showing([None; 3], SceneId::CultivationLobby, None, &levels), named("open_training", None));
    let partial = [Some(64), None, Some(65)];
    assert_eq!(showing(partial, SceneId::CultivationLobby, None, &levels), named("open_training", None));
    // Once all previews are read, the overview itself can supply a hidden total.
    for code in ["sport_level", "color_totals"] {
        let only = missing(&[(code, None)]);
        assert_eq!(on(SceneId::Training, Some(1), &only), named("back_to_lobby", None));
        assert_eq!(showing(partial, SceneId::CultivationLobby, None, &only), named("open_overview", None));
        assert_eq!(on(SceneId::UafSportOverview, None, &only), named("hold", None));
    }
    assert_eq!(on(SceneId::UafSportOverview, None, &levels), named("hold", None));
    assert_eq!(on(SceneId::UafSportOverview, None, &two), named("close_page", None));
    let count = missing(&[("consultation_count", None)]);
    assert_eq!((on(SceneId::Training, Some(1), &count), on(SceneId::CultivationLobby, None, &count)),
        (named("hold", Some(1)), named("open_training", None)));
    // The staff are on none of the trainings this turn. The lobby would send the player back here.
    let staff = missing(&[("npc_bonds", None)]);
    assert_eq!((on(SceneId::Training, Some(1), &staff), on(SceneId::CultivationLobby, None, &staff)), (None, None));
    let seen = missing(&[("npc_bonds", None), ("npc_bonds", Some(2))]);
    assert_eq!(on(SceneId::Training, Some(1), &seen), named("view_training", Some(2)));
    assert_eq!(on(SceneId::CultivationLobby, None, &seen), named("open_training", None));
    // Nothing on any page helps, so the player is not sent around.
    assert_eq!(on(SceneId::Training, Some(1), &missing(&[("blue_factors", None)])), None);
}

#[test]
fn missing_history_does_not_hide_pages_that_still_have_something_to_read() {
    let at = |turn, scene, codes: &[&str]| {
        let missing = codes.iter().map(|code| FollowMissing::new(code, None, true)).collect();
        let status = FollowStatus { turn: Some(turn), missing, ..Default::default() };
        next_step(scene, &ObservedControls::default(), &status, [0; 5], &Default::default()).map(|step| step.code)
    };
    let (lobby, trainings, overview) = (SceneId::CultivationLobby, SceneId::Training, SceneId::UafSportOverview);
    let open = ["deck_overview", "training_slot", "sport_level", "tournament_wins"];
    assert_eq!(at(27, trainings, &open).as_deref(), Some("back_to_lobby"));
    assert_eq!(at(27, lobby, &open).as_deref(), Some("open_overview"));
    assert_eq!(at(27, overview, &open).as_deref(), Some("hold"));
    // After an outing all levels can be dated this turn while an earlier result is still open.
    let results = ["tournament_wins"];
    assert_eq!(at(26, trainings, &results).as_deref(), Some("back_to_lobby"));
    assert_eq!(at(26, lobby, &results).as_deref(), Some("open_overview"));
    assert_eq!(at(26, overview, &results).as_deref(), Some("hold"));
    assert_eq!(at(26, overview, &[]).as_deref(), Some("close_page"));
    assert_eq!(at(26, lobby, &[]), None);
    let lost = ["deck_overview", "training_slot", "sport_level", "tournament_wins_lost"];
    assert_eq!(at(27, lobby, &lost).as_deref(), Some("open_formation"));
    assert_eq!(at(27, trainings, &lost).as_deref(), Some("back_to_lobby"));
    assert_eq!(at(27, overview, &lost).as_deref(), Some("hold"));
    let history = ["tournament_wins_lost"];
    assert_eq!((at(27, trainings, &history), at(27, lobby, &history)), (None, None));
    assert_eq!(at(27, overview, &history).as_deref(), Some("close_page"));
    let mood = ["tournament_wins_lost", "mood"];
    assert_eq!(at(27, trainings, &mood).as_deref(), Some("back_to_lobby"));
    assert_eq!(at(27, lobby, &mood), None);
    let changed = ["career_changed"];
    assert_eq!(at(27, lobby, &changed).as_deref(), Some("open_formation"));
    assert_eq!(at(27, trainings, &changed).as_deref(), Some("back_to_lobby"));
    // The stat caps show the blue factors until the first inheritance.
    let blue = ["deck_overview", "blue_factors"];
    assert_eq!(at(30, lobby, &blue).as_deref(), Some("open_formation"));
    assert_eq!(at(31, lobby, &blue).as_deref(), Some("open_formation"));
    assert_eq!(at(31, trainings, &["blue_factors"]), None);
}

#[test]
fn exhausted_trainings_only_send_the_player_to_a_readable_page() {
    let controls = ObservedControls { selected_training: Some(0), ..Default::default() };
    let step = |turn, code, extra, badge| {
        let mut tracker = crate::vision_career::VisionCareerTracker::default();
        tracker.uaf.history.friend_badge = badge;
        let mut missing = vec![FollowMissing::new(code, None, true), FollowMissing::new("training_slot", Some(1), true)];
        if let Some(other) = extra { missing.push(FollowMissing::new(other, None, true)); }
        let status = FollowStatus { turn: Some(turn), missing, ..Default::default() };
        next_step(SceneId::Training, &controls, &status, [2; 5], &tracker).map(|s| s.code)
    };
    for (turn, code) in [(10, "blue_factors"), (20, "friend_stage"), (37, "friend_stage")] {
        assert_eq!(step(turn, code, None, Some(false)), None, "{turn} {code}");
        for readable in ["stat_cap", "max_vitality", "conditions"] {
            assert_eq!(step(turn, code, Some(readable), Some(false)).as_deref(), Some("back_to_lobby"));
        }
    }
    assert_eq!(step(37, "friend_stage", None, None), None);
    for badge in [None, Some(true)] {
        assert_eq!(step(20, "friend_stage", None, badge).as_deref(), Some("back_to_lobby"));
    }
}

#[test]
fn an_unread_bond_can_only_be_checked_on_the_open_training_with_that_portrait() {
    let mut tracker = crate::vision_career::VisionCareerTracker::default();
    let controls = ObservedControls {
        selected_training: Some(0),
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(20), ..Default::default() }),
        ..Default::default()
    };
    tracker.observe_frame("test", uma_core::SourceEpoch(1), "run", uma_core::ScenarioKind::Uaf, SceneId::Training, &controls);
    tracker.deck_slots[0] = Some(uma_vision::ObservedDeckSlot { slot: 0, card_id: Some(30188), limit_break: Some(1), live_vector: None });
    tracker.uaf.history.friend_unlisted = true;
    tracker.bundle.as_mut().unwrap().tiles[3] = Some(uma_vision::ObservedTileDetail {
        slot: 3, partners: vec![uma_vision::ObservedPartner { occupied: true, deck_slot: Some(0), ..Default::default() }],
        ..Default::default()
    });
    for (code, slot) in [("friend_stage", None), ("friend_encounter", None), ("support_bond", Some(0))] {
        let status = FollowStatus { turn: Some(20), missing: vec![FollowMissing::new(code, slot, true)], ..Default::default() };
        for (mask, views, want) in [(31, 1, step("view_training", Some(3))), (31, 2, None), (23, 1, None)] {
            tracker.bundle.as_mut().unwrap().target_mask = mask;
            assert_eq!(next_step(SceneId::Training, &controls, &status, [views; 5], &tracker), want);
        }
    }
}

/// 28 December, a player's video: the advice asked for the same training without end.
#[test]
fn a_training_is_named_twice_at_most_and_never_while_the_selected_one_is_unknown() {
    let status = |codes: &[(&str, usize)]| FollowStatus {
        missing: codes.iter().map(|&(code, slot)| FollowMissing::new(code, Some(slot), true)).collect(), ..Default::default()
    };
    let at = |scene, selected, status: &FollowStatus, views| {
        let controls = ObservedControls { selected_training: selected, ..Default::default() };
        next_step(scene, &controls, status, views, &Default::default()).map(|step| (step.code, step.slot))
    };
    let named = |code: &str, slot| Some((code.to_owned(), slot));
    let (lobby, trainings) = (SceneId::CultivationLobby, SceneId::Training);
    for code in ["training_person", "training_gain", "training_slot", "training_preview", "npc_bonds"] {
        let two = status(&[(code, 1), (code, 3)]);
        // Any of them could be the selected one, and a second tap starts it.
        assert_eq!(at(trainings, None, &two, [1; 5]), named("hold", None), "{code}");
        assert_eq!(at(trainings, Some(3), &two, [1; 5]), named("view_training", Some(1)));
        assert_eq!(at(trainings, Some(1), &two, [1, 2, 1, 1, 1]), named("view_training", Some(3)));
        let waits = if code == "training_person" { None } else { named("hold", Some(3)) };
        assert_eq!(at(trainings, Some(3), &two, [1, 2, 1, 2, 1]), waits);
        // Neither page has more to show, so nobody is sent around.
        assert_eq!(at(trainings, Some(0), &two, [2; 5]), None);
        assert_eq!(at(lobby, None, &two, [2; 5]), None);
        assert_eq!(at(lobby, None, &two, [1, 2, 1, 1, 1]), named("open_training", None));
    }
    // What another page shows is still asked for.
    let levels = FollowStatus { missing: vec![FollowMissing::new("training_gain", Some(1), true), FollowMissing::new("sport_level", None, true)], ..Default::default() };
    assert_eq!(at(trainings, Some(0), &levels, [2; 5]), named("back_to_lobby", None));
    assert_eq!(at(lobby, None, &levels, [2; 5]), named("open_overview", None));
}

#[test]
fn a_late_start_uses_each_preview_once_before_identifying_the_deck() {
    let mut tracker = crate::vision_career::VisionCareerTracker::default();
    let mut controls = ObservedControls {
        selected_training: Some(2),
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(26), ..Default::default() }),
        ..Default::default()
    };
    tracker.observe_frame("test", uma_core::SourceEpoch(1), "run", uma_core::ScenarioKind::Uaf, SceneId::Training, &controls);
    let mut status = FollowStatus { turn: Some(26), ..Default::default() };
    let next = |tracker: &_, controls: &_, status: &_| next_step(SceneId::Training, controls, status, [1; 5], tracker);
    for slot in [0, 1, 2, 4] {
        status.missing.push(FollowMissing::new("training_person", Some(slot), true));
    }
    status.missing.push(FollowMissing::new("training_preview", Some(0), true));
    status.missing.push(FollowMissing::new("support_card_id", Some(5), true));
    status.missing.push(FollowMissing::new("training_slot", Some(3), true));
    tracker.bundle.as_mut().unwrap().swept_mask = 0b10111;
    assert_eq!(next(&tracker, &controls, &status), step("view_training", Some(3)));
    status.missing.pop();
    tracker.bundle.as_mut().unwrap().swept_mask = 0b11111;
    for selected in [Some(3), Some(4), None] {
        controls.selected_training = selected;
        assert_eq!(next(&tracker, &controls, &status), step("back_to_lobby", None));
    }
    // Formation identifies three portraits. Only the last one really needs another look.
    status.missing.retain(|m| m.slot == Some(1));
    controls.selected_training = Some(3);
    assert_eq!(next(&tracker, &controls, &status), step("view_training", Some(1)));
    controls.selected_training = Some(1);
    assert_eq!(next(&tracker, &controls, &status), step("hold", Some(1)));
}

#[test]
fn details_follow_the_list_from_a_confirmed_top_to_the_last_status() {
    use uma_vision::{VisionTurnObservation, aptitude_status::TraineeStatus, trainee_conditions::ConditionPage};
    let mut tracker = crate::vision_career::VisionCareerTracker::default();
    tracker.uaf.event_text.by_hand = true;
    let mut read = |scene, page, want: Option<&str>| {
        let controls = ObservedControls {
            hud_turn: (scene == SceneId::CultivationLobby).then(|| VisionTurnObservation { turn: Some(5), ..Default::default() }),
            trainee_status: (scene == SceneId::SystemModal).then(TraineeStatus::default),
            trainee_conditions: page, ..Default::default()
        };
        tracker.observe_frame("test", uma_core::SourceEpoch(1), "run", uma_core::ScenarioKind::Uaf, scene, &controls);
        let mut missing = vec![FollowMissing::new("aptitudes", None, false)];
        if tracker.bundle.as_ref().unwrap().conditions.is_none() {
            missing.push(FollowMissing::new("conditions", None, true));
        }
        let status = FollowStatus { missing, turn: Some(5), ..Default::default() };
        let next = next_step(scene, &controls, &status, [0; 5], &tracker);
        assert_eq!(next.as_ref().map(|s| s.code.as_str()), want);
    };
    let (lobby, details) = (SceneId::CultivationLobby, SceneId::SystemModal);
    let page = |ids: &[u8], at_top, at_bottom| Some(ConditionPage { ids: ids.into(), at_top, at_bottom, drag: [(0, 0); 2] });
    let top = || page(&[8, 25], true, false);
    let middle = || page(&[25, 26], false, false);
    let end = || page(&[26, 6], false, true);
    read(lobby, None, Some("open_details"));
    read(details, None, Some("check_status"));
    read(details, top(), Some("hold"));
    // Following the old prompt on the first frame skipped the start.
    read(details, middle(), Some("hold"));
    read(details, middle(), Some("scroll_up"));
    read(details, top(), Some("hold"));
    read(details, top(), Some("scroll_down"));
    read(details, end(), Some("hold"));
    read(details, end(), Some("scroll_up"));
    read(details, middle(), Some("hold"));
    read(details, middle(), Some("scroll_down"));
    read(details, end(), Some("hold"));
    read(details, end(), Some("close_page"));
    read(lobby, None, None);
}

/// A missed tournament followed by an outing dated every old level as current.
/// An empty first picture of the overview then sent the player straight back.
#[test]
fn overview_after_an_outing_waits_for_the_missing_result_and_does_not_reopen() {
    use crate::vision_career::VisionCareerTracker;
    use uma_core::{ScenarioKind, SourceEpoch};
    use uma_vision::{UafLobbyObservation, UafSportOverviewObservation, VisionTurnObservation};
    let mut t = VisionCareerTracker::default();
    let lobby = |turn, totals| {
        let mut page = ObservedControls {
            hud_turn: Some(VisionTurnObservation { turn: Some(turn), ..Default::default() }), ..Default::default()
        };
        page.uaf.lobby = Some(UafLobbyObservation { color_totals: totals, ..Default::default() });
        page
    };
    let show = |t: &mut VisionCareerTracker, scene, page: &ObservedControls| {
        t.observe_frame("test", SourceEpoch(1), "run", ScenarioKind::Uaf, scene, page);
        let b = t.bundle.as_ref().unwrap();
        let h = &t.uaf.history;
        let input = h.build_input(b, t.build_rule_turn(), &t.deck_slots, &t.card_bonds, None, None);
        let needs = crate::vision_uaf_reading::ReadingNeeds::inspect(t, &input, None);
        let status = FollowStatus { turn: Some(b.turn), missing: needs.items, ..Default::default() };
        next_step(scene, page, &status, [0; 5], t).map(|s| s.code)
    };
    let home = SceneId::CultivationLobby;
    show(&mut t, home, &lobby(23, [Some(56), Some(60), Some(60)]));
    let mut levels = [Some(12); 15];
    levels[0] = Some(8);
    t.uaf.history.apply_sport_levels(23, levels, true);
    show(&mut t, home, &lobby(25, [Some(59), Some(60), Some(60)]));
    let mut played = crate::follow::played::Played::default();
    played.note(&mut t, SceneId::Outing, &ObservedControls::default());
    let totals = [Some(64), Some(65), Some(65)];
    let next = lobby(26, totals);
    played.end_turn(&mut t, &next);
    assert_eq!(show(&mut t, home, &next).as_deref(), Some("open_overview"));
    let mut panel = ObservedControls::default();
    panel.uaf.overview = Some(UafSportOverviewObservation { visible: true, color_totals: totals, ..Default::default() });
    assert_eq!(show(&mut t, SceneId::UafSportOverview, &panel).as_deref(), Some("hold"));
    assert!(t.uaf.history.needs_overview_peek(26));
    levels = [Some(13); 15];
    levels[0] = Some(12);
    panel.uaf.overview.as_mut().unwrap().sport_levels = levels;
    assert_eq!(show(&mut t, SceneId::UafSportOverview, &panel).as_deref(), Some("close_page"));
    assert_ne!(show(&mut t, home, &next).as_deref(), Some("open_overview"));
    assert!(!t.uaf.history.needs_overview_peek(26));
}
