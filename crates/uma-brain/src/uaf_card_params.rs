//! Project a filled support-card limit break into the 77 static v2.1 channels.
use serde::Deserialize;

use super::CardDatabase;

#[path = "uaf_multiplier.rs"]
mod multiplier;
pub use multiplier::{UafTrainingContext, UafTrainingMember};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Card {
    pub(crate) source: String,
    #[serde(deserialize_with = "crate::game_data::present")]
    pub(crate) unique: Option<UniqueEffect>,
    pub(crate) hint_skills: Vec<u32>,
    pub(crate) levels: [Level; 5],
}

impl Card {
    /// What the card has at this limit break. `None` while its unique effect is locked.
    fn unique_at(&self, limit_break: u8) -> Option<&UniqueEffect> {
        self.unique.as_ref().filter(|u| limit_break >= u.from)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UniqueEffect {
    #[serde(rename = "type")]
    pub(crate) kind: u8,
    pub(crate) params: [i32; 6],
    /// The first limit break whose level cap reaches the level that unlocks it.
    pub(crate) from: u8,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Level {
    pub(crate) friendship: f32,
    pub(crate) mood: f32,
    pub(crate) training: f32,
    pub(crate) stat_bonus: [f32; 6],
    pub(crate) hint_stat_bonus: [f32; 6],
    pub(crate) wit_recovery: f32,
    pub(crate) hint_rate: f32,
    pub(crate) specialty: f32,
    pub(crate) failure_down: f32,
    pub(crate) energy_down: f32,
    pub(crate) race_bonus: f32,
    pub(crate) initial_bond: u8,
}
impl Level {
    pub(crate) fn valid(&self) -> bool {
        [
            self.friendship,
            self.mood,
            self.training,
            self.wit_recovery,
            self.hint_rate,
            self.specialty,
            self.failure_down,
            self.energy_down,
            self.race_bonus,
        ]
        .into_iter()
        .chain(self.stat_bonus)
        .chain(self.hint_stat_bonus)
        .all(|v| v.is_finite() && v >= 0.0)
    }
}

impl CardDatabase {
    /// Bond with this card when a career starts.
    pub fn initial_bond(&self, id: i32, limit_break: u8) -> Option<u8> {
        Some(self.uaf_cards.get(&id)?.levels.get(usize::from(limit_break))?.initial_bond)
    }

    /// Returns card parameters, configured hint target and aggregate race bonus contribution.
    pub fn uaf_card_features(
        &self,
        id: i32,
        limit_break: u8,
        deck_types: &[Option<u8>; 6],
    ) -> Option<([f32; 77], f32)> {
        let card = self.uaf_cards.get(&id)?;
        let level = card.levels.get(usize::from(limit_break))?;
        let mut out = [0.0; 77];
        out[self.card_type(id)? as usize] = 1.0;
        out[7] = level.friendship * 0.04;
        out[8] = level.mood * 0.02;
        out[9] = level.training * 0.05;
        out[10..16].copy_from_slice(&level.stat_bonus.map(|v| v * 0.5));
        out[16] = level.wit_recovery * 0.2;
        out[17..23].copy_from_slice(&level.hint_stat_bonus.map(|v| v * 0.05));
        out[23] = level.hint_rate * 0.02;
        out[24] = level.specialty * 0.02;
        out[25] = level.failure_down * 0.04;
        out[26] = level.energy_down * 0.05;
        let unique = card.unique_at(limit_break);
        let kind = unique.map_or(0, |u| u.kind);
        let tag = match kind {
            1 | 2 => {
                let [_, bond, k1, v1, k2, v2] = unique?.params;
                effect(&mut out, k1, v1 as f32);
                effect(&mut out, k2, v2 as f32);
                if id == 30137 {
                    effect(&mut out, 1, 10.0);
                    effect(&mut out, 2, 15.0);
                }
                match bond {
                    80 => 1,
                    100 => 2,
                    _ => 34,
                }
            }
            6 => {
                let p = unique?.params;
                effect(&mut out, 1, p[1] as f32 * p[3] as f32);
                6
            }
            16 => {
                let [_, category, key, value, count, _] = unique?.params;
                effect(&mut out, key, value as f32 * count as f32);
                match (category, count) {
                    (1, 5) => 16,
                    (1, 3) => 30,
                    (2, 3) => 31,
                    (3, 3) => 32,
                    _ => 34,
                }
            }
            17 => {
                effect(&mut out, 8, unique?.params[3] as f32);
                17
            }
            20 | 21 => {
                let mut counts = [0u8; 7];
                for &ty in deck_types {
                    *counts.get_mut(usize::from(ty?))? += 1;
                }
                if kind == 20 {
                    counts[5] += counts[6];
                    for i in 0..6 {
                        out[64 + i] = f32::from(counts[i].min(2)) * 0.5;
                    }
                } else {
                    let [_, min_types, key, value, ..] = unique?.params;
                    if (counts.iter().filter(|&&n| n > 0).count() as i32) < min_types {
                        return Some((out, level.race_bonus));
                    }
                    effect(&mut out, key, value as f32);
                }
                kind
            }
            // Types 5 and 15 intentionally have no one-hot entry in v2.1.
            5 | 15 => return Some((out, level.race_bonus)),
            0..=19 => kind,
            _ => 34,
        };
        out[29 + usize::from(tag)] = 1.0;
        Some((out, level.race_bonus))
    }
}

fn effect(out: &mut [f32; 77], key: i32, value: f32) {
    let (index, scale) = match key {
        3..=7 => (key as usize - 3, 0.5),
        30 => (5, 0.5),
        1 => (6, 0.04),
        2 => (7, 0.02),
        8 => (8, 0.05),
        27 => (9, 0.04),
        28 => (10, 0.05),
        31 => (11, 0.2),
        41 => return out[64..69].fill(0.5),
        _ => return,
    };
    out[64 + index] = value * scale;
}
