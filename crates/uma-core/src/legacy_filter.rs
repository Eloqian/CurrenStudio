//! Typed configuration schema for the game's native legacy display-settings filter popup.

use serde::{Deserialize, Serialize};

/// 16 favorite/collection tags in the game's 3-column x 6-row "收藏" grid (`0..16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyFavoriteMark {
    Unset,
    Carrot,
    Rice,
    Juice,
    Chocolate,
    Cake,
    Diamond,
    Spade,
    Heart,
    Club,
    ShoePink,
    ShoeGreen,
    ShoeYellow,
    ShoeBlue,
    ShoeRed,
    Handshake,
}

impl LegacyFavoriteMark {
    pub const ALL: [Self; 16] = [
        Self::Unset,
        Self::Carrot,
        Self::Rice,
        Self::Juice,
        Self::Chocolate,
        Self::Cake,
        Self::Diamond,
        Self::Spade,
        Self::Heart,
        Self::Club,
        Self::ShoePink,
        Self::ShoeGreen,
        Self::ShoeYellow,
        Self::ShoeBlue,
        Self::ShoeRed,
        Self::Handshake,
    ];

    /// Zero-based cell index in the game's 3-column collection grid.
    pub const fn grid_index(self) -> usize {
        match self {
            Self::Unset => 0,
            Self::Carrot => 1,
            Self::Rice => 2,
            Self::Juice => 3,
            Self::Chocolate => 4,
            Self::Cake => 5,
            Self::Diamond => 6,
            Self::Spade => 7,
            Self::Heart => 8,
            Self::Club => 9,
            Self::ShoePink => 10,
            Self::ShoeGreen => 11,
            Self::ShoeYellow => 12,
            Self::ShoeBlue => 13,
            Self::ShoeRed => 14,
            Self::Handshake => 15,
        }
    }
}

/// Star threshold radio option in each factor section (`不限★数` / `至少★★` / `仅限★★★`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyStarFloor {
    #[default]
    Any,
    AtLeast2,
    Only3,
}

/// Five basic stat boxes under `基础能力因子`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyBlueStat {
    Speed,
    Stamina,
    Power,
    Guts,
    Wit,
}

impl LegacyBlueStat {
    pub const ALL: [Self; 5] = [
        Self::Speed,
        Self::Stamina,
        Self::Power,
        Self::Guts,
        Self::Wit,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Speed => 0,
            Self::Stamina => 1,
            Self::Power => 2,
            Self::Guts => 3,
            Self::Wit => 4,
        }
    }
}

/// Ten aptitude boxes under `适应性因子` (2 surfaces + 4 distances + 4 running styles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyRedAptitude {
    Turf,
    Dirt,
    Sprint,
    Mile,
    Medium,
    Long,
    Front,
    Pace,
    Late,
    End,
}

impl LegacyRedAptitude {
    pub const ALL: [Self; 10] = [
        Self::Turf,
        Self::Dirt,
        Self::Sprint,
        Self::Mile,
        Self::Medium,
        Self::Long,
        Self::Front,
        Self::Pace,
        Self::Late,
        Self::End,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Turf => 0,
            Self::Dirt => 1,
            Self::Sprint => 2,
            Self::Mile => 3,
            Self::Medium => 4,
            Self::Long => 5,
            Self::Front => 6,
            Self::Pace => 7,
            Self::Late => 8,
            Self::End => 9,
        }
    }
}

/// Criteria matching the in-game `显示设置 → 筛选` popup for one legacy roster tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyNativeFilterConfig {
    pub reset_before_apply: bool,
    pub blue_stats: Vec<LegacyBlueStat>,
    pub blue_min_stars: LegacyStarFloor,
    pub blue_include_ancestors: bool,
    pub red_aptitudes: Vec<LegacyRedAptitude>,
    pub red_min_stars: LegacyStarFloor,
    pub red_include_ancestors: bool,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub unique_trainee_id: Option<u32>,
    pub unique_min_stars: LegacyStarFloor,
    pub unique_include_ancestors: bool,
    pub favorite_marks: Vec<LegacyFavoriteMark>,
}

impl Default for LegacyNativeFilterConfig {
    fn default() -> Self {
        Self {
            reset_before_apply: true,
            blue_stats: Vec::new(),
            blue_min_stars: LegacyStarFloor::Any,
            blue_include_ancestors: false,
            red_aptitudes: Vec::new(),
            red_min_stars: LegacyStarFloor::Any,
            red_include_ancestors: false,
            unique_trainee_id: None,
            unique_min_stars: LegacyStarFloor::Any,
            unique_include_ancestors: false,
            favorite_marks: Vec::new(),
        }
    }
}

impl LegacyNativeFilterConfig {
    /// Returns true if any filter rule is configured beyond resetting/leaving defaults.
    pub fn is_active(&self) -> bool {
        !self.blue_stats.is_empty()
            || self.blue_min_stars != LegacyStarFloor::Any
            || self.blue_include_ancestors
            || !self.red_aptitudes.is_empty()
            || self.red_min_stars != LegacyStarFloor::Any
            || self.red_include_ancestors
            || self.unique_trainee_id.is_some()
            || self.unique_min_stars != LegacyStarFloor::Any
            || self.unique_include_ancestors
            || !self.favorite_marks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PrepConfig;

    #[test]
    fn grid_indices_are_dense_and_default_filters_reset() {
        for (idx, mark) in LegacyFavoriteMark::ALL.iter().enumerate() {
            assert_eq!(mark.grid_index(), idx);
        }
        let prep = PrepConfig::default();
        assert!(!prep.legacy_self_filter.is_active());
        assert!(prep.legacy_self_filter.reset_before_apply);
        assert!(prep.legacy_friend_filter.reset_before_apply);

        let custom = LegacyNativeFilterConfig {
            favorite_marks: vec![LegacyFavoriteMark::Cake, LegacyFavoriteMark::Heart],
            blue_stats: vec![LegacyBlueStat::Power],
            blue_min_stars: LegacyStarFloor::Only3,
            ..Default::default()
        };
        assert!(custom.is_active());
        let json = serde_json::to_string(&custom).unwrap();
        let back: LegacyNativeFilterConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, custom);
    }
}
