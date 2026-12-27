use super::*;
use crate::PartnerReferences;
use uma_brain::CardDatabase;
use uma_core::{
    AnchorZone, Frame, PixelFormat, ViewportMapper,
};
use uma_vision::{
    AnchoredRegion, BondBarSpec, HsvRange, ObservedPartner, PartnerSlotLayout,
    VisionTurnObservation,
};

fn career(scenario: ScenarioKind, turn: u16) -> (VisionCareerTracker, CardDatabase) {
    let mut tracker = VisionCareerTracker::default();
    let slots = std::array::from_fn(|slot| {
        let id = if slot == 5 {
            30137
        } else {
            30001 + slot as u32
        };
        ObservedDeckSlot {
            slot,
            card_id: Some(id),
            limit_break: Some(0),
            live_vector: None,
        }
    });
    let db = crate::runtime_tests::packaged_cards().clone();
    let controls = ObservedControls {
        deck_slots: Some(slots),
        hud_turn: Some(VisionTurnObservation {
            turn: Some(turn),
            vital_pct: Some(80.0),
            mood: Some(3),
            skill_pt: Some(100),
            five_status: [Some(150); 5],
            ..Default::default()
        }),
        observed_caps: Some([1200; 5]),
        illness: Some(false),
        ..Default::default()
    };
    let scene = SceneId::CultivationLobby;
    let run = tracker.resolve_run_id(SourceEpoch(1), scenario, scene, Some(turn));
    tracker.observe_frame(
        "local",
        SourceEpoch(1),
        &run,
        scenario,
        scene,
        &controls,
    );
    for slot in 0..5 {
        tracker.record_swept_tile(
            slot,
            ObservedTileDetail {
                slot,
                stat_gains: [Some(3); 5],
                skill_pt_gain: Some(2),
                fail_rate: Some(1),
                vital_delta_pct: Some(-15.0),
                facility_level: Some(1),
                ..Default::default()
            },
            None,
            Default::default(),
        );
    }
    (tracker, db)
}



// Raw RGBA crop with a blue support badge and an orange bond bar. No glow probe.
fn partner(bond: u32) -> ObservedPartner {
    let mapper = ViewportMapper::from_size(400, 720).unwrap();
    let mut pixels = vec![0; 400 * 720 * 4];
    let region = |corners| AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    };
    let badge = region([0.1, 0.2, 0.15, 0.24]);
    let bar = region([0.25, 0.4, 0.5, 0.41]);
    for r in [bar, badge] {
        let rect = r.pixels(&mapper).unwrap();
        for y in rect.y..rect.y + rect.height {
            for x in rect.x..rect.x + rect.width {
                let offset = ((y * 400 + x) * 4) as usize;
                let color = if r == badge {
                    [12, 160, 255, 255]
                } else if x - rect.x < (rect.width * bond + 50) / 100 {
                    [255, 130, 12, 255]
                } else {
                    [42, 42, 42, 255]
                };
                pixels[offset..offset + 4].copy_from_slice(&color);
            }
        }
    }
    let frame = Frame {
        frame_id: 1,
        width: 400,
        height: 720,
        format: PixelFormat::Rgba8,
        captured_at_ms: 1,
        bytes: pixels.into(),
    };
    let layout = PartnerSlotLayout {
        portrait: region([0.1, 0.2, 0.5, 0.4]),
        type_badge: Some(badge),
        bond_bar: Some(BondBarSpec {
            region: bar,
            tier_colors: [[190., 240.], [90., 140.], [20., 45.], [48., 62.]].map(|hue_deg| {
                HsvRange {
                    hue_deg,
                    saturation: [0.5, 1.0],
                    value: [0.5, 1.0],
                }
            }),
            track: HsvRange {
                hue_deg: [0., 360.],
                saturation: [0., 0.1],
                value: [0., 0.3],
            },
        }),
        hint_badge: None,
        friendship_ring: None,
    };
    uma_vision::card_matcher::observe_partner_slot(
        &frame,
        &mapper,
        &layout,
        &Default::default(),
        &Default::default(),
    )
    .unwrap()
}

#[test]
fn a_bond_of_80_read_from_the_bar_makes_a_friendship_training() {
    let (mut tracker, db) = career(ScenarioKind::Uaf, 46);
    let refs = PartnerReferences {
        cards: Some(&db),
        ..Default::default()
    };
    assert_eq!(refs.card_type(30137), Some(5));
    for (bond, expected) in [(79, 0), (80, 1)] {
        let part = partner(bond);
        assert_eq!(
            (part.bond_pct, part.card_type, part.is_rainbow),
            (Some(bond as u8), Some(0), None)
        );
        let mut tile = tracker.bundle.as_ref().unwrap().tiles[0].clone().unwrap();
        tile.partners = vec![part];
        tracker.record_swept_tile(0, tile, None, refs);
        assert_eq!(tracker.build_rule_turn().trainings[0].as_ref().unwrap().rainbows, expected);
    }
}
