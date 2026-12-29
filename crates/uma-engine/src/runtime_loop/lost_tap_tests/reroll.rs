//! Rerolls of the factors, and the career that ends with the accepted ones.
use super::*;
use uma_vision::RerollCost;

fn rerolls(max_tp_per_reroll: Option<u32>) -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.policy.allow_free_factor_reroll = true;
    cfg.factor_targets.max_tp_per_reroll = max_tp_per_reroll;
    cfg
}

fn offer(left: u32, tp: u32) -> ObservedControls {
    factors(ObservedFactorScreen {
        reroll_tap: Some(REROLL), reroll_remaining: Some(left), reroll_tp: Some(tp), reroll_free: tp == 0, ..roll(None, 1)
    })
}

fn question(cost: RerollCost) -> ObservedControls {
    dialog(Modal::FactorConfirmReroll { tap: ACCEPT, cancel: CANCEL, cost, tag: 3 })
}

/// A free reroll is a tap like any other: nothing is on record, and nothing waits for a receipt.
#[test]
fn free_rerolls_are_ordinary_taps_down_to_the_comparison() {
    use SceneId::{FactorConfirm, FactorResult};
    let mut game = Game::new(78, rerolls(None));
    let mut at = 0;
    for left in [2, 1] {
        assert_eq!(game.see(at, FactorResult, &offer(left, 0)), [REROLL], "{}", game.intent());
        assert_eq!(game.see(at + 300, FactorResult, &offer(left, 0)), []);
        assert_eq!(game.see(at + 700, FactorConfirm, &question(RerollCost::Unread)), [ACCEPT], "{}", game.intent());
        // The tap was lost. The question is still there.
        at = game.repeats(at + 700, FactorConfirm, &question(RerollCost::Unread), ACCEPT) + 4_000;
    }
    let next = factors(ObservedFactorScreen { continue_tap: Some((9, 8)), ..Default::default() });
    assert_eq!(game.see(at, FactorResult, &next), [(9, 8)], "{}", game.intent());
    assert_eq!((game.receipts(), game.launches()), (vec![], 0));
}

/// Asks for a reroll that costs 30 TP at `at` and pays on the question.
fn pay_reroll(game: &mut Game, at: u64) -> u64 {
    assert_eq!(game.see(at, SceneId::FactorResult, &offer(1, 30)), [REROLL], "{}", game.intent());
    assert_eq!(game.see(at + 300, SceneId::FactorResult, &offer(1, 30)), []);
    assert_eq!(game.see(at + 700, SceneId::FactorConfirm, &question(RerollCost::Tp(30))), [ACCEPT], "{}", game.intent());
    at + 700
}

#[test]
fn a_lost_reroll_for_tp_is_settled_as_not_taken_and_paid_once_more() {
    use SceneId::{FactorConfirm, FactorResult};
    let lost = Some("tp-reroll-0-1-30-not-applied".to_owned());
    let open = question(RerollCost::Tp(30));
    for lands in [true, false] {
        let mut game = Game::new(78, rerolls(Some(30)));
        let at = pay_reroll(&mut game, 0);
        game.still(at + 400..at + 20_400, FactorConfirm, &open);
        assert_eq!(game.see(at + 20_400, FactorConfirm, &open), [ACCEPT], "{}", game.intent());
        assert_eq!(game.receipts(), [lost.clone(), None]);
        let at = at + 20_400;
        if lands {
            let done = factors(roll(Some(0), 3));
            assert_eq!(game.see(at + 4_900, FactorResult, &done), [NEXT], "{}", game.intent());
            assert_eq!(game.receipts(), [lost.clone(), Some("reroll-settled-1".into())]);
        } else {
            // Lost twice: a person has to look, nothing is paid again.
            game.still(at + 400..at + 40_400, FactorConfirm, &open);
            assert_eq!(game.receipts(), [lost.clone(), None]);
        }
        assert_eq!(game.launches(), 0);
    }
}

#[test]
fn any_other_picture_after_a_paid_reroll_starts_the_wait_again() {
    use SceneId::{FactorConfirm, Unknown};
    let open = question(RerollCost::Tp(30));
    for (name, scene, stable, other) in [
        ("moving", FactorConfirm, false, open.clone()),
        ("connecting", Unknown, true, open.clone()),
        ("unread", FactorConfirm, true, question(RerollCost::Unread)),
        ("paid", FactorConfirm, true, question(RerollCost::Tp(0))),
    ] {
        let mut game = Game::new(78, rerolls(Some(30)));
        let at = pay_reroll(&mut game, 0);
        game.still(at + 400..at + 15_000, FactorConfirm, &open);
        game.show(at + 15_000, scene, None, stable, &other);
        game.still(at + 16_000..at + 36_000, FactorConfirm, &open);
        assert_eq!(game.see(at + 36_000, FactorConfirm, &open), [ACCEPT], "{name}");
    }
}

/// 22 and 23 December: a page behind the kept trainee was unknown, the game was started again,
/// and Home did not count the career.
#[test]
fn a_career_counts_at_home_once_the_game_has_shown_the_kept_trainee() {
    use SceneId::{ConnectionError, FactorConfirm, FactorResult, Home, SystemModal, TitleStart, Unknown};
    let mut cfg = AppConfig::default();
    cfg.policy.max_runs = 5;
    let list = factors(roll(None, 3));
    let button = ObservedControls { continue_button: Some((7, 8)), ..Default::default() };
    let notice = ObservedControls { dismiss_notice: Some((7, 8)), ..Default::default() };
    let counted = |game: &Game| game.svc.diagnostic_events().0.iter().filter(|e| e.action_summary == "run_summary").count();
    // The tap alone ends nothing: the line may drop, or the day may change, before the server answers.
    for (scene, tag, page) in [
        (Unknown, None, &ObservedControls::default()), (ConnectionError, None, &button),
        (SystemModal, Some(0xF807), &button), (SystemModal, Some(0xF305), &notice),
    ] {
        let mut game = Game::new(78, cfg.clone());
        assert_eq!(game.see(0, FactorResult, &list), [CONFIRM]);
        assert_eq!(game.see(700, FactorConfirm, &accept_dialog()), [ACCEPT]);
        game.show(2_000, scene, tag, true, page);
        game.see(9_000, TitleStart, &Default::default());
        game.show(15_000, SystemModal, Some(0xF315), true, &notice);
        game.see(20_000, Home, &Default::default());
        assert!(game.svc.snapshot().career.previous.is_none());
        assert_eq!(counted(&game), 0, "{scene:?} {tag:?}");
        // The career is still open, so its factors are accepted once more.
        assert_eq!(game.see(40_000, FactorResult, &list), [CONFIRM], "{}", game.intent());
        assert_eq!(game.see(40_700, FactorConfirm, &accept_dialog()), [ACCEPT], "{}", game.intent());
        assert_eq!(game.show(43_000, SystemModal, Some(0xF315), true, &notice), [(7, 8)], "{}", game.intent());
        game.see(45_000, Unknown, &Default::default());
        game.see(49_000, TitleStart, &Default::default());
        for ms in [60_000, 61_000] {
            game.see(ms, Home, &Default::default());
            let report = game.svc.snapshot().career.previous.unwrap();
            assert_eq!(report.number, Some(1));
            assert_eq!(report.factors.as_ref().unwrap().chosen, 0);
            assert_eq!(counted(&game), 1, "{scene:?} {tag:?} {ms}");
        }
    }
}
