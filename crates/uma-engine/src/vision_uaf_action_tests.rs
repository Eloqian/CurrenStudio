//! Level gains as the game printed them after known actions (recorded career, 24 December 2026).
use super::*;
use uma_core::UafSportColor::Red;

fn card(bond: u8) -> ObservedPartner {
    ObservedPartner { occupied: true, deck_slot: Some(0), bond_pct: Some(bond), ..Default::default() }
}

fn read(gains: [Option<u8>; 5], partners: [Vec<ObservedPartner>; 5], level: u8) -> (Option<bool>, u128) {
    read_with(Some(0), gains, partners, level)
}

/// `kind` is the type of the card in the first slot.
fn read_with(kind: Option<u8>, gains: [Option<u8>; 5], partners: [Vec<ObservedPartner>; 5], level: u8) -> (Option<bool>, u128) {
    let mut h = VisionUafHistory {
        sport_levels: [Some(level); 15], sport_level_last_turn: [Some(6); 15], training_colors: [Some(Red); 5], tile_level_gains: gains, ..Default::default()
    };
    // Give the sample card copies distinct identities on the same training.
    let tiles = partners.map(|mut partners| {
        for (i, p) in partners.iter_mut().filter(|p| p.deck_slot.is_some()).enumerate() {
            p.deck_slot = Some(i);
        }
        Some(ObservedTileDetail { partners, ..Default::default() })
    });
    h.read_previous_action(6, &tiles, &[kind, None, None, None, None, None]);
    (h.last_turn_not_train, h.non_race_turns)
}

#[test]
fn the_level_gains_tell_a_training_from_any_other_turn() {
    let npc = ObservedPartner { occupied: true, npc_slot: Some(1), bond_pct: Some(3), ..Default::default() };
    // After a rest: nobody on one training, a member of the staff on another.
    let rest = [vec![card(20), card(20)], vec![card(30); 3], vec![card(25); 2], vec![], vec![npc]];
    assert_eq!(read([8, 9, 8, 6, 6].map(Some), rest.clone(), 10), (Some(true), 0));
    // After a training: 3 on an empty training.
    let next = [vec![card(20)], vec![card(30); 3], vec![card(25); 2], vec![], vec![]];
    assert_eq!(read([4, 6, 6, 3, 3].map(Some), next, 10), (Some(false), 1 << 4));
}

#[test]
fn ryoka_alone_can_show_four_levels_without_a_rest() {
    let ryoka = ObservedPartner { npc_slot: Some(2), occupied: true, bond_pct: Some(0), ..Default::default() };
    let page = [vec![], vec![card(30); 2], vec![card(30); 2], vec![ryoka], vec![]];
    assert_eq!(read([3, 5, 5, 4, 3].map(Some), page.clone(), 10), (Some(false), 1 << 4));
    assert_eq!(read([6, 8, 8, 7, 6].map(Some), page, 10), (Some(true), 0));
}

#[test]
fn gains_that_fit_both_answers_stay_unknown() {
    let full = || std::array::from_fn(|_| vec![card(20); 3]);
    assert_eq!(read([8; 5].map(Some), full(), 10).0, None, "three cards of the scenario, or a rest before");
    let maybe_friendship = std::array::from_fn(|_| vec![card(80)]);
    assert_eq!(read([8; 5].map(Some), maybe_friendship, 10).0, None);
    // A group can have its friendship training at any bond.
    for ring in [None, Some(true)] {
        let group = || vec![ObservedPartner { card_type: Some(6), is_rainbow: ring, ..card(40) }];
        assert_eq!(read_with(Some(6), [8; 5].map(Some), std::array::from_fn(|_| group()), 10).0, None);
    }
    // 都留岐凉花 is a friend, not a group.
    let her = std::array::from_fn(|_| vec![ObservedPartner { card_type: Some(5), ..card(90) }]);
    assert_eq!(read_with(Some(5), [8; 5].map(Some), her.clone(), 10).0, None, "her bond alone used to leave this open and still does");
    let her = her.map(|tile| tile.into_iter().map(|p| ObservedPartner { bond_pct: Some(40), ..p }).collect());
    assert_eq!(read_with(Some(5), [8; 5].map(Some), her, 10).0, Some(true));
    let empty = || std::array::from_fn(|_| Vec::new());
    assert_eq!(read([Some(6), Some(6), None, Some(6), Some(6)], empty(), 10).0, None, "one gain is unread");
    assert_eq!(read([3, 6, 6, 6, 6].map(Some), empty(), 10).0, None, "a card was missed on one of them");
    assert_eq!(read([3; 5].map(Some), empty(), 97).0, None, "the end of the scale cuts the gain short");
}

#[test]
fn a_level_from_an_earlier_turn_does_not_explain_a_small_gain() {
    // The sport may stand at 97 by now, and the end of the scale leaves 3 of the gain.
    let mut h = VisionUafHistory {
        sport_levels: [Some(90); 15], sport_level_last_turn: [Some(5); 15],
        training_colors: [Some(Red); 5], tile_level_gains: [Some(3); 5], ..Default::default()
    };
    h.read_previous_action(6, &Default::default(), &[None; 6]);
    assert_eq!((h.last_turn_not_train, h.non_race_turns), (None, 0));
}

#[test]
fn a_known_action_is_never_read_again() {
    let mut h = VisionUafHistory {
        sport_levels: [Some(10); 15], sport_level_last_turn: [Some(6); 15], training_colors: [Some(Red); 5], tile_level_gains: [Some(3); 5],
        last_turn_not_train: Some(true), ..Default::default()
    };
    h.read_previous_action(6, &Default::default(), &[None; 6]);
    assert_eq!(h.last_turn_not_train, Some(true));
}

#[test]
fn partial_tiles_cannot_commit_a_previous_action_or_a_non_race() {
    let mut h = VisionUafHistory {
        sport_levels: [Some(10); 15], sport_level_last_turn: [Some(6); 15],
        training_colors: [Some(Red); 5], tile_level_gains: [Some(3); 5], ..Default::default()
    };
    let mut tiles = std::array::from_fn(|slot| Some(ObservedTileDetail { slot, ..Default::default() }));
    let page = tiles[1].take();
    h.read_previous_action(6, &tiles, &[None; 6]);
    assert_eq!((h.last_turn_not_train, h.non_race_turns), (None, 0));

    tiles[1] = page;
    for gain in [3, 6] {
        h.tile_level_gains = [Some(gain); 5];
        h.tile_level_gains[3] = None;
        h.read_previous_action(6, &tiles, &[None; 6]);
        assert_eq!((h.last_turn_not_train, h.non_race_turns), (None, 0));
    }
    h.tile_level_gains[3] = Some(6);
    tiles[3].as_mut().unwrap().partners.push(ObservedPartner { occupied: true, ..Default::default() });
    h.read_previous_action(6, &tiles, &[None; 6]);
    assert_eq!(h.last_turn_not_train, None);
    tiles[3].as_mut().unwrap().partners.clear();
    h.read_previous_action(6, &tiles, &[None; 6]);
    assert_eq!((h.last_turn_not_train, h.non_race_turns), (Some(true), 0));
}
