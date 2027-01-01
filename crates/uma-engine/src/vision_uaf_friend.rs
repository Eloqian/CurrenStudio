//! Progress of the scenario friend (都留岐凉花), from observed play only.
use super::{FriendLostCause, VisionUafHistory};
use crate::scenarios::uaf::UafGuests;
use uma_brain::{CardDatabase, UafCardToken, UafFriendState};
use uma_vision::{ObservedDeckSlot, ObservedTileDetail};

const RYOKA_SSR_CARD_ID: u32 = 30188;
const RYOKA_R_CARD_ID: u32 = 10104;
/// Her own effect starts at this bond.
const UNIQUE_BOND: u8 = 60;
/// Meeting her, the unlock and five outings add more bond than this.
const FINISHED_BOND_GAIN: u8 = 40;
/// Outing recovery and stat multipliers by limit break.
const SSR_BONUS: [(f32, f32); 5] = [(1.4, 1.2), (1.45, 1.21), (1.5, 1.23), (1.55, 1.25), (1.6, 1.25)];
const R_BONUS: [(f32, f32); 5] = [(1.2, 1.1), (1.23, 1.11), (1.26, 1.13), (1.3, 1.15), (1.3, 1.15)];

pub(crate) type Deck = [Option<ObservedDeckSlot>; 6];

pub(crate) fn friend_slot(deck: &Deck) -> Option<usize> {
    deck.iter().position(|s| {
        matches!(s.as_ref().and_then(|s| s.card_id), Some(RYOKA_SSR_CARD_ID | RYOKA_R_CARD_ID))
    })
}

fn without_her(deck: &Deck) -> bool {
    crate::vision_career_uaf::deck_has_ryoka(deck) == Some(false)
}

pub(crate) fn card_types(deck: &Deck, db: Option<&CardDatabase>) -> [Option<u8>; 6] {
    deck.each_ref().map(|s| u8::try_from(db?.card_type(i32::try_from(s.as_ref()?.card_id?).ok()?)?).ok())
}

/// The friend and group cards besides her.
pub(crate) fn guests(deck: &Deck, db: Option<&CardDatabase>) -> UafGuests {
    let her = friend_slot(deck);
    let types = card_types(deck, db);
    let others = || types.iter().enumerate().filter(|&(i, _)| Some(i) != her).map(|(_, ty)| *ty);
    if others().any(|ty| ty == Some(6)) {
        UafGuests::WithGroup
    } else if others().any(|ty| ty == Some(5)) {
        UafGuests::Friends
    } else {
        UafGuests::None
    }
}

/// On how many trainings a card can stand in one turn. From this bond SSR 佐岳五月 has two.
pub(crate) fn places(card_id: u32, bond: u8) -> usize {
    if card_id == 30160 && bond >= 60 { 2 } else { 1 }
}

/// Unknown while anyone on the tile is unidentified, unless she is recognized.
pub(crate) fn friend_on_tile(deck: &Deck, tile: Option<&ObservedTileDetail>) -> Option<bool> {
    let Some(slot) = friend_slot(deck) else { return Some(false) };
    let partners = &tile?.partners;
    if partners.iter().any(|p| p.deck_slot == Some(slot)) {
        return Some(true);
    }
    partners.iter().all(|p| p.deck_slot.is_some() || p.npc_slot.is_some()).then_some(false)
}

impl VisionUafHistory {
    /// Without a picker the trainee went alone, which is certain only while
    /// no outing with the friend can be offered.
    pub(crate) fn outing_without_picker(&self, deck: &Deck) -> Option<bool> {
        let locked = !self.friend_badge_seen && matches!(self.friend_stage, Some(0 | 1));
        (locked || self.friend_badge == Some(false) || self.friend_outings_used == Some(5) || without_her(deck))
            .then_some(false)
    }

    /// The one who came along is somebody else: she was never met, has been out five times or
    /// is not on the list.
    pub(crate) fn friend_stays_home(&self, deck: &Deck) -> bool {
        self.friend_stage == Some(0) || self.friend_outings_used == Some(5) || self.friend_unlisted || without_her(deck)
    }

    /// The same for the turn `turn1` that began with this history. A camp has no outings at all.
    pub(crate) fn friend_cannot_come(&self, deck: &Deck, turn1: u16) -> bool {
        uma_core::uaf_is_summer_camp(turn1) || self.friend_stays_home(deck)
    }

    /// The badge names no card. While she was met but not seen on the list, another friend
    /// or group card of this deck could own it.
    pub(crate) fn badge_unowned(&self, deck: &Deck, db: Option<&CardDatabase>) -> bool {
        self.friend_badge == Some(true) && !self.friend_unlisted && !matches!(self.friend_stage, Some(0 | 2))
            && !self.only_friend(deck, db)
    }

