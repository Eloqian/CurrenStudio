//! Score and rank the inheritance rolls observed in a UAF career.

use crate::factor_key;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;
use uma_core::{FactorConditionGroup, FactorTargetConfig};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactorKind {
    Blue,
    Red,
    Green,
    White,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Factor {
    kind: FactorKind,
    group: u32,
    stars: u8,
}

impl Factor {
    fn decode(id: u32) -> Result<Self, FactorError> {
        let group = id / 100;
        let stars = (id % 100) as u8;
        if group == 0 || !(1..=3).contains(&stars) {
            return Err(FactorError::InvalidId(id));
        }
        let kind = match group {
            1..=5 => FactorKind::Blue,
            11..=12 | 21..=24 | 31..=34 => FactorKind::Red,
            100_000.. => FactorKind::Green,
            _ => FactorKind::White,
        };
        Ok(Self { kind, group, stars })
    }
}

// While no stat or aptitude has a weight of its own.
const BLUE_WEIGHT: u32 = 100;
const RED_WEIGHT: u32 = 50;

fn in_points(hundredths: u64) -> f64 {
    hundredths as f64 / 100.0
}

/// What one factor added to the score of its roll.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactorPoints {
    pub kind: FactorKind,
    /// Stat or aptitude code of a blue or red factor, printed name of a white one.
    pub name: String,
    pub stars: u8,
    pub points: f64,
}

#[derive(Default)]
pub struct FactorPolicy {
    pub targets: FactorTargetConfig,
    pub factor_tags: BTreeMap<u32, String>,
}

#[derive(Debug)]
pub struct FactorRoll {
    pub lottery_id: u32,
    pub factor_ids: Vec<u32>,
}

#[derive(Debug, PartialEq)]
pub struct ScoredRoll {
    pub lottery_id: u32,
    pub qualified: bool,
    pub target_three_star: bool,
    pub score: f64,
    pub category_scores: [f64; 4],
    pub factors: Vec<FactorPoints>,
    /// Weight of the best matching condition group, part of the score.
    pub group_points: u32,
}

#[derive(Debug, PartialEq, Error)]
pub enum FactorError {
    #[error("invalid factor ID {0}")]
    InvalidId(u32),
    #[error("factor group {0} occurs twice in one roll")]
    DuplicateGroup(u32),
    #[error("expected a nonempty roll for each distinct lottery ID")]
    InvalidRoll,
}

