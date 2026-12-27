/// Six distinct support cards in slot order with visually confirmed limit breaks.
/// Each entry encodes card ID × 10 + limit break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedDeck {
    encoded: [i32; 6],
}

impl VerifiedDeck {
    pub(crate) fn from_slots(slots: &[uma_vision::ObservedDeckSlot; 6]) -> Option<Self> {
        let mut encoded = [0; 6];
        for (i, s) in slots.iter().enumerate() {
            let id = s.card_id.filter(|&id| (1..=999_999).contains(&id))?;
            let lb = s.limit_break.filter(|&lb| lb <= 4)?;
            if s.slot != i || encoded[..i].iter().any(|card| card / 10 == id as i32) {
                return None;
            }
            encoded[i] = id as i32 * 10 + i32::from(lb);
        }
        Some(Self { encoded })
    }

    pub fn card_ids(&self) -> [i32; 6] {
        self.encoded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_vision::ObservedDeckSlot;

    #[test]
    fn a_saved_deck_needs_every_card_and_every_limit_break() {
        let mut slots = std::array::from_fn(|slot| ObservedDeckSlot {
            slot, card_id: Some(10001 + slot as u32), limit_break: Some(0), live_vector: None,
        });
        assert_eq!(VerifiedDeck::from_slots(&slots).unwrap().card_ids()[0], 100010);
        slots[3].limit_break = None;
        assert!(VerifiedDeck::from_slots(&slots).is_none());
        slots[3].limit_break = Some(4);
        slots[5].card_id = None;
        assert!(VerifiedDeck::from_slots(&slots).is_none());
    }
}
