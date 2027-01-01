//! Observed UAF training rewards and partner locations share the same five slots.

use super::VisionUafHistory;
use crate::vision_career::VisionTurnBundle;
use uma_brain::{
    CardDatabase, UafCardToken, UafNpcObservation, UafTileObservation,
    UafTrainingContext, UafTrainingMember,
};
use uma_vision::{ObservedDeckSlot, ObservedTileDetail};

fn tile_multiplier(
    db: &CardDatabase,
    deck: &[Option<ObservedDeckSlot>; 6],
    detail: &ObservedTileDetail,
    slot: usize,
    ctx: &UafTrainingContext,
) -> Option<(f32, bool)> {
    // A settled page without portraits is a training nobody joined.
    if detail.slot != slot || !VisionUafHistory::identified_partners(&detail.partners) {
        return None;
    }
    let left = ctx.vital.zip(detail.vital_delta_pct)
        .map(|(vital, change)| (f32::from(vital) + change * f32::from(ctx.max_vital) / 100.0).round().max(0.0) as u16);
    let ctx = &UafTrainingContext { vital_after: left, ..*ctx };
    let mut members = Vec::with_capacity(detail.partners.len());
    for p in &detail.partners {
        let Some(i) = p.deck_slot else { continue };
        let s = deck[i].as_ref()?;
        members.push(UafTrainingMember {
            id: i32::try_from(s.card_id?).ok()?,
            limit_break: s.limit_break?,
            bond: p.bond_pct,
            shining: p.is_rainbow,
        });
    }
    db.uaf_training_multiplier(&members, slot, ctx)
}

impl VisionUafHistory {
    /// A consultation moves every card of its source colour together, even when
    /// the earlier count was misread. A split group is a correction. A flashing
    /// card without its level is not evidence of a change.
    pub(crate) fn shows_color_swap(&self, page: &uma_vision::UafTrainingObservation) -> bool {
        let before = &self.training_colors;
        let now = &page.training_colors;
        (0..5).any(|i| {
            page.tile_sport_levels[i].is_some()
                && crate::vision_assemble::differs(before[i], now[i])
                && (0..5).all(|j| before[j] != before[i] || now[j].is_none() || now[j] == now[i])
        })
    }

    /// Every occupied row identifies exactly one distinct participant,
    /// even if a missing mood currently prevents computing the multiplier.
    pub(crate) fn identified_partners(partners: &[uma_vision::ObservedPartner]) -> bool {
        let mut seen = [false; 9];
        partners.iter().all(|p| {
            let slot = match (p.occupied, p.deck_slot, p.npc_slot) {
                (true, Some(i @ 0..6), None) => i,
                (true, None, Some(i @ 0..3)) => 6 + i,
                _ => return false,
            };
            !std::mem::replace(&mut seen[slot], true)
        })
    }

    /// Sport level steps that raise a training. Summer camp runs every training at 5.
    fn training_levels(&self, turn: u16) -> [Option<u8>; 5] {
        std::array::from_fn(|i| {
            if uma_core::uaf_is_summer_camp(turn) {
                return Some(5);
            }
            let sport = self.sport_levels[self.training_colors[i]?.index() * 5 + i]?;
            (!self.level_drift_dirty).then_some((sport / 10).clamp(1, 5))
        })
    }

