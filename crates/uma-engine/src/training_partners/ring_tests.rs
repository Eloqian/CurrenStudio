//! The friendship ring of a group card, from pixels through the packaged layout to the model's input.
use super::*;
use crate::vision_career::VisionCareerTracker;
use uma_brain::UafGuest;
use uma_core::{Frame, PixelFormat, ScenarioKind, SceneId, SourceEpoch, ViewportMapper};
use uma_vision::{SelectedTileLayout, TilePartnerRefs, VisionTurnObservation, observe_selected_tile};

const GROUP: u32 = 30137;
const SKY: [f32; 3] = [104., 176., 250.];

fn layout() -> SelectedTileLayout {
    let all: serde_json::Value =
        serde_json::from_str(include_str!("../../../../resources/vision_refs/control_layouts.json")).unwrap();
    serde_json::from_value(all["training"]["selected_tile"].clone()).unwrap()
}

/// The colours of the ring as measured on recorded pages, counterclockwise from the right.
const RING: [(f32, [f32; 3]); 9] = [
    (0., [129., 230., 154.]), (45., [113., 192., 240.]), (100., [230., 157., 215.]), (180., [237., 175., 240.]),
    (225., [133., 206., 212.]), (315., [230., 232., 123.]), (330., [220., 242., 111.]), (345., [193., 237., 128.]),
    (360., [129., 230., 154.]),
];

/// The first person on a training page with the friend badge and a bond of about 60.
/// `strength` is how far the ring has faded in, `None` for no ring at all. Its thin inner line is there first.
fn page(strength: Option<f32>) -> Frame {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let first = &layout().partners[0];
    let (face, bar) = (first.portrait.pixels(&mapper).unwrap(), first.bond_bar.as_ref().unwrap().region.pixels(&mapper).unwrap());
    let badge = first.type_badge.unwrap().pixels(&mapper).unwrap();
    let middle = (face.x as f32 + face.width as f32 / 2., face.y as f32 + face.height as f32 / 2.);
    let mut bytes = Vec::with_capacity(720 * 1280 * 4);
    for y in 0..1280u32 {
        for x in 0..720u32 {
            let inside = |r: uma_core::StageRect| (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y);
            let (dx, dy) = (x as f32 - middle.0, middle.1 - y as f32);
            let mut pixel = SKY;
            if let Some(strength) = strength && (42.0..=55.0).contains(&dx.hypot(dy)) {
                let angle = dy.atan2(dx).to_degrees().rem_euclid(360.);
                let next = RING.iter().position(|(at, _)| *at > angle).unwrap();
                let ((a, from), (b, to)) = (RING[next - 1], RING[next]);
                let ring: [f32; 3] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * (angle - a) / (b - a));
                let strength = if dx.hypot(dy) < 47. { 1. } else { strength };
                pixel = std::array::from_fn(|i| SKY[i] + (ring[i] - SKY[i]) * strength);
            }
            if inside(bar) { pixel = if (x - bar.x) * 5 < bar.width * 3 { [150., 230., 40.] } else { [112., 108., 118.] }; }
            if inside(badge) { pixel = if (x + y) % 5 < 2 { [255., 255., 255.] } else { [255., 196., 30.] }; }
            bytes.extend(pixel.map(|v| v.round() as u8).into_iter().chain([255]));
        }
    }
    Frame { frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: 1, bytes: bytes.into() }
}

