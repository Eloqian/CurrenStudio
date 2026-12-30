use super::*;

#[test]
fn a_missing_bond_only_holds_a_preview_that_needs_it() {
    let db = crate::runtime_tests::packaged_cards();
    let refs = PartnerReferences { cards: Some(db), deck_seen: true, portraits: None };
    for (id, limit_break, slot, expected) in [
        (30183, 4, 2, true),  // Power on power, friendship depends on the current gauge.
        (30183, 4, 1, false), // Her unique only changes friendship.
        (20008, 4, 2, false), // Stamina on power without a bond-dependent bonus.
        (30188, 2, 0, false), // A friend can participate with the gauge obscured.
        (30178, 4, 2, true),  // A mood bonus can change even off specialty.
        (30083, 4, 2, true),  // Extra training bonus off specialty.
        (30081, 1, 2, false), // The group's unique has not been unlocked.
        (30081, 2, 2, true),
    ] {
        let mut tracker = crate::vision_career::VisionCareerTracker::default();
        tracker.deck_slots[0] = Some(ObservedDeckSlot {
            slot: 0, card_id: Some(id), limit_break: Some(limit_break), live_vector: None,
        });
        tracker.card_bonds[0] = Some(79);
        let mut tile = ObservedTileDetail {
            slot, partners: vec![ObservedPartner {
                occupied: true, deck_slot: Some(0), card_type: refs.card_type(id), ring: Some(false),
                ..Default::default()
            }], ..Default::default()
        };
        assert_eq!(refs.partners_unsettled(&tracker, &tile), expected, "{id} LB{limit_break}, slot {slot}");
        for bond in [0, 79, 80, 100] {
            tile.partners[0].bond_pct = Some(bond);
            assert!(!refs.partners_unsettled(&tracker, &tile));
        }
    }
}

#[test]
fn duplicate_type_and_npc_partner_resolution_uses_partner_index_and_fails_closed() {
    use uma_vision::{CardSignature, CardSignatureIndex, ObservedPartner};

    let db = crate::runtime_tests::packaged_cards();

    let unit = |axis: usize| {
        let mut v = vec![0.0f32; 16 * 16 * 3];
        v[axis] = 1.0;
        v
    };
    let idx = CardSignatureIndex {
        version: 1,
        side: 16,
        white_mask: false,
        entries: vec![
            CardSignature { id: 30105, vector: unit(0) },
            CardSignature { id: 30130, vector: unit(1) },
            CardSignature { id: 20015, vector: unit(2) },
            CardSignature { id: 102, vector: unit(3) },
            CardSignature { id: 103, vector: unit(4) },
        ],
    };
    let deck: [Option<ObservedDeckSlot>; 6] = [
        Some(ObservedDeckSlot { slot: 0, card_id: Some(30105), limit_break: Some(4), live_vector: None }),
        Some(ObservedDeckSlot { slot: 4, card_id: Some(30130), limit_break: Some(4), live_vector: None }),
        Some(ObservedDeckSlot { slot: 3, card_id: Some(20015), limit_break: Some(4), live_vector: None }),
        Some(ObservedDeckSlot { slot: 5, card_id: Some(30179), limit_break: Some(4), live_vector: None }),
        None,
        None,
    ];
    let mut cached = Default::default();
    let mut det = ObservedTileDetail {
        slot: 4,
        partners: vec![
            // Duplicate Guts (card_type=3) where both 30105 and 30130 exist in index -> resolves slot 1 (30130).
            ObservedPartner { occupied: true, card_type: Some(3), portrait_vector: Some(unit(1)), ..Default::default() },
            // Duplicate Wit (card_type=4) where 30179 is missing from index -> must fail closed!
            ObservedPartner { occupied: true, card_type: Some(4), portrait_vector: Some(unit(2)), ..Default::default() },
            // NPC Otonashi (103 -> npc_slot=1) with no type badge -> resolves npc_slot=1.
            ObservedPartner { occupied: true, card_type: None, portrait_vector: Some(unit(4)), ..Default::default() },
            // Unlisted NPC vector -> must fail closed!
            ObservedPartner { occupied: true, card_type: None, portrait_vector: Some(unit(9)), ..Default::default() },
        ],
        ..Default::default()
    };
    PartnerReferences { cards: Some(db), portraits: Some(&idx), deck_seen: false }
        .resolve_tile_partners(&deck, &mut cached, &mut det);
    assert_eq!(det.partners[0].deck_slot, Some(1));
    assert_eq!(det.partners[1].deck_slot, None);
    assert_eq!(det.partners[2].npc_slot, Some(1));
    assert_eq!(det.partners[3].npc_slot, None);
}

