use super::*;
use crate::follow::advice::FollowSwap;

/// In the window the page says whether the pair on screen is the advised one.
#[test]
fn the_consultation_window_names_the_next_tap_of_the_advised_swap() {
    use UafSportColor::{Blue, Red, Yellow};
    let advice = FollowAdvice {
        slot: Some(4), swaps: vec![FollowSwap { from: Blue, to: Red }], ..FollowAdvice::new(FollowKind::Consult)
    };
    let plan = || SwapPlan { advice: advice.clone(), begun: false, board: [Blue, Yellow, Red, Blue, Red].map(Some) };
    let follow = FollowTraining { plan: Some(plan()), ..Default::default() };
    let step = |after: [UafSportColor; 5], confirm| {
        let mut controls = ObservedControls::default();
        controls.uaf.consultation = Some(uma_vision::UafConsultationObservation {
            modal_visible: true, is_confirm_submodal: confirm, after_board: after.map(Some), ..Default::default()
        });
        let mut status = FollowStatus::default();
        follow.consultation(&controls, &mut status);
        (status.advice.unwrap().kind, status.next.unwrap().code)
    };
    let (right, wrong) = ([Red, Yellow, Red, Red, Red], [Yellow, Yellow, Red, Yellow, Red]);
    assert_eq!(step(wrong, false), (FollowKind::Consult, "select_swap".into()));
    assert_eq!(step(right, false), (FollowKind::Consult, "confirm_swap".into()));
    assert_eq!(step(right, true), (FollowKind::Consult, "confirm_swap".into()));
    assert_eq!(step(wrong, true), (FollowKind::Consult, "cancel_swap".into()));
}

#[test]
fn a_turn_that_belongs_to_a_race_needs_no_training_and_keeps_its_owner_on_every_page() {
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    let mut follow = FollowTraining::default();
    let epoch = SourceEpoch(1);
    let owner = (FollowKind::Race, "goal_race");
    let game = capture(&mut follow, &mut rt, "test", epoch, SceneId::CultivationLobby, &hud(31));
    let (status, _) = follow.observe(&rt, &game, SceneId::CultivationLobby, &hud(31), &cfg, None, Some(owner));
    let game = capture(&mut follow, &mut rt, "test", epoch, SceneId::Training, &tile(31, 0));
    let (training, _) = follow.observe(&rt, &game, SceneId::Training, &tile(31, 0), &cfg, None, None);
    for status in [status, training] {
        let advice = status.advice.unwrap();
        assert_eq!((status.phase, status.turn, advice.kind), (FollowPhase::Ready, Some(31), FollowKind::Race));
        assert!(status.missing.is_empty() && follow.race_day());
    }
    let game = capture(&mut follow, &mut rt, "test", epoch, SceneId::CultivationLobby, &hud(32));
    let (next, _) = follow.observe(&rt, &game, SceneId::CultivationLobby, &hud(32), &cfg, None, None);
    assert_eq!((next.phase, next.advice), (FollowPhase::Collecting, None));
}

struct Board { follow: FollowTraining, rt: RuntimeController }

impl Board {
    /// The page is shown once. Returns the trainings that are known afterwards.
    fn see(&mut self, controls: &ObservedControls) -> u8 {
        capture(&mut self.follow, &mut self.rt, "test", SourceEpoch(1), SceneId::Training, controls);
        self.rt.vision_tracker.bundle.as_ref().unwrap().swept_mask
    }

    fn gains(&self, slot: usize) -> [Option<u16>; 5] {
        self.rt.vision_tracker.bundle.as_ref().unwrap().tiles[slot].as_ref().unwrap().stat_gains
    }
}

fn board() -> Board {
    Board { follow: FollowTraining::default(), rt: RuntimeController::from_config(&AppConfig::default()) }
}

/// 25 Dec, turn 9: the count 1 was read as 0 for one picture, and four trainings were forgotten.
#[test]
fn a_lower_count_over_the_same_cards_is_no_consultation() {
    let mut board = board();
    board.see(&tile(9, 0));
    assert_eq!(board.see(&tile(9, 1)), 0b11);
    let mut misread = tile(9, 2);
    misread.uaf.training.as_mut().unwrap().consultations_remaining = Some(0);
    assert_eq!(board.see(&misread), 0b111);
    assert_eq!(board.see(&tile(9, 3)), 0b1111);
    assert_eq!(board.rt.vision_tracker.uaf.history.consultations_remaining, Some(3));
    assert_eq!(board.rt.vision_tracker.uaf.history.consulted_steps_this_turn, 0);
    // A consultation changes a card with the count.
    let mut swapped = tile(9, 3);
    let page = swapped.uaf.training.as_mut().unwrap();
    (page.consultations_remaining, page.training_colors[0]) = (Some(2), Some(UafSportColor::Blue));
    assert_eq!(board.see(&swapped), 0b1000);
    assert_eq!(board.rt.vision_tracker.uaf.history.consultations_remaining, Some(2));
    assert_eq!(board.rt.vision_tracker.uaf.history.consulted_steps_this_turn, 1);
}

