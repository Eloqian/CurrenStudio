use super::*;
use serde::{Deserialize, Serialize};
use uma_brain::FactorPoints;

/// One roll as it was scored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactorChoiceRoll {
    /// Position on the page, from 0 on the left.
    pub index: u32,
    /// Printed title such as 新因子1 or 原因子. The page of a single roll has none.
    pub title: Option<String>,
    pub total: f64,
    /// A condition group accepts this roll, or none is set.
    pub qualified: bool,
    /// Weight of that group, part of the total.
    pub group_points: u32,
    pub factors: Vec<FactorPoints>,
}

/// The rolls that were compared last. While rerolls go on it holds the newest one alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactorChoice {
    pub chosen: u32,
    pub rolls: Vec<FactorChoiceRoll>,
}

/// One roll as it was read, for the message about the career.
#[derive(Clone, Debug)]
pub struct RolledFactors {
    pub score: Option<f64>,
    pub factors: uma_vision::ObservedFactorScreen,
}

impl FactorChoiceRoll {
    fn line(&self) -> String {
        let factors: Vec<_> = self.factors.iter().map(|f| format!("{}*{}={}", f.name, f.stars, f.points)).collect();
        format!("total={} group={} {}", self.total, self.group_points, factors.join(" "))
    }
}

impl VisionFactorCarouselController {
    /// Keeps the comparison for the interface and logs it once.
    pub(super) fn note_choice(&mut self, ranked: &[ScoredRoll]) {
        let mut rolls: Vec<_> = ranked.iter().map(|roll| FactorChoiceRoll {
            index: roll.lottery_id,
            title: u8::try_from(roll.lottery_id).ok()
                .and_then(|i| self.observed.get(&i))
                .and_then(|card| card.carousel_title.clone()),
            total: roll.score,
            qualified: roll.qualified,
            group_points: roll.group_points,
            factors: roll.factors.clone(),
        }).collect();
        rolls.sort_by_key(|roll| roll.index);
        let choice = FactorChoice { chosen: ranked[0].lottery_id, rolls };
        if self.choice.as_ref() == Some(&choice) {
            return;
        }
        for roll in &choice.rolls {
            tracing::info!(
                roll = roll.index, title = roll.title.as_deref().unwrap_or(""), chosen = roll.index == choice.chosen,
                qualified = roll.qualified, points = %roll.line(), "scored factor roll"
            );
        }
        self.choice = Some(choice);
        self.unpublished = true;
    }

    /// Every roll of the career, the accepted one first and the others by their score.
    pub(crate) fn accepted_rolls(&self) -> Vec<RolledFactors> {
        let Some(accepted) = self.accepted_index() else { return Vec::new() };
        let mut rolls: Vec<_> = self.observed.iter().map(|(&index, factors)| {
            let scored = self.choice.iter().flat_map(|c| &c.rolls).find(|r| r.index == u32::from(index));
            (index != accepted, RolledFactors { score: scored.map(|r| r.total), factors: factors.clone() })
        }).collect();
        rolls.sort_by(|(a, x), (b, y)| a.cmp(b).then(y.score.unwrap_or(0.0).total_cmp(&x.score.unwrap_or(0.0))));
        rolls.into_iter().map(|(_, roll)| roll).collect()
    }

    pub(crate) fn take_choice(&mut self) -> Option<FactorChoice> {
        std::mem::take(&mut self.unpublished).then(|| self.choice.clone()).flatten()
    }
}
