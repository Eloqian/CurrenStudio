//! The deck of the career: the pages that show it, and signs that the one on record is another's.
//! The automatic career reads it from the menu once after every start, whatever is on record.
use crate::ObservedControls;
use crate::vision_career::{VisionCareerTracker, keep_bonds};
use crate::vision_sweep::SweepAction;
use uma_core::{ActionIntent, SceneId};
use uma_vision::ObservedDeckSlot;

pub(crate) const OPEN_MENU: &str = "open menu for deck";
pub(crate) const OPEN_FORMATION: &str = "open formation for deck";
const ATTEMPTS: u8 = 2;
/// A fading card looks at least 0.67 like itself, another one at most 0.21.
const SAME_PICTURE: f32 = 0.45;

impl VisionCareerTracker {
    /// On the deck page the player still changes cards, so a slot is only what it shows now. So it
    /// is on the page that settles a doubt. Otherwise incomplete pages take nothing away.
    pub(crate) fn observe_deck(&mut self, scene: SceneId, controls: &ObservedControls) {
        self.doubt_career(controls);
        let Some(slots) = &controls.deck_slots else { return };
        if !self.uaf.deck_seen && slots.iter().all(|s| s.card_id.is_some() && s.limit_break.is_some()) {
            // Even a confirmation of the same six IDs settles a conflicting portrait.
            self.uaf.deck_seen = true;
            self.uaf.deck_changed = true;
        }
        let settles = controls.formation_summary && std::mem::take(&mut self.uaf.career_doubted);
        if settles {
            self.uaf.other_trainee = None;
        }
        for slot in slots {
            let i = slot.slot;
            let Some(current) = self.deck_slots.get_mut(i) else { continue };
            let old = current.as_ref().and_then(|s| s.card_id);
            // While the page fades a card can be unreadable, but its picture is still the one from before.
            if slot.card_id.is_none() && slot.live_vector.as_ref().zip(self.deck_vectors[i].as_ref())
                .is_some_and(|(now, before)| uma_vision::card_matcher::cosine_similarity(now, before) >= SAME_PICTURE)
            {
                continue;
            }
            let replaced = if settles || scene == SceneId::PrepDeck { old != slot.card_id }
                else { old.zip(slot.card_id).is_some_and(|(old, new)| old != new) };
            if replaced {
                *current = None;
                self.deck_vectors[i] = None;
                self.partner_vectors[i] = None;
                self.card_bonds[i] = None;
            }
            if slot.card_id.is_none() && slot.limit_break.is_none() && slot.live_vector.is_none() { continue; }
            if let Some(vector) = &slot.live_vector {
                self.deck_vectors[i] = Some(vector.clone());
            }
            let known = current.take();
            let next = ObservedDeckSlot {
                slot: i,
                card_id: slot.card_id.or(known.as_ref().and_then(|s| s.card_id)),
                limit_break: slot.limit_break.or(known.as_ref().and_then(|s| s.limit_break)),
                live_vector: slot.live_vector.clone().or(known.as_ref().and_then(|s| s.live_vector.clone())),
            };
            self.uaf.deck_changed |= known.is_none_or(|s| s.card_id != next.card_id);
            *current = Some(next);
        }
    }

    /// No page has shown the deck since the start, and an event belongs to another trainee. A card
    /// proves nothing: the game also plays events of cards that are not in the deck.
    fn doubt_career(&mut self, controls: &ObservedControls) {
        let Some(shown) = controls.event_trainee.map(|id| id as i32) else { return };
        if *self.uma_id.get_or_insert(shown) != shown && !self.uaf.deck_seen {
            self.uaf.career_doubted = true;
            self.uaf.other_trainee = Some(shown);
        }
    }

    /// The same question about the people on a training that was just read.
    pub(crate) fn doubt_partners(&mut self, slot: usize, refs: crate::PartnerReferences<'_>) {
        if !self.uaf.deck_seen && !self.uaf.career_doubted
            && let Some(tile) = self.bundle.as_ref().and_then(|b| b.tiles[slot].as_ref())
        {
            self.uaf.career_doubted = refs.sees_stranger(&self.deck_slots, tile);
        }
    }

