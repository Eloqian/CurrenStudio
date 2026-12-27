//! What the points left after the wished skills go to: kinds of skills, by color.

use serde::{Deserialize, Serialize};

use crate::RunningStyle;

/// The color of a skill's icon, with the gold version of a color on its own. Green is
/// one color in either version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillColor {
    GoldBlue,
    Blue,
    Green,
    GoldYellow,
    GoldRed,
    Yellow,
    Red,
}

impl SkillColor {
    pub const COUNT: usize = 7;
}

/// Race distances by their class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillDistance {
    Sprint,
    Mile,
    Medium,
    Long,
}

/// Which skills of a color to buy: without a limit, limited to a running style, limited
/// to a distance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillTypeRow {
    pub color: SkillColor,
    pub general: bool,
    pub style: bool,
    pub distance: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillTypes {
    /// Every color once, the first one is bought first.
    pub order: Vec<SkillTypeRow>,
    /// Running styles whose skills fit. Empty for all of them.
    pub styles: Vec<RunningStyle>,
    /// Distances whose skills fit. Empty for all of them.
    pub distances: Vec<SkillDistance>,
}

impl Default for SkillTypes {
    fn default() -> Self {
        let row = |color, general, style, distance| SkillTypeRow { color, general, style, distance };
        Self {
            order: vec![
                row(SkillColor::GoldBlue, true, true, true),
                row(SkillColor::Blue, true, true, false),
                row(SkillColor::Green, false, true, false),
                row(SkillColor::GoldYellow, true, true, true),
                row(SkillColor::GoldRed, false, false, false),
                row(SkillColor::Yellow, true, true, true),
                row(SkillColor::Red, false, false, false),
            ],
            styles: Vec::new(),
            distances: Vec::new(),
        }
    }
}

impl SkillTypes {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let repeated = |i: usize| self.order[..i].iter().any(|row| row.color == self.order[i].color);
        if self.order.len() != SkillColor::COUNT || (0..self.order.len()).any(repeated) {
            return Err("skill_prefs.skill_types.order must hold every color exactly once".into());
        }
        if self.styles.contains(&RunningStyle::Auto) {
            return Err("skill_prefs.skill_types.styles must be front, pace, late, end or runaway".into());
        }
        Ok(())
    }
}
