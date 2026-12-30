//! Recover the support contribution to one visible UAF training preview.
use super::CardDatabase;

#[derive(Clone, Copy)]
pub struct UafTrainingMember {
    pub id: i32,
    pub limit_break: u8,
    pub bond: Option<u8>,
    pub shining: Option<bool>,
}

/// Career values that some unique effects scale with.
#[derive(Clone, Copy)]
pub struct UafTrainingContext {
    pub deck_types: [Option<u8>; 6],
    pub mood: u8,
    /// Counted from 1.
    pub turn: u16,
    pub vital: Option<u16>,
    /// What this training leaves of it.
    pub vital_after: Option<u16>,
    pub max_vital: u16,
    /// Sum over the whole deck.
    pub total_bond: Option<u16>,
    /// Current level of each training, 1 to 5.
    pub levels: [Option<u8>; 5],
}

impl CardDatabase {
    /// Whether this training preview must wait for the card's current bond.
    pub fn uaf_training_needs_bond(&self, id: i32, limit_break: u8, training: usize, shining: Option<bool>) -> bool {
        let specialty = self.card_type(id) == Some(training as i32);
        if specialty && shining.is_none() {
            return true;
        }
        // A card can have a bond threshold for a bonus unrelated to training.
        let Some(unique) = self.uaf_cards.get(&id).and_then(|c| c.unique_at(limit_break)) else { return false };
        let relevant = |key| matches!(key, 2 | 8) || (key == 1 && shining == Some(true));
        match unique.kind {
            1 | 2 => relevant(unique.params[2]) || relevant(unique.params[4]) || id == 30137,
            3 => !specialty,
            _ => false,
        }
    }

    /// Returns the model's card multiplier and whether any participant shines.
    /// `None` means an input was not read.
    ///
    /// Fans, earlier friendship trainings and learned skills are not on these pages. The
    /// simulator the network learned in does not track them either: there these effects follow
    /// the turn (`SupportCard::getCardEffect`), so that is what this input means for it.
    pub fn uaf_training_multiplier(
        &self,
        members: &[UafTrainingMember],
        training: usize,
        ctx: &UafTrainingContext,
    ) -> Option<(f32, bool)> {
        let mood = ctx.mood;
        if training >= 5 || !(1..=5).contains(&mood) || members.len() > 5 {
            return None;
        }
        let mut shining = [false; 5];
        for (member, flag) in members.iter().zip(&mut shining) {
            let ty = self.card_type(member.id)?;
            let inferred = match ty {
                6 => None,
                t if t == training as i32 => member.bond.map(|b| b >= 80),
                _ => Some(false),
            };
            if let (Some(a), Some(b)) = (member.shining, inferred)
                && a != b
            {
                return None;
            }
            *flag = member.shining.or(inferred)?;
        }
        let any_shines = shining.contains(&true);
        let mut train = 0.;
        let mut motivation = 0.;
        let mut friendship = 1.;
        for (&member, shines) in members.iter().zip(shining) {
            let card = self.uaf_cards.get(&member.id)?;
            let level = card.levels.get(usize::from(member.limit_break))?;
            let mut bonus = level.training;
            let mut mood_bonus = level.mood;
            let mut friend = 1. + 0.01 * level.friendship;
            let mut apply = |key, value: i32| match key {
                1 => friend *= 1. + 0.01 * value as f32,
                2 => mood_bonus += value as f32,
                8 => bonus += value as f32,
                _ => {}
            };
            let unique = card.unique_at(member.limit_break);
            let args = unique.map(|u| u.params);
            match unique.map_or(0, |u| u.kind) {
                // Stat, initial value, event, skill point or bond bonuses do not enter this factor.
                0 | 5 | 12 | 15 | 18..=20 | 22 => {}
                1..=3 if !self.uaf_training_needs_bond(member.id, member.limit_break, training, Some(shines))
                    || i32::from(member.bond?) < args?[1] => {}
                1 | 2 => {
                    let [_, _, first, a, second, b] = args?;
                    apply(first, a);
                    apply(second, b);
                    if member.id == 30137 {
                        apply(1, 10);
                        apply(2, 15);
                    }
                }
                3 => bonus += 20.,
                4 => {
                    let share = match ctx.turn {
                        ..=34 => 0.0,
                        35..=41 => 0.2,
                        42 | 43 => 0.25,
                        44..=59 => 0.7,
                        _ => 1.0,
                    };
                    bonus += share * args?[2] as f32;
                }
                6 | 7 if !shines => {}
                6 => {
                    let [_, times, _, value, ..] = args?;
                    apply(1, times * value);
                }
                7 => {
                    let [_, _, most, _, _, least] = args?;
                    let left = (f32::from(ctx.vital_after?) / f32::from(ctx.max_vital)).clamp(0.3, 1.0);
                    apply(1, (least as f32 + most as f32 * (1.0 - left) / 0.7) as i32);
                }
                8 => bonus += 5. + 3. * f32::from((ctx.max_vital.saturating_sub(100) / 4).min(5)),
                9 => bonus += f32::from(ctx.total_bond?) / args?[2] as f32,
                10 => bonus += args?[2] as f32 * members.len() as f32,
                11 => bonus += (args?[2] * i32::from(ctx.levels[training]?)) as f32,
                13 => {
                    if any_shines {
                        let [_, k, v, ..] = args?;
                        apply(k, v);
                    }
                }
                14 => {
                    let [_, _, low, high, ..] = args?;
                    bonus += low as f32 + (high - low) as f32 * f32::from(ctx.vital?.min(100)) / 100.;
                }
                16 => {
                    let [_, skills, key, value, most, _] = args?;
                    let turn = f32::from(ctx.turn.saturating_sub(1));
                    let learned = match skills {
                        1 => 1.0 + (turn / 6.0).trunc(),
                        2 => 0.7 + turn / 12.0,
                        3 => 0.4 + turn / 15.0,
                        _ => return None,
                    } as i32;
                    apply(key, value * learned.min(most));
                }
                17 => {
                    let [_, _, full, value, ..] = args?;
                    let total = ctx.levels.iter().try_fold(0, |sum, &lv| Some(sum + i32::from(lv?)))?;
                    bonus += (value * total) as f32 / full as f32;
                }
                21 => {
                    let [_, min_types, key, value, ..] = args?;
                    let mut seen = 0u8;
                    for &ty in &ctx.deck_types {
                        seen |= 1u8.checked_shl(u32::from(ty?))?;
                    }
                    if seen.count_ones() as i32 >= min_types {
                        apply(key, value);
                    }
                }
                _ => return None,
            }
            train += bonus.trunc();
            motivation += mood_bonus.trunc();
            if shines {
                friendship *= friend;
            }
        }
        let factor = (1. + 0.05 * members.len() as f32)
            * (1. + 0.01 * train)
            * (1. + 0.1 * (f32::from(mood) - 3.) * (1. + 0.01 * motivation))
            * friendship;
        Some((factor, any_shines))
    }
}