    /// The pictures of the people on each training are kept, so a deck read later still names them.
    pub(crate) fn rename_partners(&mut self, refs: crate::PartnerReferences<'_>) {
        if !std::mem::take(&mut self.uaf.deck_changed) {
            return;
        }
        let Some(b) = self.bundle.as_mut() else { return };
        for tile in b.tiles.iter_mut().flatten() {
            // Whether the ring counts depends on whose portrait it is.
            tile.partners.iter_mut().for_each(|p| p.is_rainbow = None);
            refs.resolve_tile_partners(&self.deck_slots, &mut self.partner_vectors, tile);
            keep_bonds(&mut self.card_bonds, tile);
        }
        b.input_rev += 1;
    }

    fn deck_unread(&self) -> bool {
        !self.uaf.deck_seen || self.uma_id.is_none() || self.deck_slots.iter().any(|s| {
            s.as_ref().is_none_or(|s| s.card_id.is_none() || s.limit_break.is_none())
        })
    }

    pub(crate) fn drive_deck(
        &self, scene: SceneId, controls: &ObservedControls,
    ) -> Option<SweepAction> {
        if !self.deck_unread() {
            return None;
        }
        let (target, reason) = match scene {
            SceneId::CultivationLobby if self.uaf.deck_attempts < ATTEMPTS => {
                (controls.career_menu_button?, OPEN_MENU)
            }
            // Nothing on this page can be used before the deck is known.
            SceneId::Training if self.uaf.career_doubted && self.uaf.deck_attempts < ATTEMPTS => {
                (controls.dismiss_notice?, "return to lobby for deck")
            }
            SceneId::SystemModal if controls.formation_summary && self.requested_pages().formation => {
                return Some(SweepAction::Wait("await complete formation"));
            }
            SceneId::SystemModal if self.uaf.deck_menu_open => {
                (controls.career_menu_formation?, OPEN_FORMATION)
            }
            _ => return None,
        };
        Some(SweepAction::Tap(ActionIntent::Tap { x: target.0, y: target.1, reason: reason.into() }))
    }
}

#[test]
fn an_unknown_deck_opens_the_menu_then_the_formation() {
    let mut t = VisionCareerTracker::default();
    let controls = ObservedControls {
        career_menu_button: Some((1, 2)), career_menu_formation: Some((3, 4)), dismiss_notice: Some((5, 6)), ..Default::default()
    };
    let target = |t: &VisionCareerTracker, scene| match t.drive_deck(scene, &controls) {
        Some(SweepAction::Tap(ActionIntent::Tap { x, y, .. })) => Some((x, y)),
        _ => None,
    };
    // A menu the player opened stays the player's.
    assert_eq!(target(&t, SceneId::SystemModal), None);
    assert_eq!(target(&t, SceneId::Training), None);
    t.uaf.career_doubted = true;
    assert_eq!(target(&t, SceneId::Training), Some((5, 6)));
    assert_eq!(target(&t, SceneId::CultivationLobby), Some((1, 2)));
    t.uaf.deck_menu_open = true;
    assert_eq!(target(&t, SceneId::SystemModal), Some((3, 4)));
    t.uaf.deck_attempts = ATTEMPTS;
    assert_eq!(target(&t, SceneId::CultivationLobby), None);
    t.uaf.reading.missing = vec![crate::follow::FollowMissing::new("support_card_id", Some(0), true)];
    let formation = ObservedControls { formation_summary: true, ..Default::default() };
    assert!(matches!(t.drive_deck(SceneId::SystemModal, &formation), Some(SweepAction::Wait(_))));
    t.uma_id = Some(100201);
    t.uaf.deck_seen = true;
    t.deck_slots = std::array::from_fn(|slot| Some(ObservedDeckSlot {
        slot, card_id: Some(30110), limit_break: Some(4), live_vector: None,
    }));
    assert_eq!(target(&t, SceneId::SystemModal), None);
    assert!(t.drive_deck(SceneId::SystemModal, &formation).is_none());
}