    pub(crate) fn only_friend(&self, deck: &Deck, db: Option<&CardDatabase>) -> bool {
        let her = friend_slot(deck);
        card_types(deck, db).iter().enumerate()
            .all(|(i, ty)| Some(i) == her || ty.is_some_and(|ty| !matches!(ty, 5 | 6)))
    }

    pub(super) fn settle_friend_training(&mut self, turn1: u16, on_tile: Option<bool>, succeeded: bool) {
        if self.friend_stage != Some(0) || on_tile == Some(false) {
            return;
        }
        self.friend_stage = (on_tile == Some(true) && succeeded).then_some(1);
        if self.friend_stage.is_none() {
            self.lost_friend(turn1, if on_tile.is_none() { FriendLostCause::PartnerUnread } else { FriendLostCause::TrainingFailed });
        }
    }

    /// Her bond shows the stage only while she is in sight. The next turns count on from it.
    /// The badge shows the last stage on every turn anew.
    pub(crate) fn keep_friend_stage(&mut self, read: &UafFriendState) {
        if read.kind == 0 || !read.stage_known {
            return;
        }
        self.doubt.lost = None;
        if self.friend_stage.is_none() && read.stage < 2 {
            (self.friend_stage, self.friend_outings_used) = (Some(read.stage), Some(read.outings_used));
        }
    }

    /// A card not seen since the career began, or since a restart, has at least this bond.
    pub(super) fn starting_bond(
        deck: &Deck, slot: usize, db: Option<&CardDatabase>,
    ) -> Option<u8> {
        let card = deck[slot].as_ref()?;
        db?.initial_bond(i32::try_from(card.card_id?).ok()?, card.limit_break?)
    }

    pub(crate) fn friend_state(
        &self,
        deck: &Deck,
        observed_bonds: &crate::vision_career::PartnerBonds,
        cards: &mut [UafCardToken; 6],
        db: Option<&CardDatabase>,
    ) -> UafFriendState {
        let mut out = UafFriendState::default();
        let Some(slot) = friend_slot(deck) else {
            // Training always marked a deck without her as known.
            out.stage_known = deck.iter().all(|s| s.as_ref().is_some_and(|s| s.card_id.is_some()));
            return out;
        };
        let card = deck[slot].as_ref();
        let ssr = card.and_then(|c| c.card_id) == Some(RYOKA_SSR_CARD_ID);
        out.kind = if ssr { 1 } else { 2 };
        out.deck_slot = Some(slot);
        let limit_break = card.and_then(|c| c.limit_break);
        if let Some(&(vital, status)) =
            limit_break.and_then(|lb| if ssr { &SSR_BONUS } else { &R_BONUS }.get(usize::from(lb)))
        {
            (out.vital_bonus, out.status_bonus) = (vital, status);
        }
        let (mut stage, mut outings) = (self.friend_stage, self.friend_outings_used);
        if self.badge_unowned(deck, db) {
            stage = None;
        } else if self.friend_badge_seen && stage != Some(2) && self.only_friend(deck, db) {
            stage = Some(2);
        } else if stage.is_none() && self.doubt.met && outings == Some(0)
            && (self.friend_badge == Some(false) || self.friend_unlisted)
        {
            // The button would keep its badge while an outing with her is left.
            stage = Some(1);
        } else if stage.is_none() && (self.friend_badge == Some(false) || self.friend_unlisted)
            && let Some(bond) = observed_bonds[slot]
            && let Some(start) = Self::starting_bond(deck, slot, db)
            && (outings == Some(0) || bond < start.saturating_add(FINISHED_BOND_GAIN))
        {
            stage = Some(u8::from(self.doubt.met || bond > start));
            outings = Some(0);
        }
        if stage == Some(2) && self.friend_badge == Some(false) {
            // The button keeps its badge as long as an outing with her is left.
            outings = outings.or(Some(5));
        }
        // A completed history, including a comparison case, bounds only an unseen bond.
        // The current bar can be lower after an event. Only the input card gets the estimate.
        cards[slot].friendship = observed_bonds[slot].or_else(|| {
            let last = self.doubt.bond.or(cards[slot].friendship);
            if stage == Some(2) && outings == Some(5) {
                let floor = Self::starting_bond(deck, slot, db).map(|b| b.saturating_add(FINISHED_BOND_GAIN).min(100));
                last.max(floor)
            } else {
                last
            }
        });
        let unique = if ssr { cards[slot].friendship.map(|b| b >= UNIQUE_BOND) } else { Some(false) };
        if let (Some(stage), Some(used), Some(unique)) = (stage, outings, unique) {
            out.stage_known = true;
            out.stage = stage;
            out.outings_used = used;
            out.guyou_effective = unique;
            cards[slot].stage = stage;
        }
        out
    }
}

#[cfg(test)]
#[path = "vision_uaf_friend_tests.rs"]
mod tests;