use uma_vision::{CardSignature, CardSignatureIndex, ObservedPartner};

fn vector(i: usize) -> Vec<f32> {
    let mut v = vec![0.; 768];
    v[i] = 1.;
    v
}

fn participant(i: usize, badge: Option<u8>) -> ObservedPartner {
    ObservedPartner {
        occupied: true, card_type: badge, portrait_vector: Some(vector(i)),
        bond_pct: Some(0), low_bond: Some(true), ..Default::default()
    }
}

fn resolve(
    partners: Vec<ObservedPartner>, indexed: bool,
) -> (Vec<ObservedPartner>, [Option<Vec<f32>>; 6]) {
    let ids = [30160,30161,30141,30178,30173,30175];
    let deck = std::array::from_fn(|s| Some(ObservedDeckSlot {
        slot:s, card_id:Some(ids[s]),limit_break:Some(4), live_vector:None,
    }));
    let db = crate::runtime_tests::packaged_cards();
    let index = CardSignatureIndex {
        version: 1, side: 16, white_mask:false,
        entries: ids.into_iter().chain([102,103]).enumerate()
            .map(|(i,id)| CardSignature { id, vector:vector(i) }).collect(),
    };
    let refs = PartnerReferences {
        cards:Some(db), portraits:indexed.then_some(&index), deck_seen: false,
    };
    let mut tile = ObservedTileDetail { partners, ..Default::default() };
    let mut cached=Default::default();
    refs.resolve_tile_partners(&deck,&mut cached,&mut tile);
    (tile.partners,cached)
}

#[test]
fn staff_outscore_misleading_badges_and_supports_do_without_a_badge() {
    let (p,_) = resolve(vec![
        participant(6, Some(0)),participant(7, Some(5)),
        participant(1, None),participant(2, None),
    ],true);
    assert_eq!(p[0].npc_slot,Some(0));
    assert_eq!(p[1].npc_slot,Some(1));
    assert_eq!(p[2].deck_slot,Some(1));
    assert_eq!(p[3].deck_slot,Some(2));
}


#[test]
fn an_unknown_group_cannot_take_the_only_friend_slot() {
    let (people, cache) = resolve(vec![participant(11, Some(6))], true);
    assert_eq!((people[0].deck_slot, people[0].npc_slot), (None, None));
    assert!(cache.iter().all(Option::is_none));
}

#[test]
fn a_unique_badge_settles_a_joint_portrait_tie_without_caching_it() {
    let mut p = participant(0, Some(5));
    let v = p.portrait_vector.as_mut().unwrap();
    v[0] = std::f32::consts::FRAC_1_SQRT_2;
    v[6] = v[0];
    let (p,cache)=resolve(vec![p],true);
    assert_eq!((p[0].deck_slot,p[0].npc_slot),(Some(0),None));
    assert!(cache.iter().all(Option::is_none));
}


