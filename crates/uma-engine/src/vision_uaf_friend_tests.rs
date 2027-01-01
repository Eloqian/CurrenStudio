use super::*;
use uma_vision::ObservedPartner;

fn deck(first: u32) -> Deck {
    std::array::from_fn(|i| Some(ObservedDeckSlot {
        slot: i, card_id: Some(if i == 0 { first } else { 30110 }), limit_break: Some(1), live_vector: None,
    }))
}

fn state(h: &VisionUafHistory, deck: &Deck, bond: Option<u8>) -> UafFriendState {
    let db = crate::runtime_tests::packaged_cards();
    let mut bonds = [None; 9];
    bonds[0] = bond;
    let mut cards = [UafCardToken::default(); 6];
    cards[0].friendship = bond.or_else(|| VisionUafHistory::starting_bond(deck, 0, Some(db)));
    h.friend_state(deck, &bonds, &mut cards, Some(db))
}

fn started() -> VisionUafHistory {
    let mut h = VisionUafHistory::default();
    h.init_turn1();
    h
}

#[test]
fn first_turn_and_a_deck_without_her_are_known() {
    let s = state(&started(), &deck(RYOKA_SSR_CARD_ID), None);
    assert!(s.stage_known && !s.guyou_effective);
    assert_eq!((s.kind, s.stage, s.outings_used, s.vital_bonus, s.status_bonus), (1, 0, 0, 1.45, 1.21));
    let none = state(&VisionUafHistory::default(), &deck(30110), None);
    assert!(none.stage_known && none.kind == 0);
}

#[test]
fn meeting_her_needs_a_proven_training_and_the_badge_unlocks_outings() {
    for (on_tile, succeeded, want) in [
        (Some(false), true, Some(0)), (Some(true), true, Some(1)), (Some(true), false, None), (None, true, None),
    ] {
        let mut h = started();
        h.settle_friend_training(1, on_tile, succeeded);
        assert_eq!(h.friend_stage, want);
    }
    let mut h = started();
    h.friend_badge_seen = true;
    assert_eq!(state(&h, &deck(RYOKA_SSR_CARD_ID), Some(40)).stage, 2);
    assert!(state(&h, &deck(RYOKA_SSR_CARD_ID), Some(60)).guyou_effective);
}

#[test]
fn an_unproven_turn_recovers_from_her_bond_without_a_badge() {
    let mut h = started();
    h.doubt_friend(1, 2, FriendLostCause::TurnsNotSeen);
    let deck = deck(RYOKA_SSR_CARD_ID);
    assert!(!state(&h, &deck, Some(24)).stage_known);
    h.friend_badge = Some(false);
    assert_eq!(state(&h, &deck, Some(24)).stage, 1);
    assert_eq!(state(&h, &deck, Some(10)).stage, 0);
    assert!(!state(&h, &deck, Some(50)).stage_known);
    assert!(!state(&h, &deck, None).stage_known);
}

/// The five outings of 26 December were on turns 10, 18, 21, 28 and 36. The badge was on the
/// button on turn 35 and gone on turn 41.
#[test]
fn a_button_without_a_badge_means_all_five_outings_are_used() {
    let deck = deck(RYOKA_SSR_CARD_ID);
    let mut h = started();
    h.friend_stage = Some(2);
    h.doubt_friend(1, 2, FriendLostCause::TurnsNotSeen);
    assert!(!state(&h, &deck, Some(80)).stage_known, "no lobby yet, or the summer camp");
    h.friend_badge = Some(true);
    assert!(!state(&h, &deck, Some(80)).stage_known, "the list has to be opened");
    h.friend_badge = Some(false);
    let read = state(&h, &deck, Some(80));
    assert_eq!((read.stage_known, read.stage, read.outings_used), (true, 2, 5));
    // One picture never becomes the record of the career.
    h.keep_friend_stage(&read);
    assert_eq!(h.friend_outings_used, None);
    h.friend_stage = None;
    h.friend_badge_seen = true;
    h.keep_friend_stage(&state(&h, &deck, Some(80)));
    assert_eq!((h.friend_stage, h.friend_outings_used), (None, None));
}

