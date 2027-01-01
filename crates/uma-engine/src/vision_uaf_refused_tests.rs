//! Readings the search would refuse, and the pages that are read again for them.
use super::*;
use crate::vision_career::VisionTurnBundle;
use uma_brain::TrainingRestriction::{Only, Unrestricted};
use uma_vision::ObservedPartner;

fn page(slot: usize, partners: Vec<ObservedPartner>) -> Option<ObservedTileDetail> {
    Some(ObservedTileDetail { slot, stat_gains: [Some(1); 5], fail_rate: Some(0), skill_pt_gain: Some(1),
        vital_delta_pct: Some(-10.), partners, ..Default::default() })
}

fn assembled(tr: &VisionCareerTracker) -> (uma_brain::UafTurnInput, Vec<String>) {
    let db = crate::runtime_tests::packaged_cards();
    let (input, needs) = tr.assemble_uaf_input(&Default::default(), None, Some(db), Default::default()).unwrap();
    (input, needs.raw)
}

#[test]
fn only_the_story_lets_a_turn_go_on_without_a_training() {
    let missing = |change: fn(&mut VisionTurnBundle)| {
        let mut tr = with_verified_deck();
        let b = tr.bundle.as_mut().unwrap();
        (b.swept_mask, b.target_mask, b.sweep_complete, b.max_vital) = (0b0_1000, 0b0_1000, true, Some(100));
        b.tiles[3] = page(3, Vec::new());
        change(b);
        let raw = assembled(&tr).1;
        raw.into_iter().filter(|raw| raw.starts_with("tile_") && raw != "tile_4").collect::<Vec<_>>()
    };
    assert!(missing(|b| b.restriction = Some(Only(3))).is_empty());
    // A padlock seen without a story lock, and a page left out as unread.
    let all = ["tile_1", "tile_2", "tile_3", "tile_5"];
    assert_eq!(missing(|b| b.restriction = Some(Unrestricted)), all);
    assert_eq!(missing(|b| (b.restriction, b.unread_mask, b.target_mask) = (Some(Unrestricted), 0b1_0111, 31)), all);
    // The open training itself is still needed.
    let mut tr = with_verified_deck();
    tr.bundle.as_mut().unwrap().restriction = Some(Only(3));
    let raw = assembled(&tr).1;
    assert_eq!(raw.iter().filter(|raw| raw.starts_with("tile_")).collect::<Vec<_>>(), ["tile_4"]);
}

#[test]
fn someone_on_two_trainings_sends_both_pages_back() {
    let deck = |slot| ObservedPartner { occupied: true, deck_slot: Some(slot), bond_pct: Some(50), ..Default::default() };
    let staff = |slot| ObservedPartner { occupied: true, npc_slot: Some(slot), ..Default::default() };
    let missing = |first: ObservedPartner, second: ObservedPartner| {
        let mut tr = with_verified_deck();
        tr.uaf.history.tile_level_gains = [Some(3); 5];
        // Staff with an unread bond would send the page back for that alone.
        tr.card_bonds = [first.bond_pct.or(Some(50)); 9];
        let b = tr.bundle.as_mut().unwrap();
        (b.swept_mask, b.max_vital) = (0b1_1111, Some(100));
        b.tiles = std::array::from_fn(|slot| page(slot, Vec::new()));
        b.tiles[0] = page(0, vec![first]);
        b.tiles[2] = page(2, vec![second]);
        assembled(&tr).1.into_iter().filter(|raw| raw.starts_with("tile_")).collect::<Vec<_>>()
    };
    assert!(missing(deck(1), deck(2)).is_empty());
    assert!(missing(staff(0), staff(1)).is_empty());
    assert_eq!(missing(deck(1), deck(1)), ["tile_1", "tile_3"]);
    assert_eq!(missing(staff(1), staff(1)), ["tile_1", "tile_3"]);
    // SSR 佐岳五月 does, once her bond is high enough.
    let satake = |bond| ObservedPartner { bond_pct: Some(bond), ..deck(5) };
    assert_eq!(missing(satake(59), satake(59)), ["tile_1", "tile_3"]);
    assert!(missing(satake(60), satake(60)).is_empty());
}

#[test]
fn a_friend_never_gives_a_hint() {
    let mut tr = with_verified_deck();
    tr.deck_slots[0].as_mut().unwrap().card_id = Some(30188);
    tr.deck_slots[2].as_mut().unwrap().card_id = Some(30021);
    let hint = |slot| ObservedPartner { occupied: true, deck_slot: Some(slot), has_hint: Some(true), ..Default::default() };
    let b = tr.bundle.as_mut().unwrap();
    b.max_vital = Some(100);
    b.tiles[2] = page(2, vec![hint(0), hint(1), hint(2)]);
    let cards = assembled(&tr).0.cards;
    assert!(cards[0].at_train[2] && cards[1].at_train[2]);
    assert_eq!([0, 1, 2].map(|slot| cards[slot].is_hint), [false, true, false]);
}