/// R8.3 was trained to make a swap and its training as one choice.
#[test]
fn the_training_chosen_with_a_swap_stays_advised_only_on_the_expected_board() {
    use UafSportColor::{Blue, Red, Yellow};
    let start = |swaps: Vec<FollowSwap>, before: [UafSportColor; 5]| {
        let advice = FollowAdvice { slot: Some(4), swaps, ..FollowAdvice::new(FollowKind::Consult) }
            .because("stat_gain", Some(30.)).because("linked", Some(5.));
        let mut board = board();
        let mut first = tile(9, 0);
        first.uaf.training.as_mut().unwrap().training_colors = before.map(Some);
        board.see(&first);
        board.follow.plan = Some(SwapPlan { advice, begun: false, board: before.map(Some) });
        board
    };
    let advised = |board: &mut Board, count, colors: [UafSportColor; 5]| {
        let mut page = tile(9, 0);
        let t = page.uaf.training.as_mut().unwrap();
        (t.consultations_remaining, t.training_colors) = (Some(count), colors.map(Some));
        let game = capture(&mut board.follow, &mut board.rt, "test", SourceEpoch(1), SceneId::Training, &page);
        let (status, _) = board.follow.observe(&board.rt, &game, SceneId::Training, &page, &AppConfig::default(), None, None);
        status.advice.map(|a| (a.kind, a.slot, a.swaps.len(), a.reasons.into_iter().map(|r| r.code).collect::<Vec<_>>()))
    };
    let kept = |kind, swaps, reasons: &[&str]| Some((kind, Some(4), swaps, reasons.iter().map(|r| (*r).to_owned()).collect()));
    let red_to_blue = || FollowSwap { from: Red, to: Blue };

    let mut changed = start(vec![red_to_blue()], [Red; 5]);
    let mut new_page = tile(9, 0);
    new_page.uaf.training.as_mut().unwrap().training_colors = [Some(Blue); 5];
    changed.see(&new_page);
    assert!(changed.follow.plan.is_some(), "a flash without levels cannot replace the board");
    new_page.uaf.training.as_mut().unwrap().tile_sport_levels = [Some(12); 5];
    changed.see(&new_page);
    assert!(changed.follow.plan.is_none(), "an unstarted plan belongs to the original board");

    let mut one = start(vec![red_to_blue()], [Red; 5]);
    let done = kept(FollowKind::Train, 0, &["linked", "chosen_with_swap"]);
    assert_eq!(advised(&mut one, 2, [Blue; 5]), done);
    assert_eq!(advised(&mut one, 2, [Blue; 5]), done);
    // Another swap by the player is not part of it.
    assert_eq!(advised(&mut one, 1, [Yellow; 5]), None);

    let mut other = start(vec![red_to_blue()], [Red; 5]);
    assert_eq!(advised(&mut other, 2, [Blue, Blue, Yellow, Blue, Blue]), None);

    let before = [Red, Yellow, Red, Yellow, Blue];
    let mut two = start(vec![red_to_blue(), FollowSwap { from: Yellow, to: Blue }], before);
    assert_eq!(advised(&mut two, 2, [Blue, Yellow, Blue, Yellow, Blue]).map(|a| (a.0, a.2)), Some((FollowKind::Consult, 1)));
    assert_eq!(advised(&mut two, 1, [Blue; 5]).map(|a| (a.0, a.2)), Some((FollowKind::Train, 0)));

    // The count on the lobby has changed. Do not repeat the swap in the window
    // before the trainings show which cards it changed.
    let mut pending = start(vec![red_to_blue()], [Red; 5]);
    pending.follow.plan.as_mut().unwrap().advice.reasons.push(crate::follow::advice::reason("encounter_agrees", None));
    let mut lobby = hud(9);
    lobby.uaf.lobby = Some(uma_vision::UafLobbyObservation { consultations_remaining: Some(2), ..Default::default() });
    let mut modal = ObservedControls::default();
    modal.uaf.consultation = Some(uma_vision::UafConsultationObservation {
        modal_visible: true, after_board: [Some(Blue); 5], ..Default::default()
    });
    for (scene, page, want) in [(SceneId::CultivationLobby, lobby, "open_training"), (SceneId::UafConsultation, modal, "close_page")] {
        let game = capture(&mut pending.follow, &mut pending.rt, "test", SourceEpoch(1), scene, &page);
        let (status, _) = pending.follow.observe(&pending.rt, &game, scene, &page, &AppConfig::default(), None, None);
        assert_eq!(status.next.unwrap().code, want);
    }
    assert_eq!(advised(&mut pending, 2, [Blue; 5]),
        kept(FollowKind::Train, 0, &["linked", "encounter_agrees", "chosen_with_swap"]));
}