#[test]
fn an_unidentified_partner_keeps_her_presence_unknown() {
    let deck = deck(RYOKA_SSR_CARD_ID);
    let mut tile = ObservedTileDetail::default();
    assert_eq!(friend_on_tile(&deck, None), None);
    assert_eq!(friend_on_tile(&deck, Some(&tile)), Some(false));
    tile.partners.push(ObservedPartner { occupied: true, ..Default::default() });
    assert_eq!(friend_on_tile(&deck, Some(&tile)), None);
    tile.partners.push(ObservedPartner { occupied: true, deck_slot: Some(0), ..Default::default() });
    assert_eq!(friend_on_tile(&deck, Some(&tile)), Some(true));
}

#[test]
fn only_a_finished_history_raises_the_unseen_bond_floor() {
    let db = Some(crate::runtime_tests::packaged_cards());
    let mut deck = deck(RYOKA_SSR_CARD_ID);
    deck[0].as_mut().unwrap().limit_break = Some(4);
    let start = VisionUafHistory::starting_bond(&deck, 0, db).unwrap();
    let floor = start + FINISHED_BOND_GAIN;
    let mut h = VisionUafHistory { friend_stage: Some(2), friend_badge: Some(true), ..Default::default() };
    for (used, old, observed, expected) in [
        (4, None, None, start), (5, None, None, floor), (5, Some(24), None, floor),
        (5, Some(80), None, 80), (5, Some(80), Some(37), 37),
    ] {
        (h.friend_outings_used, h.doubt.bond) = (Some(used), old);
        let mut bonds = [None; 9];
        bonds[0] = observed;
        let mut cards = [UafCardToken::default(); 6];
        cards[0].friendship = Some(start);
        let read = h.friend_state(&deck, &bonds, &mut cards, db);
        assert_eq!(cards[0].friendship, Some(expected));
        assert_eq!(read.guyou_effective, expected >= UNIQUE_BOND);
    }
}

#[test]
fn going_out_without_a_picker_is_solo_only_while_she_cannot_be_offered() {
    let mut h = started();
    let hers = deck(RYOKA_SSR_CARD_ID);
    assert_eq!(h.outing_without_picker(&hers), Some(false));
    // Another friend can light the badge as well.
    h.friend_badge_seen = true;
    assert_eq!(h.outing_without_picker(&hers), None);
    assert_eq!(h.outing_without_picker(&deck(30021)), Some(false), "she is not in the deck");
    let mut unread = deck(30021);
    unread[3].as_mut().unwrap().card_id = None;
    assert_eq!(h.outing_without_picker(&unread), None);
    for (badge, alone) in [(Some(true), None), (Some(false), Some(false))] {
        h.friend_badge = badge;
        assert_eq!(h.outing_without_picker(&hers), alone, "the lobby of this turn");
    }
}

#[test]
fn a_stage_read_from_her_bond_is_counted_on_from() {
    let deck = deck(RYOKA_SSR_CARD_ID);
    let mut h = started();
    h.doubt_friend(1, 2, FriendLostCause::TurnsNotSeen);
    h.friend_badge = Some(false);
    let unread = state(&h, &deck, None);
    h.keep_friend_stage(&unread);
    assert_eq!(h.friend_stage, None);
    let read = state(&h, &deck, Some(10));
    h.keep_friend_stage(&read);
    h.settle_friend_training(1, Some(true), true);
    // She is on no training of the next turn.
    let next = state(&h, &deck, None);
    assert!(next.stage_known);
    assert_eq!((next.stage, next.outings_used), (1, 0));
}

