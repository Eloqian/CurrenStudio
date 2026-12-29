use super::super::{PendingUafAction, PendingUafActionKind as Kind};
use super::*;
use uma_core::UafSportColor::{Blue, Red, Yellow};

fn met(stage: u8, used: u8, level: u8) -> VisionUafHistory {
    let mut h = VisionUafHistory::default();
    h.init_turn1();
    (h.friend_stage, h.friend_outings_used) = (Some(stage), Some(used));
    h.sport_levels = [Some(level); 15];
    h.color_totals = [Some(u16::from(level) * 5); 3];
    h
}

/// The page of the new turn shows these levels.
fn read(h: &mut VisionUafHistory, turn: u16, levels: [u8; 15]) {
    h.apply_sport_levels(turn, levels.map(Some), true);
    let totals = std::array::from_fn(|c| Some(levels[c * 5..][..5].iter().map(|&lv| u16::from(lv)).sum()));
    h.confirm_levels(turn, totals);
    assert_eq!(h.levels_confirmed_turn, Some(turn));
}

#[test]
fn the_levels_tell_how_often_she_came_along_while_nobody_watched() {
    let with = |raised: &[(usize, u8)], all: u8| {
        let mut levels = [40 + all; 15];
        for &(sport, by) in raised { levels[sport] += by; }
        levels
    };
    for (name, from, to, levels, want) in [
        ("nothing with her", 20, 21, with(&[], 0), Some(2)),
        ("one outing", 20, 21, with(&[], 1), Some(3)),
        ("one outing and a training", 20, 22, with(&[(0, 4), (3, 7)], 1), Some(3)),
        ("two outings", 20, 24, with(&[], 2), Some(4)),
        ("trainings of all colours", 20, 23, with(&[(1, 5), (7, 3), (14, 9)], 0), Some(2)),
        ("two colours in one turn", 20, 21, with(&[(1, 5), (7, 3)], 0), None),
        ("a level nobody can reach", 20, 21, with(&[(1, 2)], 0), None),
        ("a level that fell", 20, 21, { let mut l = with(&[], 0); l[2] = 39; l }, None),
        ("three outings or three full trainings", 20, 23, with(&[], 3), None),
        ("camp allows no outing", 36, 39, with(&[], 1), Some(3)),
        ("camp allows only one", 36, 39, with(&[], 2), None),
    ] {
        let mut h = met(2, 2, 40);
        h.on_turn_advance(from, to, [None; 5]);
        assert_eq!((h.friend_stage, h.friend_outings_used), (Some(2), None), "{name}");
        assert_eq!(h.doubt.lost, Some(FriendLost { turn: from, cause: FriendLostCause::TurnsNotSeen }), "{name}");
        read(&mut h, to, levels);
        assert_eq!(h.friend_outings_used, want, "{name}");
    }
}

#[test]
fn levels_at_their_limit_or_uncertain_before_tell_nothing() {
    let mut h = met(2, 1, 100);
    h.on_turn_advance(50, 51, [None; 5]);
    read(&mut h, 51, [100; 15]);
    assert_eq!(h.friend_outings_used, None);
    let mut h = met(2, 1, 40);
    h.levels_proved = false;
    h.on_turn_advance(50, 51, [None; 5]);
    read(&mut h, 51, [41; 15]);
    assert_eq!(h.friend_outings_used, None);
    // The fifth outing of a recorded career: three sports were at 100.
    let mut before = [90; 15];
    for sport in [0, 11, 12] { before[sport] = 100; }
    let mut h = met(2, 4, 90);
    h.sport_levels = before.map(Some);
    h.on_turn_advance(66, 67, [None; 5]);
    read(&mut h, 67, before.map(|lv| (lv + 1).min(100)));
    assert_eq!(h.friend_outings_used, Some(5));
}

/// A second gap can begin before a page has settled the first one.
#[test]
fn gaps_in_a_row_are_counted_from_the_first() {
    let mut h = met(2, 1, 40);
    h.on_turn_advance(20, 21, [None; 5]);
    h.pending_action = Some(PendingUafAction { turn1: 21, kind: Kind::Outing { is_friend: Some(true) } });
    h.on_turn_advance(21, 22, [None; 5]);
    h.on_turn_advance(22, 23, [None; 5]);
    read(&mut h, 23, [41; 15]);
    assert_eq!(h.friend_outings_used, Some(2));
}

#[test]
fn a_list_that_was_read_overrules_the_levels() {
    let mut h = met(2, 1, 40);
    h.on_turn_advance(20, 21, [None; 5]);
    h.friend_outings_used = Some(3);
    read(&mut h, 21, [41; 15]);
    assert_eq!(h.friend_outings_used, Some(3));
    assert_eq!(h.doubt.gap, None);
}

#[test]
fn turns_of_a_camp_keep_the_count() {
    for (from, to, kept) in [(37, 41, true), (61, 63, true), (36, 38, false), (40, 42, false)] {
        let mut h = met(2, 3, 40);
        h.on_turn_advance(from, to, [None; 5]);
        assert_eq!(h.friend_outings_used, kept.then_some(3), "{from} {to}");
        assert_eq!(h.doubt.lost.is_none(), kept, "{from} {to}");
    }
}

#[test]
fn an_outing_that_was_not_seen_unlocks_her_too() {
    let mut h = met(1, 0, 40);
    h.on_turn_advance(20, 23, [None; 5]);
    assert!(h.doubt.met);
    read(&mut h, 23, [42; 15]);
    assert_eq!((h.friend_stage, h.friend_outings_used), (Some(2), Some(2)));
}