#[test]
fn high_confidence_occluded_portrait_matches_without_polluting_cache() {
    let ids = [30160, 30161, 30141, 30178, 30173, 30175];
    let deck = std::array::from_fn(|s| Some(ObservedDeckSlot {
        slot: s, card_id: Some(ids[s]), limit_break: Some(4), live_vector: None,
    }));
    let db = crate::runtime_tests::packaged_cards();
    let mut entries: Vec<_> = ids.into_iter().chain([102, 103]).enumerate()
        .map(|(i, id)| CardSignature { id, vector: vector(i) }).collect();
    // Realistic non-orthogonal Speed cards: dot(30178, 30161) = 0.65.
    let mut v1 = vec![0.0; 768];
    v1[3] = 0.65;
    v1[1] = (1.0 - 0.65_f32 * 0.65).sqrt();
    entries[1].vector = v1;
    let index = CardSignatureIndex { version: 1, side: 16, white_mask: false, entries };
    let refs = PartnerReferences { cards: Some(db), portraits: Some(&index), deck_seen: false };
    let mut p = participant(3, Some(0));
    p.has_hint = Some(true);
    // Live occluded portrait: cos(v, 30178)=0.81, cos(v, 30161)=0.81*0.65 + 0.25*0.76 = 0.7165 (margin 0.0935 < 0.14).
    let mut v = vec![0.0; 768];
    v[3] = 0.81;
    v[1] = 0.25;
    v[30] = (1.0 - 0.81_f32 * 0.81 - 0.25 * 0.25).sqrt();
    p.portrait_vector = Some(v);
    let mut tile = ObservedTileDetail { partners: vec![p], ..Default::default() };
    let mut cache = Default::default();
    refs.resolve_tile_partners(&deck, &mut cache, &mut tile);
    assert_eq!(tile.partners[0].deck_slot, Some(3));
    assert!(cache[3].is_none());
}

#[test]
fn coherent_shift_resolves_unanimous_match_and_fails_closed_on_conflict() {
    let ids = [30160, 30161, 30141, 30173, 30178, 30184];
    let deck = std::array::from_fn(|s| Some(ObservedDeckSlot {
        slot: s, card_id: Some(ids[s]), limit_break: Some(4), live_vector: None,
    }));
    let db = crate::runtime_tests::packaged_cards();
    let entries = ids.into_iter().chain([102, 103, 30082]).enumerate()
        .map(|(i, id)| CardSignature { id, vector: vector(i) }).collect();
    let index = CardSignatureIndex { version: 1, side: 16, white_mask: false, entries };
    let refs = PartnerReferences { cards: Some(db), portraits: Some(&index), deck_seen: false };

    // Nominal vector is tied between slot 4 and slot 5; shifted vector uniquely matches slot 5.
    let mut tied = vec![0.0; 768];
    tied[4] = 0.675;
    tied[5] = 0.675;
    tied[40] = (1.0 - 2.0 * 0.675_f32 * 0.675).sqrt();
    let mut p_ok = participant(5, Some(0));
    p_ok.portrait_vector = Some(tied.clone());
    p_ok.portrait_shifted_vectors = vec![vector(5), tied.clone()];
    (p_ok.has_hint, p_ok.ring) = (Some(false), Some(false));
    let clean = ObservedPartner { has_hint: Some(false), ring: Some(false), ..participant(3, None) };
    let mut tile = ObservedTileDetail { partners: vec![p_ok, clean], ..Default::default() };
    let mut cache = Default::default();
    refs.resolve_tile_partners(&deck, &mut cache, &mut tile);
    assert_eq!((tile.partners[0].deck_slot, tile.partners[1].deck_slot), (Some(5), Some(3)));
    assert_eq!(cache[5], None, "the tied crop would name itself from then on");
    assert_eq!(cache[3], Some(vector(3)));

    // Disagreement across shifts fails closed without falling back to Tier 2.
    let mut p_split = participant(5, Some(0));
    p_split.portrait_vector = Some(tied.clone());
    p_split.portrait_shifted_vectors = vec![vector(4), vector(5)];
    let mut tile = ObservedTileDetail { partners: vec![p_split], ..Default::default() };
    let mut cache = Default::default();
    refs.resolve_tile_partners(&deck, &mut cache, &mut tile);
    assert_eq!((tile.partners[0].deck_slot, tile.partners[0].npc_slot), (None, None));
    assert!(cache.iter().all(Option::is_none));
}

