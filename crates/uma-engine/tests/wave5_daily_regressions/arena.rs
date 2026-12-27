use uma_core::{
    ActionIntent, ConsumableKind, DailyParityConfig, DailyTaskConfig, ParfaitPolicy, SceneId,
    RpRecoveryPolicy,
};
use uma_engine::{
    ArenaEvidence as A, DailyObservation, DailyRunner, DailyTaskStatus, ParityFrameControls,
    RpQuote, arena_receipt_matches,
    daily_flow::{DailyChoice, DailyControls},
};

fn runner(budget: u16, policy: ParfaitPolicy) -> DailyRunner {
    DailyRunner::with_parity(
        &DailyTaskConfig {
            team_trials: true,
            team_trials_opponent: 2,
            team_trials_rp_budget: budget,
            rp_recovery: RpRecoveryPolicy::DrinkOnly,
            ..Default::default()
        },
        &DailyParityConfig {
            team_trials_parfait: policy,
            ..Default::default()
        },
    )
}

fn decide(r: &mut DailyRunner, ms: u64, rp: Option<u32>, evidence: &[A]) -> ActionIntent {
    let scene = if matches!(evidence.first(), Some(A::Select { .. } | A::Confirm { .. })) {
        SceneId::StaminaRecovery
    } else {
        SceneId::TeamTrials
    };
    let obs = DailyObservation {
        scene,
        stable: true,
        rp_remaining: rp,
        ..Default::default()
    };
    let choices: Vec<_> = evidence
        .iter()
        .enumerate()
        .map(|(i, e)| (DailyChoice::Arena(*e), (i as i32 + 1, 1)))
        .collect();
    let controls = DailyControls {
        choices: Some(&choices),
        next_page: None,
    };
    r.decide_at(ms, &obs, &controls, &ParityFrameControls::default())
}

fn dispatch(r: &mut DailyRunner, ms: u64, rp: u32, evidence: &[A], point: i32) {
    let intent = decide(r, ms, Some(rp), evidence);
    assert!(
        matches!(intent, ActionIntent::Tap { x, .. } if x == point),
        "{intent:?}"
    );
    r.note_dispatched(&intent);
}

#[test]
fn arena_gift_priority_and_fallback() {
    for gift in 1..=3 {
        let mut r = runner(0, ParfaitPolicy::Off);
        let rows = [1, 2, 3].map(|slot| A::Opponent {
            slot,
            gift: Some(slot == gift),
        });
        assert!(matches!(
            decide(&mut r, 0, None, &rows),
            ActionIntent::Wait { .. }
        ));
        dispatch(&mut r, 1, 1, &rows, gift.into());
    }
    let mut r = runner(0, ParfaitPolicy::Off);
    let rows = [1, 2, 3].map(|slot| A::Opponent { slot, gift: None });
    for ms in [0, 1999] {
        assert!(matches!(
            decide(&mut r, ms, Some(1), &rows),
            ActionIntent::Wait { .. }
        ));
    }
    dispatch(&mut r, 2000, 1, &rows, 2);
}

#[test]
fn arena_parfait_requires_stock_and_owned_result() {
    use ParfaitPolicy::*;
    for mode in [Off, OnBoostChance, Always, OnGiftOpponent, BoostOrGift] {
        for stock in [None, Some(0), Some(1)] {
            let mut r = runner(0, mode);
            let opponent = [A::Opponent {
                slot: 3,
                gift: Some(true),
            }];
            dispatch(&mut r, 0, 1, &opponent, 1);
            let lineup = |selected| {
                [A::Lineup {
                    slot: 3,
                    stock,
                    boost: Some(false),
                    selected,
                    toggle: Some((9, 1)),
                }]
            };
            if stock == Some(1) && matches!(mode, Always | OnGiftOpponent | BoostOrGift) {
                dispatch(&mut r, 1, 1, &lineup(false), 9);
                assert!(matches!(
                    decide(&mut r, 2, Some(1), &lineup(false)),
                    ActionIntent::Wait { .. }
                ));
                let spend = decide(&mut r, 3, Some(1), &lineup(true));
                assert!(matches!(&spend, ActionIntent::ConsumableTap {
                    consumable: ConsumableKind::UseScenarioItem, action_key, ..
                } if arena_receipt_matches(action_key, "1")));
                r.note_dispatched(&spend);
                assert!(matches!(
                    decide(&mut r, 4, Some(1), &opponent),
                    ActionIntent::Wait { .. }
                ));
                r.mark_consumable_reconciled();
            } else {
                dispatch(&mut r, 1, 1, &lineup(false), 1);
            }
            assert!(matches!(
                decide(&mut r, 5, Some(0), &[A::Result { slot: 1 }]),
                ActionIntent::Wait { .. }
            ));
            dispatch(&mut r, 6, 0, &[A::Result { slot: 3 }], 1);
            dispatch(&mut r, 7, 0, &[A::Advance(7)], 1);
            dispatch(&mut r, 8, 0, &[A::Reward], 1);
            let _ = decide(&mut r, 9, Some(0), &opponent);
            assert_eq!(r.progress()[0].status, DailyTaskStatus::SkippedNoTickets);
        }
    }
}

const DRINK: RpQuote = RpQuote {
    item: 3, quantity: 2,
    balance: 2,
    restored: 10,
};