/// Another friend or a group can light the badge before she can come along.
#[test]
fn a_badge_that_may_be_someone_elses_is_settled_by_the_list_of_that_turn() {
    for other in [30021, 30137] {
        let mut deck = deck(RYOKA_SSR_CARD_ID);
        deck[1].as_mut().unwrap().card_id = Some(other);
        let mut h = started();
        (h.friend_badge, h.friend_badge_seen) = (Some(true), true);
        assert_eq!((state(&h, &deck, Some(24)).stage_known, state(&h, &deck, Some(24)).stage), (true, 0), "never met");
        h.settle_friend_training(1, Some(true), true);
        assert!(!state(&h, &deck, Some(24)).stage_known);
        h.friend_unlisted = true;
        assert_eq!((state(&h, &deck, Some(24)).stage_known, state(&h, &deck, Some(24)).stage), (true, 1));
        // No list can be opened where there is no badge. The last look counts.
        (h.friend_badge, h.friend_unlisted) = (None, false);
        assert_eq!(state(&h, &deck, Some(24)).stage, 1);
        // Joined later: the list says she cannot come yet, her bond says whether she was met.
        (h.friend_stage, h.friend_outings_used, h.friend_badge) = (None, None, Some(true));
        assert!(!state(&h, &deck, Some(24)).stage_known);
        h.friend_unlisted = true;
        let absent = state(&h, &deck, None);
        assert!(!absent.stage_known);
        h.keep_friend_stage(&absent);
        assert_eq!((h.friend_stage, h.friend_outings_used), (None, None));
        assert_eq!((state(&h, &deck, Some(24)).stage, state(&h, &deck, Some(10)).stage), (1, 0));
    }
}

#[test]
fn guests_are_counted_without_her_and_only_ssr_satake_stands_twice() {
    let db = Some(crate::runtime_tests::packaged_cards());
    let with = |others: [u32; 2]| {
        let mut deck = deck(RYOKA_SSR_CARD_ID);
        for (slot, id) in deck[1..3].iter_mut().zip(others) {
            slot.as_mut().unwrap().card_id = Some(id);
        }
        guests(&deck, db)
    };
    assert_eq!([with([30110, 30110]), with([30021, 30110]), with([30021, 30137])],
        [UafGuests::None, UafGuests::Friends, UafGuests::WithGroup]);
    assert_eq!([places(30160, 59), places(30160, 60), places(10094, 100), places(30110, 100)], [1, 2, 1, 1]);
}

/// From turn 15 to 23 every sport rose by five: one training of each colour, or five outings.
#[test]
fn a_bond_from_before_the_gap_proves_only_what_never_falls() {
    let after = |stage, bond| {
        let mut tracker = crate::vision_career::VisionCareerTracker::default();
        tracker.deck_slots = deck(RYOKA_SSR_CARD_ID);
        tracker.card_bonds[0] = Some(bond);
        let h = &mut tracker.uaf.history;
        h.init_turn1();
        (h.friend_stage, h.friend_outings_used, h.friend_badge_seen) = (Some(stage), Some(0), stage == 2);
        h.apply_sport_levels(15, [Some(24); 15], true);
        crate::vision_career_uaf::advance_uaf_turn(&mut tracker, 15, 23, &Default::default());
        tracker
    };
    let read = |tracker: &crate::vision_career::VisionCareerTracker| state(&tracker.uaf.history, &tracker.deck_slots, tracker.card_bonds[0]);
    let mut tracker = after(1, 24);
    let h = &mut tracker.uaf.history;
    h.apply_sport_levels(23, [Some(29); 15], true);
    h.confirm_levels(23, [Some(145); 3]);
    h.friend_badge = Some(false);
    assert_eq!(h.friend_outings_used, None);
    assert!(!read(&tracker).stage_known, "not unlocked yet, or all five are used");
    tracker.card_bonds[0] = Some(29);
    assert_eq!((read(&tracker).stage_known, read(&tracker).stage), (true, 1), "her portrait of this turn");
    // The levels did not rise, so the old record holds without a new look at her.
    let mut tracker = after(1, 80);
    let h = &mut tracker.uaf.history;
    h.confirm_levels(23, [Some(120); 3]);
    h.friend_badge = Some(false);
    let known = read(&tracker);
    assert_eq!((known.stage_known, known.stage, known.outings_used, known.guyou_effective), (true, 1, 0, true));
    // One answer of an event takes five away, so what is on the page counts.
    tracker.card_bonds[0] = Some(57);
    assert!(!read(&tracker).guyou_effective);
    // Whoever was met stays met.
    let mut tracker = after(1, 24);
    tracker.uaf.history.friend_badge = Some(false);
    tracker.card_bonds[0] = Some(10);
    assert_eq!((read(&tracker).stage_known, read(&tracker).stage), (true, 1));
}