/// Measured on 25 December: in its own place the picture of card 30183 looks 0.71 like itself and
/// 0.71 like the reporter, and 0.94 like itself once it is framed the way it was stored.
#[test]
fn two_cards_of_a_type_are_compared_each_at_their_own_framing() {
    let ids = [30160, 30161, 30141, 30173, 30178, 30184];
    let deck = std::array::from_fn(|s| Some(ObservedDeckSlot {
        slot: s, card_id: Some(ids[s]), limit_break: Some(4), live_vector: None,
    }));
    let index = CardSignatureIndex {
        version: 1, side: 16, white_mask: false,
        entries: ids.into_iter().chain([102, 103]).enumerate().map(|(i, id)| CardSignature { id, vector: vector(i) }).collect(),
    };
    let refs = PartnerReferences { cards: Some(crate::runtime_tests::packaged_cards()), portraits: Some(&index), deck_seen: false };
    let mix = |parts: &[(usize, f32)]| {
        let mut v = vec![0.0; 768];
        parts.iter().for_each(|&(i, x)| v[i] = x);
        v[60] = (1.0 - v.iter().map(|x| x * x).sum::<f32>()).sqrt();
        v
    };
    let named = |portrait: Vec<f32>, others: Vec<Vec<f32>>, badge| {
        let mut p = participant(0, badge);
        (p.portrait_vector, p.portrait_shifted_vectors) = (Some(portrait), others);
        let mut tile = ObservedTileDetail { partners: vec![p], ..Default::default() };
        refs.resolve_tile_partners(&deck, &mut Default::default(), &mut tile);
        (tile.partners[0].deck_slot, tile.partners[0].npc_slot)
    };
    // The other speed card leads in the picture's own place, the real one once it is framed right.
    let own_place = mix(&[(4, 0.70), (5, 0.55)]);
    assert_eq!(named(own_place.clone(), vec![mix(&[(5, 0.90), (4, 0.30)])], Some(0)), (Some(5), None));
    // Equally good at their best, nobody is named.
    assert_eq!(named(own_place, vec![mix(&[(5, 0.70), (4, 0.30)])], Some(0)), (None, None));
    // A badge that no card of the deck has: this is somebody else, whatever the portrait says.
    let types = ids.map(|id| refs.card_type(id));
    let absent = (0..6).find(|&t| !types.contains(&Some(t))).unwrap();
    assert_eq!(named(mix(&[(4, 0.80), (5, 0.55)]), vec![], None), (Some(4), None));
    assert_eq!(named(mix(&[(4, 0.80), (5, 0.55)]), vec![], Some(absent)), (None, None));
    // Unless the game has shown the deck: then it is the badge that was misread.
    let shown = PartnerReferences { deck_seen: true, ..refs };
    let mut p = participant(0, Some(absent));
    p.portrait_vector = Some(mix(&[(4, 0.80), (5, 0.55)]));
    let mut tile = ObservedTileDetail { partners: vec![p], ..Default::default() };
    shown.resolve_tile_partners(&deck, &mut Default::default(), &mut tile);
    assert_eq!((tile.partners[0].deck_slot, tile.partners[0].card_type), (Some(4), types[4]));
    // Staff are stored from this very place, so a likeness is not enough.
    assert_eq!(named(mix(&[(7, 0.80)]), vec![], None), (None, None));
    assert_eq!(named(mix(&[(7, 0.97)]), vec![], None), (None, Some(1)));
}


#[test]
fn the_scenario_friend_competes_with_the_deck_before_a_badge_can_name_a_card() {
    let db = crate::runtime_tests::packaged_cards();
    let other = [30173, 30010, 30178, 30179, 30183, 30187];
    let mut entries: Vec<_> = other.into_iter().chain(NPC_PORTRAITS).enumerate()
        .map(|(i, id)| CardSignature { id, vector: vector(i) }).collect();
    // The two cards and the scenario NPC have the same face.
    entries.extend([30188, 10104].map(|id| CardSignature { id, vector: vector(8) }));
    let index = CardSignatureIndex { version: 1, side: 16, white_mask: false, entries };
    let attempt = |last, badge, tied, seen| {
        let mut ids = other.map(Some);
        ids[5] = last;
        let deck = std::array::from_fn(|slot| Some(ObservedDeckSlot {
            slot, card_id: ids[slot], limit_break: Some(4), live_vector: None,
        }));
        let refs = PartnerReferences { cards: Some(db), portraits: Some(&index), deck_seen: seen };
        let mut ryoka = participant(8, badge);
        ryoka.uncovered_rim = badge.is_none();
        let mut tile = ObservedTileDetail { partners: vec![ryoka], ..Default::default() };
        let mut cache = std::array::from_fn(|_| None);
        if tied {
            cache[2] = Some(vector(8));
        }
        refs.resolve_tile_partners(&deck, &mut cache, &mut tile);
        let p = &tile.partners[0];
        assert_eq!(cache[2].is_some(), tied);
        if p.npc_slot.is_some() {
            assert!(!refs.sees_stranger(&deck, &tile));
            assert_eq!(p.card_type, None);
        }
        (p.deck_slot, p.npc_slot)
    };
    for seen in [false, true] {
        for badge in [None, Some(0), Some(5)] {
            let npc = (seen || badge.is_none()).then_some(2);
            assert_eq!(attempt(Some(other[5]), badge, false, seen), (None, npc));
            assert_eq!(attempt(Some(other[5]), badge, true, seen), (None, None));
        }
        assert_eq!(attempt(None, None, false, seen), (None, None));
        for id in [30188, 10104] {
            assert_eq!(attempt(Some(id), Some(5), false, seen), (Some(5), None));
        }
    }
}