impl FactorPolicy {
    fn code(group: u32) -> &'static str {
        match group {
            1 => "speed",
            2 => "stamina",
            3 => "power",
            4 => "guts",
            5 => "wit",
            11 => "turf",
            12 => "dirt",
            21 => "front",
            22 => "pace",
            23 => "late",
            24 => "end",
            31 => "sprint",
            32 => "mile",
            33 => "medium",
            34 => "long",
            30001 => "ura",
            100_000.. => "unique",
            _ => "",
        }
    }

    fn matches_tag(&self, factor: &Factor, tag: &str) -> bool {
        let tag = tag.trim();
        let code = Self::code(factor.group);
        (!code.is_empty() && tag.eq_ignore_ascii_case(code))
            || tag.parse() == Ok(factor.group)
            || self.factor_tags.get(&factor.group).is_some_and(|label| factor_key(label) == factor_key(tag))
    }

    fn named_weight(&self, factor: &Factor, weights: &BTreeMap<String, u32>) -> Option<u32> {
        weights.iter().filter(|(tag, _)| self.matches_tag(factor, tag)).map(|(_, w)| *w).max()
    }

    /// The weight and the part of it that one, two and three stars score.
    fn weight(&self, factor: &Factor) -> (u32, [u16; 3]) {
        let cfg = &self.targets;
        let percent = &cfg.star_percent;
        match factor.kind {
            FactorKind::Blue if cfg.blue_weights == [0; 5] => (BLUE_WEIGHT, percent.blue),
            FactorKind::Blue => (cfg.blue_weights[(factor.group - 1) as usize], percent.blue),
            FactorKind::Red if cfg.red_weights.is_empty() => (RED_WEIGHT, percent.red),
            FactorKind::Red => (self.named_weight(factor, &cfg.red_weights).unwrap_or(0), percent.red),
            FactorKind::Green => (cfg.green_weight, percent.green),
            FactorKind::White => self.named_weight(factor, &cfg.white_weights)
                .map_or((cfg.white_weight, [100; 3]), |weight| (weight, percent.white)),
        }
    }

    /// Points in hundredths, so that rolls worth the same compare as equal.
    fn hundredths(&self, factor: &Factor) -> u64 {
        let (weight, by_stars) = self.weight(factor);
        u64::from(weight) * u64::from(by_stars[usize::from(factor.stars - 1)])
    }

    /// Whether the group has the white factors it asks for.
    fn matches_whites(&self, group: &FactorConditionGroup, factors: &[Factor]) -> bool {
        let whites = || {
            factors.iter().filter(|f| f.kind == FactorKind::White && f.stars >= group.min_white_stars)
        };
        let names = &group.required_white_tags;
        let wanted = usize::from(group.min_white_count);
        if names.is_empty() {
            return whites().count() >= wanted.max(usize::from(group.min_white_stars > 0));
        }
        let found = names.iter().filter(|name| whites().any(|f| self.matches_tag(f, name)));
        found.count() >= if wanted == 0 { names.len() } else { wanted.min(names.len()) }
    }

    fn matches_group(&self, group: &FactorConditionGroup, factors: &[Factor]) -> Option<bool> {
        let blue = |f: &&Factor| {
            f.kind == FactorKind::Blue
                && f.stars >= group.min_blue_stars
                && (group.blue_stats.is_empty()
                    || group.blue_stats.contains(&((f.group - 1) as u8)))
        };
        let red = |f: &&Factor| {
            f.kind == FactorKind::Red
                && f.stars >= group.min_red_stars
                && (group.red_tags.is_empty()
                    || group.red_tags.iter().any(|tag| self.matches_tag(f, tag)))
        };
        let need_blue = group.min_blue_stars > 0 || !group.blue_stats.is_empty();
        let need_red = group.min_red_stars > 0 || !group.red_tags.is_empty();
        let best_blue = factors.iter().filter(blue).map(|f| f.stars).max();
        let best_red = factors.iter().filter(red).map(|f| f.stars).max();
        if (need_blue && best_blue.is_none())
            || (need_red && best_red.is_none())
            || !self.matches_whites(group, factors)
        {
            return None;
        }
        Some(
            (best_blue == Some(3) && (need_blue || !need_red))
                || (best_red == Some(3) && (need_red || !need_blue)),
        )
    }

    /// The target while no condition group names one: the stat or aptitude with the highest
    /// weight of its colour. A colour without weights has none once the other colour has some.
    fn is_top_of_its_colour(&self, factor: &Factor) -> bool {
        let cfg = &self.targets;
        let top = match factor.kind {
            FactorKind::Blue => cfg.blue_weights.iter().max(),
            FactorKind::Red => cfg.red_weights.values().max(),
            FactorKind::Green | FactorKind::White => return false,
        };
        match top {
            Some(&top) if top > 0 => self.weight(factor).0 == top,
            _ => cfg.blue_weights == [0; 5] && cfg.red_weights.is_empty(),
        }
    }

    fn score(&self, roll: &FactorRoll) -> Result<ScoredRoll, FactorError> {
        if roll.factor_ids.is_empty() {
            return Err(FactorError::InvalidRoll);
        }
        let mut factors = Vec::with_capacity(roll.factor_ids.len());
        let mut seen = BTreeSet::new();
        let mut totals = [0; 4];
        let mut scored = Vec::with_capacity(roll.factor_ids.len());
        for id in &roll.factor_ids {
            let factor = Factor::decode(*id)?;
            factors.push(factor);
            if !seen.insert(factor.group) {
                return Err(FactorError::DuplicateGroup(factor.group));
            }
            let points = self.hundredths(&factor);
            totals[factor.kind as usize] += points;
            scored.push(FactorPoints {
                kind: factor.kind,
                name: self.factor_tags.get(&factor.group).cloned()
                    .unwrap_or_else(|| Self::code(factor.group).to_owned()),
                stars: factor.stars,
                points: in_points(points),
            });
        }
        let mut matched_weight = None;
        let mut target_three = false;
        for group in self.targets.groups.iter().take(5) {
            if let Some(three) = self.matches_group(group, &factors) {
                matched_weight = Some(matched_weight.unwrap_or(0).max(group.weight));
                target_three |= three;
            }
        }
        if self.targets.groups.is_empty() {
            target_three = factors.iter().any(|f| f.stars == 3 && self.is_top_of_its_colour(f));
        }
        let qualified = self.targets.groups.is_empty() || matched_weight.is_some();
        let group_points = matched_weight.unwrap_or(0);
        let score = in_points(totals.iter().sum::<u64>() + u64::from(group_points) * 100);
        Ok(ScoredRoll {
            lottery_id: roll.lottery_id,
            score,
            category_scores: totals.map(in_points),
            factors: scored,
            group_points,
            qualified,
            target_three_star: qualified && target_three,
        })
    }
}

pub fn score_roll(roll: &FactorRoll, policy: &FactorPolicy) -> Result<ScoredRoll, FactorError> {
    policy.score(roll)
}

/// Rolls equal in goal, total, blue and red points keep their order, so the leftmost one
/// on the page wins. That is the newest roll.
pub fn compare_rolls(
    rolls: &[FactorRoll],
    policy: &FactorPolicy,
) -> Result<Vec<ScoredRoll>, FactorError> {
    let mut ids = BTreeSet::new();
    if rolls.is_empty() || rolls.iter().any(|r| !ids.insert(r.lottery_id)) {
        return Err(FactorError::InvalidRoll);
    }
    let mut scored = rolls
        .iter()
        .map(|r| score_roll(r, policy))
        .collect::<Result<Vec<_>, _>>()?;
    scored.sort_by(|a, b| {
        b.qualified
            .cmp(&a.qualified)
            .then_with(|| {
                (policy.targets.stop_on_target_3star && b.target_three_star)
                    .cmp(&(policy.targets.stop_on_target_3star && a.target_three_star))
            })
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| b.category_scores[0].total_cmp(&a.category_scores[0]))
            .then_with(|| b.category_scores[1].total_cmp(&a.category_scores[1]))
    });
    Ok(scored)
}
