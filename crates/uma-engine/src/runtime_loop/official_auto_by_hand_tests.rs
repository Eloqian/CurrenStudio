//! The game trains by itself and the player buys the skills at the end.
use super::*;

/// From the start page to the first page behind the career.
fn whole_career(game: &mut Game) {
    game.start();
    game.taps(SECOND, QUESTION, RIGHT);
    game.holds(5 * SECOND, Page::Playing("剩余 0:49:50"));
    // Nobody is called while the game still trains.
    game.holds_for(51, RUNNING);
    game.taps(MINUTE, RUNNING, CAREER);
    game.taps(SECOND, Page::Ask("自主训练养成完成", "前往养成"), RIGHT);
    game.taps(2 * SECOND, Page::Ask("自主训练养成结果", "确定"), RIGHT);
}

fn hub() -> ObservedControls {
    ObservedControls { continue_button: Some((8, 3)), skill_open: Some((5, 5)), ..Default::default() }
}

#[track_caller]
fn calls_the_player(game: &mut Game) {
    assert_eq!(game.career(SceneId::SkillPurchase, None, hub()), None, "the shop is left to the player");
    let (_, title, body) = crate::parity_ops::format_lifecycle_notice(&game.status(), false, None).expect("a message");
    assert_eq!(title, "轮到你买技能了");
    assert!(body.contains("继续"), "{body}");
}

/// 继续 five minutes later.
fn go_on(game: &mut Game) {
    game.now += 5 * MINUTE;
    game.svc.try_set_run_status(Running).unwrap();
    game.svc.runtime.lock().unwrap().router.resume(game.now);
}

fn by_hand() -> Game {
    let mut cfg = config();
    cfg.prep.stop_before_skills = true;
    Game::new(cfg)
}

#[test]
fn the_end_of_an_automatic_career_calls_the_player_for_the_skills() {
    let mut game = by_hand();
    whole_career(&mut game);
    calls_the_player(&mut game);
    go_on(&mut game);
    assert_eq!(game.career(SceneId::SkillPurchase, None, hub()), Some((8, 3)), "on behind the skills, without a second call");
    assert_eq!(game.status(), Running);
}

#[test]
fn the_next_automatic_career_calls_again_wherever_the_player_went_on() {
    for on_factors in [true, false] {
        let mut game = by_hand();
        whole_career(&mut game);
        calls_the_player(&mut game);
        go_on(&mut game);
        // The player ended the career, or even took the game home.
        if on_factors {
            game.career(SceneId::FactorResult, None, ObservedControls::default());
        }
        game.see(5 * SECOND, Page::Home("因子确定前"));
        assert_eq!(game.status(), Running);
        whole_career(&mut game);
        calls_the_player(&mut game);
    }
}

/// The running page is one long animation.
#[test]
fn the_wait_stays_published_while_the_picture_moves() {
    let mut game = by_hand();
    game.start();
    game.taps(SECOND, QUESTION, RIGHT);
    game.holds(5 * SECOND, Page::Playing("剩余 0:49:50"));
    let waiting = |game: &Game| game.svc.snapshot().waiting;
    assert_eq!(waiting(&game).as_deref(), Some(WAIT_OFFICIAL_AUTO_REASON));
    for _ in 0..10 {
        game.holds(SECOND, Page::Strange(""));
        game.holds(SECOND, Page::Playing("剩余 0:49:30"));
        assert_eq!(waiting(&game).as_deref(), Some(WAIT_OFFICIAL_AUTO_REASON));
    }
    game.svc.try_set_run_status(SessionRunStatus::paused("user_paused")).unwrap();
    game.see(SECOND, Page::Playing("剩余 0:49:00"));
    assert_eq!(waiting(&game), None);
}

/// 26 December: the player looked at their trainees while the game trained, and 90 careers ended.
#[test]
fn the_player_may_look_at_any_page_while_the_game_trains() {
    let mut game = Game::new(config());
    game.read_time("①还有0:40:00");
    let close = ObservedControls { dismiss_notice: Some((9, 9)), ..Default::default() };
    let pages = [
        (SceneId::VeteranRoster, ObservedControls::default()), (SceneId::SystemModal, close.clone()),
        // No button that is known, and a menu the program leaves in its own time.
        (SceneId::SystemModal, ObservedControls::default()),
        (SceneId::DailyMenu, ObservedControls { continue_button: Some((9, 9)), ..Default::default() }),
        (SceneId::Unknown, ObservedControls::default()),
    ];
    for (scene, page) in pages {
        // Nothing moves on it for four minutes.
        for _ in 0..120 {
            assert_eq!(game.career(scene, None, page.clone()), None, "{scene:?}");
            let intent = game.svc.snapshot().latest_flow_intent;
            assert!(matches!(&intent, Some(ActionIntent::Wait { reason, .. }) if reason == WAIT_OFFICIAL_AUTO_REASON), "{scene:?}: {intent:?}");
        }
        assert_eq!((game.status(), game.launches()), (Running, 0), "{scene:?}");
    }
    // Once the career is due the page is in the way.
    game.now += 40 * MINUTE;
    assert_eq!(game.career(SceneId::SystemModal, None, close), Some((9, 9)));
}

#[test]
fn an_unknown_page_is_restarted_away_once_the_wait_is_over() {
    let mut game = Game::new(config());
    game.read_time("还有0:04:00");
    // The player may have opened it.
    for _ in 0..30 { game.holds(10 * SECOND, Page::Strange("LOADING")); }
    game.now += MINUTE;
    for _ in 0..11 { assert_eq!(game.see(10 * SECOND, Page::Strange("LOADING")), None); }
    assert_eq!((game.launches(), game.status()), (1, Running));
}

/// The player started it by hand, or an earlier batch did.
#[test]
fn a_running_automatic_career_is_waited_for_and_settled_without_the_setting() {
    for page in [RUNNING, Page::Playing("剩余 0:35:58")] {
        let mut game = Game::new(AppConfig::default());
        if matches!(page, Page::Playing(_)) {
            game.holds(0, page);
            let skip = ObservedControls { continue_button: Some((650, 1200)), ..Default::default() };
            assert_eq!(game.career(SceneId::CareerPlayback, Some(0xF502), skip), None, "those animations are the game's own");
        } else {
            game.read_time("还有0:35:58");
        }
        // Home without a readable bubble starts nothing either.
        game.holds(SECOND, Page::Home(""));
        game.holds_for(35, RUNNING);
        game.taps(MINUTE, Page::Home("自主训练养成完成"), CAREER);
        let hub = ObservedControls { continue_button: Some((8, 3)), skill_open: Some((5, 5)), ..Default::default() };
        assert_eq!(game.career(SceneId::SkillPurchase, None, hub), Some((5, 5)));
        // The next career follows the setting.
        game.taps(5 * SECOND, Page::Automatic(Some(0)), MANUAL);
        assert_eq!((game.status(), game.launches()), (Running, 0));
    }
}