/// One JSON object per line. Paths are relative to the manifest. The six deck IDs are
/// in screen order. Expected partners are card IDs, 102/103/104 for staff or null for unknown.
#[test]
#[ignore = "set CURREN_PARTNER_CASES to an annotated private screenshot manifest"]
fn recorded_training_partners() {
    use std::path::PathBuf;
    use uma_vision::{SelectedTileLayout, TilePartnerRefs, observe_selected_tile};

    #[derive(serde::Deserialize)]
    struct Case {
        file: PathBuf,
        deck: [u32; 6],
        partners: Vec<Option<u32>>,
        #[serde(default)]
        badge_expected: Option<Vec<Option<u8>>>,
        #[serde(default)]
        uncovered_rim: Option<Vec<bool>>,
        #[serde(default)]
        deck_seen: Option<bool>,
    }

    let manifest = PathBuf::from(std::env::var_os("CURREN_PARTNER_CASES").unwrap());
    let layouts: serde_json::Value =
        serde_json::from_str(include_str!("../../../../resources/vision_refs/control_layouts.json")).unwrap();
    let layout: SelectedTileLayout = serde_json::from_value(layouts["training"]["selected_tile"].clone()).unwrap();
    let index = serde_json::from_str(include_str!("../../../../resources/vision_refs/partner_portrait_signatures.json")).unwrap();
    let refs = PartnerReferences { cards: Some(crate::runtime_tests::packaged_cards()), portraits: Some(&index), deck_seen: true };
    let (mut count, mut failed) = (0, 0);
    for line in std::fs::read_to_string(&manifest).unwrap().lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let frame = uma_device::load_frame_png(&manifest.parent().unwrap().join(&case.file)).unwrap();
        let mapper = uma_core::ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let deck = std::array::from_fn(|slot| Some(ObservedDeckSlot {
            slot, card_id: Some(case.deck[slot]), limit_break: None, live_vector: None,
        }));
        let inputs = TilePartnerRefs {
            rows: &[], deck_vectors: &Default::default(), npc_vectors: &Default::default(), ocr: None, five_status: [None; 5],
        };
        let mut tile = observe_selected_tile(0, &frame, &mapper, &layout, &[], 0.8, inputs);
        if let Some(expected) = case.uncovered_rim {
            let read: Vec<_> = tile.partners.iter().map(|p| p.uncovered_rim).collect();
            assert_eq!(read, expected, "exposed portrait rim on frame {}", count + 1);
        }
        if let Some(expected) = case.badge_expected {
            let read: Vec<_> = tile.partners.iter().map(|p| p.card_type).collect();
            if read != expected {
                failed += 1;
                eprintln!("raw badges on frame {}: expected {expected:?}, got {read:?}", count + 1);
            }
        }
        let refs = PartnerReferences { deck_seen: case.deck_seen.unwrap_or(true), ..refs };
        refs.resolve_tile_partners(&deck, &mut Default::default(), &mut tile);
        let actual: Vec<_> = tile.partners.iter().map(|p| {
            p.deck_slot.map(|s| case.deck[s]).or_else(|| p.npc_slot.map(|n| NPC_PORTRAITS[n]))
        }).collect();
        count += 1;
        if actual != case.partners {
            failed += 1;
            eprintln!("case {count} ({}x{}): expected {:?}, got {actual:?}", frame.width, frame.height, case.partners);
        }
    }
    assert!(count > 0);
    assert_eq!(failed, 0, "mismatches in {count} frames");
}
