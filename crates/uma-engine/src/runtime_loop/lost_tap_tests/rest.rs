//! A rest that the game asks about before it takes the turn.
use super::*;

const REST: Point = (90, 740);

/// 28 December: the career stood still in front of "休息&外出确认" in summer camp.
#[test]
fn a_rest_in_camp_is_confirmed_and_the_career_goes_on() {
    let mut game = Game::new(61, AppConfig::default());
    let lobby = ObservedControls {
        turn_options: vec![crate::flow::TurnOption { train: 6, target: REST, visual_score: None, consumes: None }],
        restriction: Some(uma_brain::TrainingRestriction::Unrestricted),
        ..Default::default()
    };
    game.see(0, SceneId::CultivationLobby, &lobby);
    let identity = game.svc.snapshot().game.unwrap().identity;
    swap::choose(&mut game.svc.runtime.lock().unwrap(), identity, uma_core::UafAction::Rest);
    assert_eq!(game.see(400, SceneId::CultivationLobby, &lobby), [REST], "{}", game.intent());
    let question = ObservedControls { continue_button: Some(ACCEPT), ..Default::default() };
    let tag = Some(0xF000 + uma_vision::universal_modal::SUMMER_REST_TAG);
    assert_eq!(game.show(1_400, SceneId::RaceResult, tag, true, &question), [ACCEPT], "{}", game.intent());
    assert_eq!(game.show(1_700, SceneId::RaceResult, tag, true, &question), [], "{}", game.intent());
    game.turn = 62;
    game.see(9_000, SceneId::CultivationLobby, &lobby);
    assert_eq!(game.svc.snapshot().game.unwrap().turn, 62);
    assert_eq!(game.receipts(), [], "a rest spends nothing that needs a receipt");
}
