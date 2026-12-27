//! The answers of an event are drawn before its title.
use super::*;

const FIRST: Point = (360, 719);
const SECOND: Point = (360, 831);

fn event(title: Option<&str>, answers: usize) -> ObservedControls {
    ObservedControls {
        event_title_ocr: title.map(Into::into),
        event_row_count: Some(answers),
        choice_buttons: [(0, FIRST), (1, SECOND)][..answers].to_vec(),
        ..Default::default()
    }
}

/// The player wants the second answer of 粗人.
fn game() -> Game {
    game_with(Default::default())
}

fn game_with(mode: uma_core::EventRewardMode) -> Game {
    let mut cfg = AppConfig::default();
    cfg.parity.event_reward_mode = mode;
    cfg.events.overrides.insert(501016514, 1);
    let mut game = Game::new(30, cfg);
    game.svc.load_game_data(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data")).unwrap();
    game.see(0, SceneId::CultivationLobby, &Default::default());
    game
}

/// 24 December, 14:55:54: two pictures showed both answers without the title, and the
/// first answer was taken at once.
#[test]
fn an_event_waits_for_its_title_before_it_is_answered() {
    use uma_core::EventRewardMode::*;
    // Always taking the first answer still leaves this event to the player's own choice.
    for mode in [Smart, AlwaysFirst] {
        let mut game = game_with(mode);
        for ms in [1_000, 1_200] {
            assert_eq!(game.see(ms, SceneId::EventChoice, &event(None, 2)), [], "{mode:?}: {}", game.intent());
        }
        assert_eq!(game.see(1_400, SceneId::EventChoice, &event(Some("粗人"), 2)), [SECOND], "{mode:?}: {}", game.intent());
    }
}

#[test]
fn a_title_that_never_appears_holds_an_event_only_for_a_few_pictures() {
    let mut game = game();
    for start in [1_000, 10_000] {
        for n in 0..4 {
            assert_eq!(game.see(start + n * 200, SceneId::EventChoice, &event(None, 2)), [], "{}", game.intent());
            // A moving picture in between does not start the count again.
            game.show(start + n * 200 + 100, SceneId::Unknown, None, false, &Default::default());
        }
        assert_eq!(game.see(start + 800, SceneId::EventChoice, &event(None, 2)), [FIRST], "{}", game.intent());
        // The next event gets its own time.
        game.see(start + 5_000, SceneId::CultivationLobby, &Default::default());
    }
}

#[test]
fn a_single_answer_or_an_unknown_title_needs_no_wait() {
    for page in [event(None, 1), event(Some("没有这个事件"), 2)] {
        let mut game = game();
        assert_eq!(game.see(1_000, SceneId::EventChoice, &page), [FIRST], "{}", game.intent());
    }
}
