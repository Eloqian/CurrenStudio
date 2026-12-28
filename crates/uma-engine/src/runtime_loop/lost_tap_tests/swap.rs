//! A sport swap is settled by the page the game returns to.
use super::*;
use uma_core::UafSportColor::{self, *};

/// The turn is read and `RedToBlue` is planned from `before` with `count` uses left.
fn planned(turn: u16, before: [UafSportColor; 5], count: u8) -> Game {
    let mut game = Game::new(turn, AppConfig::default());
    game.see(0, SceneId::CultivationLobby, &Default::default());
    game.see(200, SceneId::Training, &training(Some(count), before.map(Some)));
    let identity = game.svc.snapshot().game.unwrap().identity;
    {
        let mut rt = game.svc.runtime.lock().unwrap();
        assert!(rt.router.uaf.plan_consultation(&identity.run_id, turn, uma_core::UafConsultationKind::RedToBlue, count, before, 0));
        choose(&mut rt, identity, uma_core::UafAction::Train { slot: 0, consultation: uma_core::UafConsultationKind::RedToBlue });
    }
    game
}

/// The whole turn was read, and this came out of it.
pub(super) fn choose(rt: &mut crate::runtime_parity::state::RuntimeController, identity: uma_core::SnapshotIdentity, action: uma_core::UafAction) {
    let turn = rt.vision_tracker.bundle.as_ref().unwrap().turn;
    rt.vision_tracker.uaf.reading.bind(&identity.run_id, turn, 0);
    rt.vision_tracker.uaf.reading.decided = Some(crate::vision_uaf_reading::Decided::fixture(identity, action));
}

fn training(remaining: Option<u8>, colors: [Option<UafSportColor>; 5]) -> ObservedControls {
    let mut page = ObservedControls {
        restriction: Some(uma_brain::TrainingRestriction::Unrestricted), ..Default::default()
    };
    page.uaf.training = Some(uma_vision::UafTrainingObservation {
        consultations_remaining: remaining, training_colors: colors, ..Default::default()
    });
    page
}

fn lobby(remaining: Option<u8>) -> ObservedControls {
    let mut page = ObservedControls::default();
    page.uaf.lobby = Some(uma_vision::UafLobbyObservation {
        consultations_remaining: remaining, consultation_button: Some(NEXT), ..Default::default()
    });
    page
}

fn confirm(before: [UafSportColor; 5], after: [UafSportColor; 5], count: u8) -> ObservedControls {
    let mut page = ObservedControls::default();
    page.uaf.consultation = Some(uma_vision::UafConsultationObservation {
        modal_visible: true, is_confirm_submodal: true, remaining: Some(count), projected_remaining: Some(count - 1),
        current_board: before.map(Some), after_board: after.map(Some),
        confirm_button: Some(ACCEPT), cancel_button: Some(CANCEL), ..Default::default()
    });
    page
}

const SUBMODAL: Option<u16> = Some(uma_vision::UAF_SUBPAGE_CONSULT_CONFIRM);

#[test]
fn a_swap_settled_without_a_readable_count_leaves_nothing_pending() {
    let (before, after) = ([Red, Yellow, Red, Blue, Blue], [Blue, Yellow, Blue, Blue, Blue]);
    let mut game = planned(38, before, 1);
    let page = confirm(before, after, 1);
    assert_eq!(game.show(500, SceneId::UafConsultation, SUBMODAL, true, &page), [ACCEPT], "{}", game.intent());
    // The count is read first, one colour is not. Then the colours are read and the count is not.
    let mut half = after.map(Some);
    half[2] = None;
    game.see(1_500, SceneId::Training, &training(Some(0), half));
    assert_eq!(game.receipts(), [None]);
    game.see(1_800, SceneId::Training, &training(None, after.map(Some)));
    assert_eq!(game.receipts(), [Some("uaf-consult-settled-1-red-to-blue".into())]);
    game.see(2_100, SceneId::Training, &training(None, after.map(Some)));
    assert!(!game.intent().contains("uaf_input_incomplete"), "{}", game.intent());
    let rt = game.svc.runtime.lock().unwrap();
    assert!(!rt.router.uaf.has_pending());
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 1);
    assert_eq!(rt.vision_tracker.uaf.history.consultations_remaining, Some(0));
}