#[test]
fn rp_row_confirm_and_verified_units() {
    let mut r = runner(11, ParfaitPolicy::Off);
    let select = [A::Select {
        quote: DRINK,
        frame_id: 3,
    }];
    let confirm = [A::Confirm {
        quote: DRINK,
        frame_id: 5,
    }];
    dispatch(&mut r, 0, 0, &[A::OpenRecovery], 1);
    assert!(matches!(
        decide(&mut r, 1, Some(0), &select),
        ActionIntent::Tap { .. }
    ));
    assert!(matches!(
        decide(&mut r, 2, Some(0), &confirm),
        ActionIntent::Wait { .. }
    ));
    dispatch(&mut r, 3, 0, &select, 1);
    let stale = [A::Confirm {
        quote: DRINK,
        frame_id: 3,
    }];
    assert!(matches!(
        decide(&mut r, 4, Some(0), &stale),
        ActionIntent::Wait { .. }
    ));
    for changed in [
        RpQuote {
            restored: 5,
            ..DRINK
        },
        RpQuote {
            item: 7, quantity: 2,
            ..DRINK
        },
        RpQuote {
            item: 3, quantity: 1,
            ..DRINK
        },
    ] {
        let wrong = [A::Confirm {
            quote: changed,
            frame_id: 4,
        }];
        assert!(matches!(
            decide(&mut r, 4, Some(0), &wrong),
            ActionIntent::Wait { .. }
        ));
    }
    let action = decide(&mut r, 5, Some(0), &confirm);
    let ActionIntent::ConsumableTap {
        consumable: ConsumableKind::UseStaminaItem,
        ref action_key,
        ..
    } = action
    else {
        panic!("{action:?}")
    };
    assert!(arena_receipt_matches(action_key, "10"));
    assert!(!arena_receipt_matches(action_key, "ok"));
    assert!(!arena_receipt_matches(action_key, "1"));
    r.note_dispatched(&action);
    assert_eq!(r.rp_spent(), 0);
    assert!(matches!(
        decide(&mut r, 6, Some(0), &confirm),
        ActionIntent::Wait { .. }
    ));
    r.mark_consumable_reconciled();
    r.mark_consumable_reconciled();
    assert_eq!(r.rp_spent(), 10);
    let too_many = [A::Select {
        quote: RpQuote {
            restored: 2,
            ..DRINK
        },
        frame_id: 7,
    }];
    assert!(matches!(
        decide(&mut r, 7, Some(0), &too_many),
        ActionIntent::Wait { .. }
    ));
}

#[test]
fn rp_zero_budget_no_stock_and_no_premium_fallback() {
    let mut disabled = runner(0, ParfaitPolicy::Off);
    let _ = decide(
        &mut disabled,
        0,
        Some(0),
        &[A::Select {
            quote: DRINK,
            frame_id: 1,
        }],
    );
    assert_eq!(
        disabled.progress()[0].status,
        DailyTaskStatus::SkippedNoTickets
    );
    let mut r = runner(10, ParfaitPolicy::Off);
    for (rp, q) in [
        (None, DRINK),
        (
            Some(0),
            RpQuote {
                balance: 0,
                ..DRINK
            },
        ),
        (
            Some(0),
            RpQuote {
                item: 0, quantity: 1,
                ..DRINK
            },
        ),
    ] {
        assert!(matches!(
            decide(
                &mut r,
                0,
                rp,
                &[A::Select {
                    quote: q,
                    frame_id: 1
                }]
            ),
            ActionIntent::Wait { .. }
        ));
    }
}

#[test]
fn a_closed_arena_ends_the_task_whatever_its_points_say() {
    for rp in [None, Some(0), Some(5)] {
        let mut r = runner(10, ParfaitPolicy::Off);
        assert!(matches!(decide(&mut r, 0, rp, &[A::Closed]), ActionIntent::Wait { .. }));
        assert_eq!(r.progress()[0].status, DailyTaskStatus::SkippedClosed);
    }
    // A match from before the count has been played out by the time the lobby is back.
    let mut r = runner(0, ParfaitPolicy::Off);
    dispatch(&mut r, 0, 1, &[A::Items], 1);
    decide(&mut r, 9000, Some(4), &[A::Closed]);
    assert_eq!(r.progress()[0].status, DailyTaskStatus::SkippedClosed);
}

#[test]
fn an_arena_page_gets_one_tap_until_it_is_late_and_a_new_page_gets_its_own_at_once() {
    let mut r = runner(0, ParfaitPolicy::Off);
    let waits = |i: ActionIntent| matches!(i, ActionIntent::Wait { .. });
    dispatch(&mut r, 0, 1, &[A::Advance(1)], 1);
    assert!(waits(decide(&mut r, 500, Some(1), &[A::Advance(1)])));
    dispatch(&mut r, 1000, 1, &[A::Advance(2)], 1);
    assert!(waits(decide(&mut r, 2500, Some(1), &[A::Advance(2)])));
    dispatch(&mut r, 3000, 1, &[A::Advance(2)], 1);
}

#[test]
fn race_films_are_skipped_only_in_a_match_that_was_started() {
    let mut r = runner(0, ParfaitPolicy::Off);
    let waits = |i: ActionIntent| matches!(i, ActionIntent::Wait { .. });
    // The same button on some other film.
    assert!(waits(decide(&mut r, 0, Some(1), &[A::Skip])));
    dispatch(&mut r, 1000, 1, &[A::Items], 1);
    dispatch(&mut r, 9000, 0, &[A::Skip], 1);
    assert!(waits(decide(&mut r, 9500, Some(0), &[A::Skip])));
    // The film of the next race.
    dispatch(&mut r, 11_500, 0, &[A::Skip], 1);
    assert_eq!(r.progress()[0].status, DailyTaskStatus::Active);
}