/// 24 December, turn 62: a career taken over by hand stopped on every turn until both had been seen.
#[test]
fn staff_nobody_has_seen_yet_count_from_nothing() {
    let mut tr = with_verified_deck();
    tr.card_bonds = [None; 9];
    tr.bundle.as_mut().unwrap().max_vital = Some(100);
    let bonds = |tr: &VisionCareerTracker| [0, 1].map(|p| assembled(tr).0.npcs[p].friendship);
    assert_eq!(bonds(&tr), [Some(0); 2]);
    // Whoever stands on a training shows the bond there, so that page is read again.
    let staff = ObservedPartner { occupied: true, npc_slot: Some(1), ..Default::default() };
    tr.bundle.as_mut().unwrap().tiles[2] = page(2, vec![staff]);
    assert_eq!(bonds(&tr), [Some(0), None]);
    assert!(assembled(&tr).1.iter().any(|raw| raw == "tile_3"));
    tr.card_bonds[7] = Some(35);
    assert_eq!(bonds(&tr), [Some(0), Some(35)]);
}

#[test]
fn an_unread_hud_value_does_not_make_five_settled_trainings_unread() {
    let mut tr = with_verified_deck();
    tr.uaf.history.tile_level_gains = [Some(3); 5];
    let b = tr.bundle.as_mut().unwrap();
    b.tiles = std::array::from_fn(|i| page(i, vec![]));
    b.swept_mask = 31;
    let missing = |tr: &VisionCareerTracker| {
        tr.assemble_uaf_input(&Default::default(), None, Some(crate::runtime_tests::packaged_cards()), Default::default()).unwrap().1
    };
    for (mood, maximum, field) in [(None, Some(100), "mood"), (Some(5), None, "max_vitality")] {
        let b = tr.bundle.as_mut().unwrap();
        (b.mood, b.max_vital) = (mood, maximum);
        let needs = missing(&tr);
        assert!(needs.items.iter().any(|m| m.code == field && m.blocking));
        assert!(!needs.raw.iter().any(|s| s.starts_with("tile_") || s == "training_preview"), "{:?}", needs.raw);
        assert!(!needs.items.iter().any(|m| m.code == "training_partner_multiplier"));
    }
    // A missing page or a missing gain really does have to be looked up, even with an incomplete HUD.
    tr.uaf.history.tile_level_gains[1] = None;
    let b = tr.bundle.as_mut().unwrap();
    b.tiles[2] = None;
    b.tiles[3].as_mut().unwrap().vital_delta_pct = None;
    for (mood, maximum) in [(None, Some(100)), (Some(5), None)] {
        let b = tr.bundle.as_mut().unwrap();
        (b.mood, b.max_vital) = (mood, maximum);
        let needs = missing(&tr);
        let slots = (0..5).filter(|i| needs.items.iter().any(|m| m.blocking && m.slot == Some(*i)
            && matches!(m.code.as_str(), "training_preview" | "training_slot"))).collect::<Vec<_>>();
        assert_eq!(slots, [1, 2, 3]);
    }
}

/// 24 December, 15:31: two of five trainings were left out, and the next start read all five.
#[test]
fn the_second_look_only_reopens_trainings_that_can_supply_the_missing_value() {
    let looked = |missing: &[(&str, Option<usize>)], unread: u8| {
        let mut tr = with_verified_deck();
        let b = tr.bundle.as_mut().unwrap();
        (b.tiles, b.lobby_vital_pct) = (std::array::from_fn(|slot| page(slot, Vec::new())), Some(80.));
        (b.unread_mask, b.target_mask, b.swept_mask) = (unread, 0b1_1111, 0b1_1111 & !unread);
        let items = missing.iter().map(|&(name, slot)| crate::follow::FollowMissing::new(name, slot, true)).collect::<Vec<_>>();
        tr.look_again(&tr.reading_plan(&items, Some(26), None), uma_core::SceneId::Training);
        assert!(tr.uaf.reading.reread);
        let b = tr.bundle.unwrap();
        assert!(!b.has_training_baseline() && b.unread_mask == 0);
        (b.target_mask & !b.swept_mask, b.tiles.iter().filter(|tile| tile.is_none()).count())
    };
    assert_eq!(looked(&[("training_slot", Some(1)), ("training_slot", Some(4)), ("mood", None)], 0b1_0010), (0b1_0010, 2));
    assert_eq!(looked(&[("mood", None)], 0), (0, 0));
    assert_eq!(looked(&[("max_vitality", None), ("tournament_wins", None)], 0), (0, 0));
    assert_eq!(looked(&[("training_color", None)], 0), (0b0_0001, 1));
}