/// Plays random turns, hides them, and compares the count with what was played.
#[test]
fn a_count_from_the_levels_is_never_wrong() {
    let mut seed = 20_261_229_u64;
    let mut draw = |n: u8| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 33) % u64::from(n)) as u8
    };
    let mut told = 0;
    for case in 0..20_000 {
        let from = 1 + u16::from(draw(70));
        let to = from + 1 + u16::from(draw(6));
        let mut h = met(2, draw(5), 1);
        h.sport_levels = std::array::from_fn(|_| Some(1 + draw(if case % 2 == 0 { 60 } else { 100 })));
        let mut hidden = h.clone();
        for turn in from..to {
            let kind = match draw(5) {
                0 if !uma_core::uaf_is_summer_camp(turn) && h.friend_outings_used < Some(5) => Kind::Outing { is_friend: Some(true) },
                1 => Kind::Rest,
                _ => {
                    let slot = draw(5);
                    let colors: [_; 5] = std::array::from_fn(|_| Some([Blue, Red, Yellow][usize::from(draw(3))]));
                    Kind::Train {
                        slot, color: colors[usize::from(slot)], training_colors: colors, level_gains: std::array::from_fn(|_| Some(3 + draw(14))),
                        fail_rate: Some(if draw(6) == 0 { 25 } else { 0 }), stat_before: Some(200), friend_on_tile: Some(false),
                    }
                }
            };
            h.pending_action = Some(PendingUafAction { turn1: turn, kind });
            h.on_turn_advance(turn, turn + 1, [Some(200); 5]);
        }
        hidden.on_turn_advance(from, to, [None; 5]);
        read(&mut hidden, to, h.sport_levels.map(Option::unwrap));
        if hidden.friend_outings_used.is_some() {
            told += 1;
            assert_eq!(hidden.friend_outings_used, h.friend_outings_used, "case {case}");
        }
    }
    assert!(told > 18_000, "{told}");
}

#[test]
fn the_first_loss_is_named_until_her_progress_is_known_again() {
    let mut h = met(0, 0, 1);
    h.settle_friend_training(10, None, true);
    h.on_turn_advance(11, 12, [None; 5]);
    assert_eq!(h.doubt.lost, Some(FriendLost { turn: 10, cause: FriendLostCause::PartnerUnread }));
    h.keep_friend_stage(&uma_brain::UafFriendState { kind: 1, stage_known: true, stage: 1, ..Default::default() });
    assert_eq!(h.doubt.lost, None);
    h.on_turn_advance(30, 31, [None; 5]);
    assert_eq!(h.doubt.lost.map(|lost| lost.turn), Some(30));
}

#[test]
fn a_file_with_an_impossible_gap_is_refused() {
    let mut h = met(2, 3, 40);
    h.on_turn_advance(20, 22, [None; 5]);
    assert!(h.valid_checkpoint(22));
    let gap = h.doubt.gap.clone().unwrap();
    for wrong in [
        OutingGap { used: 6, ..gap.clone() }, OutingGap { since: 22, ..gap.clone() }, OutingGap { since: 0, ..gap.clone() },
        OutingGap { levels: [101; 15], ..gap.clone() }, OutingGap { levels: [0; 15], ..gap },
    ] {
        h.doubt.gap = Some(wrong);
        assert!(!h.valid_checkpoint(22), "{:?}", h.doubt.gap);
    }
}

#[test]
fn only_totals_that_no_training_can_leave_prove_her_company() {
    for (before, now, want) in [
        ([314, 283, 213], [319, 288, 218], Some(true)),
        ([314, 283, 213], [314, 283, 213], Some(false)),
        ([314, 283, 213], [320, 283, 213], Some(false)),
        ([314, 283, 213], [314, 288, 213], Some(false)),
        // At the limit nothing rises, and one colour alone can be a training.
        ([500, 500, 500], [500, 500, 500], None),
        ([499, 500, 500], [500, 500, 500], None),
        ([499, 498, 500], [500, 500, 500], Some(true)),
        // One sport that rises alone means four at 100.
        ([5, 5, 5], [6, 6, 6], Some(false)),
        ([401, 401, 401], [402, 402, 402], Some(true)),
        ([400, 401, 401], [401, 402, 402], Some(false)),
        ([5, 5, 5], [10, 10, 10], Some(true)),
    ] {
        let mut h = met(2, 1, 40);
        (h.sport_levels, h.color_totals) = ([None; 15], before.map(Some));
        assert_eq!(h.came_along(now.map(Some)), want, "{before:?} {now:?}");
    }
    let mut h = met(2, 1, 40);
    assert_eq!(h.came_along([None; 3]), None);
    assert_eq!(h.came_along([Some(205), None, None]), None);
    h.color_totals = [None; 3];
    assert_eq!(h.came_along([205; 3].map(Some)), None, "nothing to compare with");
}

#[test]
fn the_total_after_an_outing_is_known_unless_a_level_may_have_reached_its_limit() {
    for (levels, total, dirty, want) in [
        ([40, 40, 40, 40, 40], Some(200), false, Some(205)),
        ([100, 99, 40, 40, 40], Some(319), false, Some(323)),
        ([40, 40, 40, 40, 40], Some(209), true, Some(214)),
        ([100, 40, 40, 40, 40], Some(269), true, Some(273)),
        ([92, 40, 40, 40, 40], Some(260), true, None),
        ([40, 40, 40, 40, 40], Some(199), true, None),
        ([40, 40, 40, 40, 40], None, true, None),
        ([40, 40, 40, 40, 40], None, false, Some(205)),
    ] {
        let mut h = met(2, 1, 40);
        for (sport, level) in levels.into_iter().enumerate() { h.sport_levels[sport] = Some(level); }
        (h.color_totals[0], h.level_drift_dirty) = (total, dirty);
        assert_eq!(h.total_after_outing(0), want, "{levels:?} {total:?} {dirty}");
    }
}