    pub(super) fn training_tiles(
        &self,
        bundle: &VisionTurnBundle,
        cards: &mut [UafCardToken; 6],
        npcs: &mut [UafNpcObservation; 3],
        deck: &[Option<ObservedDeckSlot>; 6],
        db: Option<&CardDatabase>,
    ) -> [Option<UafTileObservation>; 5] {
        let deck_types = super::friend::card_types(deck, db);
        let ctx = bundle.mood.zip(bundle.max_vital).map(|(mood, max_vital)| UafTrainingContext {
            deck_types,
            mood,
            turn: bundle.turn,
            vital: bundle.lobby_vital,
            vital_after: None,
            max_vital,
            total_bond: cards.iter().try_fold(0, |sum, card| Some(sum + u16::from(card.friendship?))),
            levels: self.training_levels(bundle.turn),
        });
        std::array::from_fn(|i| {
            let d = bundle.tiles[i].as_ref()?;
            for part in &d.partners {
                if let Some(ds) = part.deck_slot.filter(|&s| s < 6) {
                    cards[ds].at_train[i] = true;
                    // Friends teach no skill.
                    if part.has_hint == Some(true) && deck_types[ds] != Some(5) {
                        cards[ds].is_hint = true;
                    }
                } else if let Some(npc) = part.npc_slot.and_then(|n| npcs.get_mut(n)) {
                    npc.at_train[i] = true;
                    npc.friendship = part.bond_pct;
                }
            }
            let stat_gains = [
                i32::from(d.stat_gains[0]?),
                i32::from(d.stat_gains[1]?),
                i32::from(d.stat_gains[2]?),
                i32::from(d.stat_gains[3]?),
                i32::from(d.stat_gains[4]?),
            ];
            let sp_gain = i32::from(d.skill_pt_gain?);
            let max_v = f32::from(bundle.max_vital?);
            let vital_change = (d.vital_delta_pct? * max_v / 100.0).round() as i32;
            let factor =
                db.zip(ctx.as_ref()).and_then(|(db, ctx)| tile_multiplier(db, deck, d, i, ctx));
            Some(UafTileObservation {
                stat_gains,
                sp_gain,
                vital_change,
                fail_rate: d.fail_rate?,
                level_gain: self.level_gain(i, bundle.turn),
                shining: factor.map_or_else(
                    || d.partners.iter().any(|p| p.is_rainbow == Some(true)),
                    |v| v.1,
                ),
                card_multiplier: factor.map(|v| v.0),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_vision::ObservedPartner;

    #[test]
    fn unique_effects_follow_the_career_or_stay_unknown() {
        let db = crate::runtime_tests::packaged_cards();
        let ctx = UafTrainingContext {
            deck_types: [None; 6], mood: 3, turn: 60, vital: Some(50), vital_after: Some(30), max_vital: 100,
            total_bond: Some(450), levels: [Some(1), Some(2), Some(3), Some(4), Some(5)],
        };
        let one = |id, training, shining, ctx: &UafTrainingContext| {
            let member = UafTrainingMember { id, limit_break: 4, bond: Some(80), shining: Some(shining) };
            db.uaf_training_multiplier(&[member], training, ctx).map(|v| v.0)
        };
        // Same card and mood, so only the training bonus moves the factor.
        let bonus = |id, training, ctx: &UafTrainingContext| {
            let factor = one(id, training, false, ctx).unwrap();
            ((factor / 1.05 - 1.) * 100.).round() as i32
        };
        let none = UafTrainingContext { total_bond: Some(0), vital: Some(0), ..ctx };
        for id in [30099, 30111, 30208] {
            let t = usize::from(db.card_type(id) == Some(0));
            assert_eq!(bonus(id, t, &ctx) - bonus(id, t, &none), 15, "{id}");
            assert_eq!(one(id, t, false, &UafTrainingContext { total_bond: None, ..ctx }), None);
        }
        for id in [30107, 30123] {
            assert_eq!(bonus(id, 3, &ctx) - bonus(id, 1, &ctx), 10, "{id}");
            assert_eq!(one(id, 3, false, &UafTrainingContext { levels: [None; 5], ..ctx }), None);
        }
        for id in [30115, 30169] {
            let full = UafTrainingContext { vital: Some(110), ..ctx };
            assert_eq!(bonus(id, 0, &full) - bonus(id, 0, &none), 15, "{id}");
            assert_eq!(one(id, 0, false, &UafTrainingContext { vital: None, ..ctx }), None);
        }
        let low = UafTrainingContext { levels: [Some(1); 5], ..ctx };
        assert_eq!(bonus(30148, 0, &ctx) - bonus(30148, 0, &low), 8);
        assert_eq!(one(30207, 0, false, &ctx), None, "no values on record");
    }

    /// Fans, learned skills and earlier friendship trainings follow the turn, as in training.
    #[test]
    fn effects_without_a_number_on_the_page_are_what_the_network_learned() {
        let db = crate::runtime_tests::packaged_cards();
        let at = |turn, vital_after| UafTrainingContext {
            deck_types: [None; 6], mood: 3, turn, vital: Some(80), vital_after, max_vital: 100,
            total_bond: Some(450), levels: [Some(1); 5],
        };
        let one = |id, training, bond, ctx: &UafTrainingContext| {
            let member = UafTrainingMember { id, limit_break: 4, bond: Some(bond), shining: None };
            db.uaf_training_multiplier(&[member], training, ctx)
        };
        let bonus = |id, turn| ((one(id, 1, 60, &at(turn, None)).unwrap().0 / 1.05 - 1.) * 100.).round() as i32;
        for (id, steps) in [
            (30086, [(34, 0), (41, 4), (43, 5), (59, 14), (60, 20)]),
            (30134, [(1, 4), (6, 4), (7, 8), (25, 20), (78, 20)]),
            (30166, [(1, 5), (6, 5), (7, 10), (13, 15), (78, 15)]),
        ] {
            for (turn, wanted) in steps {
                assert_eq!(bonus(id, turn) - (bonus(id, steps[0].0) - steps[0].1), wanted, "{id} on turn {turn}");
            }
        }
        let friendship = |id, training, left| {
            let (factor, shines) = one(id, training, 80, &at(60, left)).unwrap();
            assert!(shines);
            factor
        };
        // The less vitality the training leaves, the more it is worth.
        assert!((friendship(30094, 3, Some(30)) / friendship(30094, 3, Some(100)) - 1.15 / 1.05).abs() < 1e-5);
        assert_eq!(one(30094, 3, 80, &at(60, None)), None);
        for (id, training, own) in [(30091, 4, 1.20), (30112, 3, 1.25)] {
            let rest = one(id, training, 60, &at(60, None)).unwrap().0;
            assert!((friendship(id, training, None) / rest - own * 1.15).abs() < 1e-5, "{id}");
        }
    }

    #[test]
    fn missing_ambiguous_or_contradictory_partners_keep_the_training_mask_closed() {
        let db = crate::runtime_tests::packaged_cards();
        let mut deck = std::array::from_fn(|_| None);
        deck[0] = Some(ObservedDeckSlot {
            slot: 0,
            card_id: Some(30057),
            limit_break: Some(4),
            live_vector: None,
        });
        let mut tile = ObservedTileDetail::default();
        let mut deck_types = [None; 6];
        deck_types[0] = Some(0);
        let ctx = UafTrainingContext {
            deck_types, mood: 3, turn: 30, vital: None, vital_after: None, max_vital: 100, total_bond: None, levels: [None; 5],
        };
        let calc = |d: &ObservedTileDetail| tile_multiplier(db, &deck, d, 0, &ctx);
        assert_eq!(calc(&tile), Some((1.0, false)));
        tile.partners.push(ObservedPartner {
            occupied: true,
            ..Default::default()
        });
        assert!(calc(&tile).is_none());
        tile.partners[0].deck_slot = Some(0);
        assert!(calc(&tile).is_none());
        tile.partners[0].bond_pct = Some(80);
        let (value, shining) = calc(&tile).unwrap();
        assert!(shining && (value - 1.05 * 1.1 * 1.25).abs() < 1e-6);
        tile.partners[0].is_rainbow = Some(false);
        assert!(calc(&tile).is_none());
        tile.partners[0].bond_pct = Some(60);
        assert!(!calc(&tile).unwrap().1);
        tile.partners.push(tile.partners[0].clone());
        assert!(calc(&tile).is_none());
    }
}