/// Reads the page into a career whose first card is `first`, and asks for the model's input.
fn read(first: u32, strength: Option<f32>) -> (VisionCareerTracker, uma_brain::UafTurnInput, Vec<String>) {
    let (frame, mapper) = (page(strength), ViewportMapper::from_size(720, 1280).unwrap());
    let refs = TilePartnerRefs { rows: &[], deck_vectors: &Default::default(), npc_vectors: &Default::default(), ocr: None, five_status: [None; 5] };
    let mut seen = observe_selected_tile(0, &frame, &mapper, &layout(), &[], 0.8, refs);
    assert_eq!(seen.partners.len(), 1);
    assert_eq!((seen.partners[0].card_type, seen.partners[0].bond_pct), (Some(5), Some(61)));
    (seen.stat_gains, seen.skill_pt_gain, seen.fail_rate, seen.vital_delta_pct) = ([Some(5); 5], Some(4), Some(0), Some(-10.));
    let mut tracker = VisionCareerTracker::default();
    let lobby = crate::ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(30), mood: Some(3), ..Default::default() }), ..Default::default()
    };
    tracker.observe_frame("ring", SourceEpoch(1), "ring", ScenarioKind::Uaf, SceneId::CultivationLobby, &lobby);
    tracker.deck_slots = std::array::from_fn(|slot| Some(ObservedDeckSlot {
        slot, card_id: Some([first, 30110, 30178, 30179, 30154, 30183][slot]), limit_break: Some(4), live_vector: None,
    }));
    tracker.bundle.as_mut().unwrap().max_vital = Some(100);
    tracker.uaf.history.tile_level_gains = [Some(3); 5];
    tracker.uaf.history.training_colors = [Some(uma_core::UafSportColor::Blue); 5];
    let db = crate::runtime_tests::packaged_cards();
    tracker.record_swept_tile(0, seen, None, PartnerReferences { cards: Some(db), portraits: None, deck_seen: true });
    let (input, needs) = tracker.assemble_uaf_input(&Default::default(), None, Some(db), Default::default()).unwrap();
    let unread = needs.items.iter().filter(|m| m.slot == Some(0) && m.code.starts_with("training_")).map(|m| m.code.clone()).collect();
    (tracker, input, unread)
}

#[test]
fn a_group_card_is_read_with_and_without_its_ring_from_the_packaged_layout() {
    let (_, with, unread) = read(GROUP, Some(1.));
    assert_eq!((with.cards[0].guest, with.tiles[0].unwrap().shining, unread), (Some(UafGuest::Passion), true, vec![]));
    let (_, without, unread) = read(GROUP, None);
    assert_eq!((without.cards[0].guest, without.tiles[0].unwrap().shining, unread), (Some(UafGuest::Unseen), false, vec![]));
    let factor = |input: &uma_brain::UafTurnInput| input.tiles[0].unwrap().card_multiplier.unwrap();
    assert!(factor(&with) > factor(&without) * 1.15);
}

#[test]
fn a_ring_that_is_still_fading_in_is_read_again_and_never_taken_for_none() {
    let (tracker, input, unread) = read(GROUP, Some(0.35));
    assert_eq!(tracker.bundle.unwrap().tiles[0].as_ref().unwrap().partners[0].is_rainbow, None);
    assert_eq!((input.cards[0].guest, input.tiles[0].unwrap().card_multiplier), (Some(UafGuest::Unseen), None));
    assert!(unread.iter().any(|code| code == "training_preview" || code == "training_partner_multiplier"), "{unread:?}");
}

#[test]
fn the_ring_changes_nothing_in_a_deck_without_a_group() {
    let seen = [Some(1.), Some(0.35), None].map(|strength| {
        let (tracker, input, unread) = read(30188, strength);
        let tile = tracker.bundle.unwrap().tiles[0].clone().unwrap();
        assert_eq!((tile.partners[0].ring, tile.partners[0].is_rainbow), (None, None));
        (tile, input.tiles, input.cards, unread)
    });
    // The portrait itself lies outside the ring, so the three pages read alike.
    let same = |a: &uma_vision::ObservedTileDetail, b: &uma_vision::ObservedTileDetail| {
        let plain = |d: &uma_vision::ObservedTileDetail| d.partners.iter().map(|p| (p.deck_slot, p.bond_pct, p.has_hint)).collect::<Vec<_>>();
        plain(a) == plain(b)
    };
    assert!(seen.iter().all(|s| same(&s.0, &seen[0].0) && s.1 == seen[0].1 && s.2 == seen[0].2 && s.3 == seen[0].3));
    assert!(!seen[0].1[0].unwrap().shining);
}
