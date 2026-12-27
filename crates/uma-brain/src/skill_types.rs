//! What kind of skill a skill is, and the place of its kind in the player's order.
use crate::GameCatalog;
use serde::Serialize;
use uma_core::{RaceSurface, RunningStyle, SkillColor, SkillDistance, SkillPrefConfig, SkillTypes};

#[derive(Debug)]
pub struct SkillKind {
    /// None for a harmful skill and for the few icons that have none of the colors.
    pub color: Option<SkillColor>,
    pub effect: SkillEffect,
    /// The number of its picture in the game.
    pub icon: u32,
    /// Running styles it is limited to, empty without a limit. A runaway is `Front`.
    pub styles: Vec<RunningStyle>,
    /// Distances it is limited to, empty without a limit.
    pub distances: Vec<SkillDistance>,
    /// Grounds it is limited to, empty without a limit.
    pub surfaces: Vec<RaceSurface>,
}

/// How the limits of a skill go with what the player set. The better one is greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkillFit {
    /// It is limited to something else.
    No,
    /// It works for some of what the player set. Nothing set stands for all of them.
    Partly,
    /// It works for everything the player set, or has no limit.
    Yes,
}

/// The icon tells the color: `10021` is green, `20022` gold and blue. Its last digit is
/// 1 for a white and 2 for a gold skill, others are never for sale or harmful.
pub(crate) fn icon_color(icon: u32) -> Option<SkillColor> {
    use SkillColor::*;
    let gold = match icon % 10 {
        1 => false,
        2 => true,
        _ => return None,
    };
    let (white, golden) = match icon / 10 {
        1000..=1999 => (Green, Green),
        2002 | 2003 | 2011 => (Blue, GoldBlue),
        2000..=2999 => (Yellow, GoldYellow),
        3000..=3999 => (Red, GoldRed),
        _ => return None,
    };
    Some(if gold { golden } else { white })
}

/// What a skill mainly does, for its picture on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillEffect {
    StatSpeed,
    StatStamina,
    StatPower,
    StatGuts,
    StatWit,
    /// Several stats at once.
    Stats,
    Speed,
    Recovery,
    Acceleration,
    Lane,
    Start,
    Vision,
    /// The others hit opponents.
    Slow,
    NoAcceleration,
    Restless,
    Drain,
    Blind,
    /// Several effects of equal weight.
    Special,
}

/// The icon without its last digit tells the effect. Checked against the effects of every
/// skill that is sold.
pub(crate) fn icon_effect(icon: u32) -> SkillEffect {
    use SkillEffect::*;
    match icon / 10 {
        1001 => StatSpeed,
        1002 => StatStamina,
        1003 => StatPower,
        1004 => StatGuts,
        1005 => StatWit,
        1006 | 2018 => Stats,
        2001 | 2010 | 2016 | 2019 | 2021 | 2022 | 2023 => Speed,
        2002 | 2011 => Recovery,
        2004 | 2012 | 2017 | 2020 => Acceleration,
        2005 => Lane,
        2006 => Start,
        2009 | 2013 => Vision,
        3001 => Slow,
        3002 => NoAcceleration,
        3004 => Restless,
        3005 => Drain,
        3007 => Blind,
        _ => Special,
    }
}

impl SkillKind {
    /// Running style and distance only.
    fn fit(&self, types: &SkillTypes) -> SkillFit {
        let as_limit = |s: &RunningStyle| if *s == RunningStyle::Runaway { RunningStyle::Front } else { *s };
        agree(&self.styles, &types.styles.iter().map(as_limit).collect::<Vec<_>>())
            .min(agree(&self.distances, &types.distances))
    }
}

fn agree<T: PartialEq>(limits: &[T], set: &[T]) -> SkillFit {
    let covered = set.iter().filter(|value| limits.contains(value)).count();
    if limits.is_empty() || covered > 0 && covered == set.len() {
        SkillFit::Yes
    } else if set.is_empty() || covered > 0 {
        SkillFit::Partly
    } else {
        SkillFit::No
    }
}

/// A skill the shop can offer, for choosing skills on the page.
#[derive(Debug, Serialize)]
pub struct ShopSkill<'a> {
    pub id: u32,
    pub name: &'a str,
    pub color: SkillColor,
    pub effect: SkillEffect,
    pub icon: u32,
    pub styles: &'a [RunningStyle],
    pub distances: &'a [SkillDistance],
}

impl GameCatalog {
    /// Every white and gold skill that is sold and helps, in the order of the game.
    pub fn shop_skills(&self) -> Vec<ShopSkill<'_>> {
        let mut sold: Vec<_> = self.skills.values()
            .filter(|s| matches!(s.rarity, 1 | 2) && s.cost > 0 && s.rate > 0)
            .filter_map(|s| Some((s, self.skill_kind(s.id)?)))
            .filter_map(|(s, kind)| Some((s.display_order, ShopSkill {
                id: s.id, name: &s.name, color: kind.color?, effect: kind.effect, icon: kind.icon, styles: &kind.styles, distances: &kind.distances,
            })))
            .collect();
        sold.sort_by_key(|(order, skill)| (*order, skill.id));
        sold.into_iter().map(|(_, skill)| skill).collect()
    }

    pub fn skill_kind(&self, id: u32) -> Option<&SkillKind> {
        self.ext.skill_kinds.get(&id)
    }

    /// How a skill goes with the running styles, distances and ground of the settings.
    /// None for a skill without data.
    pub fn skill_fit(&self, prefs: &SkillPrefConfig, id: u32) -> Option<SkillFit> {
        let kind = self.skill_kind(id)?;
        Some(kind.fit(&prefs.skill_types).min(agree(&kind.surfaces, &[prefs.surface])))
    }

    /// The place of a ticked kind in the order, then one place for everything else that
    /// fits the running styles and distances. None for a skill that does not fit.
    pub(crate) fn type_tier(&self, types: &SkillTypes, id: u32) -> Option<usize> {
        let kind = self.skill_kind(id).filter(|kind| kind.fit(types) > SkillFit::No)?;
        let ticked = types.order.iter().position(|row| {
            Some(row.color) == kind.color
                && match (kind.styles.is_empty(), kind.distances.is_empty()) {
                    (true, true) => row.general,
                    (false, true) => row.style,
                    (true, false) => row.distance,
                    (false, false) => row.style && row.distance,
                }
        });
        Some(ticked.unwrap_or(SkillColor::COUNT))
    }
}