#[test]
fn a_missing_hud_and_an_unrecognized_portrait_share_the_first_reread() {
    let db = crate::runtime_tests::packaged_cards();
    for (mood, max_vital, field) in [(None, Some(100), "mood"), (Some(5), None, "max_vitality")] {
        let mut tr = with_verified_deck();
        tr.uaf.history.tile_level_gains = [Some(3); 5];
        let b = tr.bundle.as_mut().unwrap();
        (b.mood, b.max_vital, b.swept_mask, b.restriction) = (mood, max_vital, 31, Some(Unrestricted));
        b.tiles = std::array::from_fn(|i| page(i, vec![]));
        b.tiles[1] = page(1, vec![ObservedPartner { occupied: true, bond_pct: Some(42), ..Default::default() }]);
        b.tiles[3] = page(3, vec![ObservedPartner { occupied: true, deck_slot: Some(2), bond_pct: Some(42), ..Default::default() }]);
        let (_, needs) = tr.assemble_uaf_input(&Default::default(), None, Some(db), Default::default()).unwrap();
        assert!(needs.items.iter().any(|m| m.code == field && m.blocking));
        assert!(needs.items.contains(&crate::follow::FollowMissing::new("training_person", Some(1), true)), "{needs:?}");
        tr.look_again(&tr.reading_plan(&needs.items, tr.bundle.as_ref().map(|b| b.turn), None), uma_core::SceneId::Training);
        assert_eq!(tr.bundle.as_ref().unwrap().swept_mask, 0b1_1101);
        let b = tr.bundle.as_mut().unwrap();
        let person = ObservedPartner { occupied: true, deck_slot: Some(3), ..Default::default() };
        b.tiles[1] = page(1, vec![person.clone(), person]);
        let (_, repeated) = tr.assemble_uaf_input(&Default::default(), None, Some(db), Default::default()).unwrap();
        assert!(repeated.items.contains(&crate::follow::FollowMissing::new("training_person", Some(1), true)));
    }
}

#[test]
fn conflicting_gains_name_the_pages_before_comparing_histories() {
    let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let db = Some(&data.cards);
    let mut tr = with_verified_deck();
    tr.zhong_ma_blue = Some([3, 1, 4, 2, 0]);
    tr.card_bonds = [Some(20); 9];
    let b = tr.bundle.as_mut().unwrap();
    (b.turn, b.swept_mask, b.restriction) = (6, 31, Some(Unrestricted));
    (b.max_vital, b.lobby_vital, b.caps) = (Some(100), Some(30), [Some(1500); 5]);
    b.conditions = Some(crate::vision_uaf_conditions::UafConditions { failure_bias: 0, charming: false, positive: false });
    b.tiles = std::array::from_fn(|i| page(i, vec![]));
    // Two cards can account for +6 without a rest. Only the two uncapped empty pages disagree.
    b.tiles[0] = page(0, (0..2).map(|i| ObservedPartner {
        occupied: true, deck_slot: Some(i), bond_pct: Some(20), ..Default::default()
    }).collect());
    let h = &mut tr.uaf.history;
    h.sport_level_last_turn = [Some(6); 15];
    h.sport_levels[..5].copy_from_slice(&[10, 10, 97, 10, 100].map(Some));
    h.color_totals[0] = Some(227);
    h.tile_level_gains = [Some(6), Some(3), Some(3), Some(6), None];
    let assemble = |tr: &VisionCareerTracker| {
        tr.assemble_uaf_input(&Default::default(), Some(&data.catalog), db, Default::default()).unwrap()
    };
    for (known, wrong) in [(false, "tile_4"), (true, "tile_2")] {
        tr.uaf.history.last_turn_not_train = Some(known);
        tr.read_previous_turn(db);
        let (_, needs) = assemble(&tr);
        assert_eq!(needs.raw, [wrong]);
        assert!(!needs.complete());
        assert_eq!(tr.uaf.history.last_turn_not_train, Some(known));
    }
    tr.uaf.history.last_turn_not_train = None;
    tr.read_previous_turn(db);
    let (input, needs) = assemble(&tr);
    assert_eq!(tr.uaf.history.last_turn_not_train, None);
    assert!(tr.history_cases(&input, &needs, db).is_none(), "{needs:?}");
    for slot in [1, 3] {
        assert!(needs.items.contains(&crate::follow::FollowMissing::new("training_level_gain", Some(slot), true)));
    }
    tr.look_again(&tr.reading_plan(&needs.items, tr.bundle.as_ref().map(|b| b.turn), None), uma_core::SceneId::Training);
    assert_eq!(tr.bundle.as_ref().unwrap().swept_mask, 0b1_0101);

    // A corrected board that still admits both histories can be compared.
    let b = tr.bundle.as_mut().unwrap();
    (b.lobby_vital, b.lobby_vital_pct, b.swept_mask, b.sweep_complete) = (Some(30), Some(30.), 31, true);
    for slot in [1, 3] {
        b.tiles[slot] = page(slot, vec![]);
        tr.uaf.history.tile_level_gains[slot] = Some(6);
    }
    tr.read_previous_turn(db);
    let (input, needs) = assemble(&tr);
    assert_eq!(needs.raw, ["previous_turn_action"]);
    assert_eq!(tr.history_cases(&input, &needs, db).unwrap().len(), 2);

    // An uncapped +3 still proves training once all pages are accounted for.
    tr.uaf.history.tile_level_gains = [Some(6), Some(3), Some(3), Some(3), None];
    tr.read_previous_turn(db);
    let (_, needs) = assemble(&tr);
    assert!(needs.complete(), "{needs:?}");
    assert_eq!(tr.uaf.history.last_turn_not_train, Some(false));
}
