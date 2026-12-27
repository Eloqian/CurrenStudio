//! Support-card identities, limit breaks, hints and UAF card features.

use std::collections::HashMap;

#[path = "uaf_card_params.rs"]
pub(crate) mod uaf_cards;
pub use uaf_cards::{UafTrainingContext, UafTrainingMember};
#[path = "uaf_hints.rs"]
mod uaf_hints;

#[derive(Debug, Clone, Default)]
pub struct CardDatabase {
    card_types: HashMap<i32, i32>,
    uaf_cards: HashMap<i32, uaf_cards::Card>,
}

impl CardDatabase {
    pub(crate) fn insert_catalog_card(
        &mut self,
        id: i32,
        kind: i32,
        effects: Option<uaf_cards::Card>,
    ) {
        self.card_types.insert(id, kind);
        if let Some(card) = effects {
            self.uaf_cards.insert(id, card);
        }
    }

    pub fn has_effects(&self, card_id: i32) -> bool {
        self.uaf_cards.contains_key(&card_id)
    }

    pub fn card_type(&self, card_id: i32) -> Option<i32> {
        self.card_types.get(&card_id).copied()
    }
}