/// 25 Dec, turn 22: one number flickered, and every change started the search again.
#[test]
fn two_equal_readings_hold_until_another_training_is_shown() {
    let mut board = board();
    let mut other = tile(9, 1);
    other.selected_tile_detail.as_mut().unwrap().stat_gains[4] = Some(9);
    for page in [&other, &tile(9, 1), &tile(9, 1), &other, &other] { board.see(page); }
    assert_eq!(board.gains(1), [Some(4); 5]);
    board.see(&tile(9, 2));
    board.see(&other);
    assert_eq!(board.gains(1)[4], Some(9));
}

/// 26 December, turns 7, 20, 33, 38, 42, 43, 67 and 73: a bond or a hint mark was read
/// differently, and the advice was gone while the player tapped it.
#[test]
fn the_advice_stays_until_the_search_has_judged_the_new_reading() {
    let asked = |skill_pt, left, decision: Result<UafAction, &str>| {
        let mut input = UafTurnInput { skill_pt: Some(skill_pt), ..Default::default() };
        (input.state.training_colors, input.state.consultations_remaining) = ([Some(UafSportColor::Red); 5], Some(left));
        Cached { input, decision: decision.map(|action| UafDecision {
            forecast: None,
            source: uma_brain::UafDecisionSource::Search { revision: "test".into(), rollouts: 1 }, action,
            value_mean: 0., value_stdev: 0., value: 0., elapsed_ms: 1., top_candidates: Vec::new(),
        }).map(Answer::Full).map_err(str::to_owned) }
    };
    let mut follow = FollowTraining::default();
    let shown = |follow: &FollowTraining| follow.cached.as_ref().map(|c| c.decision.as_ref().unwrap().action().unwrap());
    let pending = Err(uma_brain::UAF_SEARCH_PENDING);
    assert!(!follow.answered(asked(100, 3, pending)) && follow.cached.is_none());
    assert!(follow.answered(asked(100, 3, Ok(UafAction::Rest))));
    for reason in [uma_brain::UAF_SEARCH_PENDING, "uaf_search_no_answer", "uaf_search_timeout"] {
        assert!(!follow.answered(asked(101, 3, Err(reason))));
        assert_eq!(shown(&follow), Some(UafAction::Rest), "{reason}");
    }
    assert!(follow.answered(asked(101, 3, Ok(UafAction::Outing))));
    assert_eq!(shown(&follow), Some(UafAction::Outing));
    // Other cards make the old choice worthless.
    assert!(!follow.answered(asked(101, 2, pending)) && follow.cached.is_none());
    for change in 0..6 {
        let train = UafAction::Train { slot: 3, consultation: uma_core::UafConsultationKind::None };
        assert!(follow.answered(asked(100, 3, Ok(train))));
        let mut now = asked(101, 3, pending);
        match change {
            0 => now.input.allowed_train_mask &= !(1 << 3),
            1 => now.input.locked_training_id = Some(1),
            2 => now.input.state.training_colors[1] = Some(UafSportColor::Blue),
            3 => now.input.turn += 1,
            4 => now.input.allowed_train_mask &= !(1 << 1),
            _ => now.input.consulted_steps += 1,
        }
        assert!(!follow.answered(now) && follow.cached.is_none(), "change {change}");
    }
    // A program that is broken, or refuses the board, would only say so again.
    for reason in ["uaf_search_exited", "uaf_search_start: missing", "uaf_search_invalid: stats/caps"] {
        assert!(follow.answered(asked(101, 2, Err(reason))));
        assert_eq!(follow.cached.as_ref().unwrap().decision.as_ref().err().map(String::as_str), Some(reason));
    }
}