/// 24 December, 16:45:10 to 16:46:12, turn 42: the swap was opened from the lobby and
/// returned there with the count at 1 instead of 2. It stayed open until a restart.
#[test]
fn a_swap_opened_from_the_lobby_settles_by_the_lower_count() {
    let (before, after) = ([Blue, Blue, Blue, Red, Blue], [Blue; 5]);
    let mut game = planned(42, before, 2);
    assert_eq!(game.see(400, SceneId::CultivationLobby, &lobby(Some(2))), [NEXT], "{}", game.intent());
    let page = confirm(before, after, 2);
    assert_eq!(game.show(2_400, SceneId::UafConsultation, SUBMODAL, true, &page), [ACCEPT], "{}", game.intent());
    // The old count and an unread one prove nothing.
    for (ms, count) in [(4_000, Some(2)), (4_300, None), (4_600, Some(0))] {
        assert_eq!(game.see(ms, SceneId::CultivationLobby, &lobby(count)), [], "{}", game.intent());
        assert_eq!(game.receipts(), [None], "{count:?}");
    }
    game.see(4_900, SceneId::CultivationLobby, &lobby(Some(1)));
    assert_eq!(game.receipts(), [Some("uaf-consult-lobby-2-red-to-blue".into())]);
    game.see(5_200, SceneId::CultivationLobby, &lobby(Some(1)));
    assert!(!game.intent().contains("receipt"), "{}", game.intent());
    let rt = game.svc.runtime.lock().unwrap();
    assert!(!rt.router.uaf.has_pending());
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 1);
    let history = &rt.vision_tracker.uaf.history;
    assert_eq!((history.consultations_remaining, history.training_colors), (Some(1), after.map(Some)));
    // The trainings are read again with the new colours.
    assert!(!rt.vision_tracker.bundle.as_ref().unwrap().sweep_complete);
}

fn selected(slot: i32, page: &ObservedControls) -> ObservedControls {
    let mut page = page.clone();
    page.selected_training = Some(slot);
    page.turn_options = (0..5).map(|train| crate::flow::TurnOption {
        train, target: (100 * train + 50, 900), visual_score: None, consumes: None,
    }).collect();
    page.selected_tile_detail = Some(uma_vision::ObservedTileDetail {
        slot: slot as usize, stat_gains: [Some(4); 5], skill_pt_gain: Some(3), fail_rate: Some(0), ..Default::default()
    });
    page
}

/// `RedToBlue` was chosen together with training 3 and has just been settled.
fn swapped_for_three(before: [UafSportColor; 5], after: [UafSportColor; 5]) -> Game {
    let mut game = Game::new(38, AppConfig::default());
    let mut start = ObservedControls { illness: Some(false), ..Default::default() };
    start.hud_turn.get_or_insert_default().vital_pct = Some(80.);
    game.see(0, SceneId::CultivationLobby, &start);
    game.see(200, SceneId::Training, &training(Some(3), before.map(Some)));
    let identity = game.svc.snapshot().game.unwrap().identity;
    {
        let mut rt = game.svc.runtime.lock().unwrap();
        let kind = uma_core::UafConsultationKind::RedToBlue;
        assert!(rt.router.uaf.plan_consultation(&identity.run_id, 38, kind, 3, before, 0));
        rt.router.uaf.promise(3, kind, 0);
        choose(&mut rt, identity, uma_core::UafAction::Train { slot: 3, consultation: kind });
    }
    assert_eq!(game.show(500, SceneId::UafConsultation, SUBMODAL, true, &confirm(before, after, 3)), [ACCEPT], "{}", game.intent());
    game
}

/// R8.3 chooses a swap and its training together, so the other trainings are not opened again.
#[test]
fn after_a_swap_only_the_training_chosen_with_it_is_read_and_started() {
    let (before, after) = ([Red, Yellow, Red, Blue, Blue], [Blue, Yellow, Blue, Blue, Blue]);
    let mut game = swapped_for_three(before, after);
    let page = training(Some(2), after.map(Some));
    let mut touches = game.see(1_500, SceneId::Training, &selected(0, &page));
    touches.extend(game.see(1_800, SceneId::Training, &selected(0, &page)));
    assert_eq!(touches, [(350, 900)], "{}", game.intent());
    // The tap is still on its way. A second one could start the training unread.
    assert_eq!(game.see(1_900, SceneId::Training, &selected(0, &page)), []);
    assert_eq!(game.see(2_300, SceneId::Training, &selected(3, &page)), [(350, 900)], "{}", game.intent());
    assert!(game.intent().contains("turn-38-action-3"), "{}", game.intent());
}

#[test]
fn a_board_that_differs_from_the_plan_is_read_from_the_start() {
    let (before, after) = ([Red, Yellow, Red, Blue, Blue], [Blue, Yellow, Blue, Blue, Blue]);
    let mut game = swapped_for_three(before, after);
    game.see(1_500, SceneId::Training, &selected(3, &training(Some(2), after.map(Some))));
    let mut changed = after.map(Some);
    changed[1] = Some(Red);
    let page = selected(3, &training(Some(2), changed));
    let mut touches = Vec::new();
    for ms in [1_800, 2_100, 2_400] { touches.extend(game.see(ms, SceneId::Training, &page)); }
    assert!(!game.intent().contains("turn-38-action"), "{}", game.intent());
    assert!(!touches.contains(&(350, 900)), "{touches:?} {}", game.intent());
}