#[test]
fn the_companion_choice_keeps_the_outing_estimate_visible() {
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    let mut follow = crate::follow::FollowSession::default();
    let game = capture(&mut follow.training, &mut rt, "test", SourceEpoch(1), SceneId::Training, &tile(9, 0));
    follow.training.cached = Some(Cached {
        input: UafTurnInput { turn: 9, ..Default::default() },
        decision: Ok(Answer::Compared(UafAction::Outing, "history_comparison")),
    });
    let list = ObservedControls {
        continue_button: Some((12, 18)), outing: uma_vision::ObservedOutingModal {
            buttons: vec![(0, (12, 18))], trainee_tap: Some((12, 18)), ..Default::default()
        }, ..Default::default()
    };
    let r = follow.observe(&mut rt, &game, SceneId::Outing, &list, &cfg, None);
    let choice = r.status.advice.unwrap();
    assert_eq!(choice.kind, FollowKind::OutingAlone);
    assert!(choice.reasons.iter().any(|r| r.code == "history_comparison"));
    assert!(r.advice.is_none());
}

/// One lobby picture was taken for a tournament. The next one shows that nothing is due.
#[test]
fn every_lobby_picture_says_anew_who_owns_the_turn() {
    let cfg = AppConfig::default();
    let mut board = board();
    let mut show = |scene, controls: &ObservedControls, owner| {
        let game = capture(&mut board.follow, &mut board.rt, "test", SourceEpoch(1), scene, controls);
        board.follow.observe(&board.rt, &game, scene, controls, &cfg, None, owner).0.advice.map(|advice| advice.kind)
    };
    let due = Some((FollowKind::Tournament, "tournament"));
    assert_eq!(show(SceneId::CultivationLobby, &hud(31), due), Some(FollowKind::Tournament));
    assert_eq!(show(SceneId::Training, &tile(31, 0), None), Some(FollowKind::Tournament));
    assert_eq!(show(SceneId::CultivationLobby, &hud(31), None), None);
    assert_eq!(show(SceneId::Training, &tile(31, 0), None), None);
}

/// One card on two trainings: one portrait was taken for somebody else.
#[test]
fn a_doubled_portrait_is_looked_at_again_once_and_a_better_reading_settles_it() {
    use uma_vision::ObservedPartner;
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    rt.card_db = Some(uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().cards);
    let mut follow = FollowTraining::default();
    let epoch = SourceEpoch(1);
    capture(&mut follow, &mut rt, "test", epoch, SceneId::CultivationLobby, &hud(1));
    rt.vision_tracker.deck_slots = std::array::from_fn(|slot| Some(ObservedDeckSlot {
        slot, card_id: Some([30187, 30173, 30175, 30141, 30161, 30160][slot]), limit_break: Some(4), live_vector: None,
    }));
    rt.vision_tracker.uaf.deck_seen = true;
    let mut show = |slot: usize, person: Option<usize>| {
        let mut page = tile(1, slot);
        page.selected_tile_detail.as_mut().unwrap().partners = person.map(|who| ObservedPartner {
            occupied: true, deck_slot: Some(who), bond_pct: Some(50), is_rainbow: Some(false), ..Default::default()
        }).into_iter().collect();
        let game = capture(&mut follow, &mut rt, "test", epoch, SceneId::Training, &page);
        let (status, _) = follow.observe(&rt, &game, SceneId::Training, &page, &cfg, None, None);
        let doubled: Vec<_> = status.missing.iter().filter(|m| m.code == "training_person").filter_map(|m| m.slot).collect();
        // The other gaps of this small career are no part of the question.
        let only = FollowStatus { missing: status.missing.into_iter().filter(|m| m.code == "training_person").collect(), ..Default::default() };
        let next = crate::follow::advice::next_step(SceneId::Training, &page, &only, follow.views.0, &rt.vision_tracker);
        (doubled, next.map(|step| (step.code, step.slot)))
    };
    let named = |code: &str, slot| Some((code.to_owned(), Some(slot)));
    for slot in [0, 1, 2, 4] {
        assert_eq!(show(slot, (slot == 1).then_some(1)), (vec![], None));
    }
    assert_eq!(show(3, Some(1)), (vec![1, 3], named("view_training", 1)));
    assert_eq!(show(1, Some(1)), (vec![1, 3], named("view_training", 3)));
    // Both were opened twice. The advice waits, but it does not send the player around.
    for _ in 0..3 {
        assert_eq!(show(3, Some(1)), (vec![1, 3], None));
    }
    assert_eq!(show(0, None), (vec![1, 3], None));
    // The player opens it once more and the portrait is read rightly.
    assert_eq!(show(3, Some(2)), (vec![], None));
}
