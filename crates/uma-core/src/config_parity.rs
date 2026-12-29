//! Extended feature configuration schemas for multi-scenario parity, standalone tools, and ops.

mod ops;
mod skill_types;
pub use ops::{NotificationConfig, OpsConfig, PostRunPolicy, ScheduledBreakConfig, TerminalAction};
pub use skill_types::{SkillColor, SkillDistance, SkillTypeRow, SkillTypes};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};


#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatConditionGroup {
    pub label: String,
    pub targets: [u16; 5],
    pub priorities: [u8; 5],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainingRulesConfig {
    pub groups: Vec<StatConditionGroup>,
    /// Never had a page. Read and dropped.
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub scheduled_actions: (),
    pub deficit_penalty_x10: u16,
    pub overflow_discount_pct: u8,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub skill_pt_scale_pct: Option<u16>,
}

impl Default for TrainingRulesConfig {
    fn default() -> Self {
        Self {
            groups: vec![StatConditionGroup { label: "五维 600 · 追总评".into(), targets: [600; 5], priorities: [1; 5] }],
            scheduled_actions: (),
            deficit_penalty_x10: 60,
            overflow_discount_pct: 100,
            skill_pt_scale_pct: Some(100),
        }
    }
}

impl TrainingRulesConfig {
    /// The search refuses a target above 2000 and a penalty above 12.
    pub const MAX_TARGET: u16 = 2000;
    pub const MAX_DEFICIT_PENALTY_X10: u16 = 120;

    /// Older versions saved higher goals. They load as the highest the search accepts.
    pub fn lower_to_search_limits(&mut self) {
        for target in self.groups.iter_mut().flat_map(|g| &mut g.targets) {
            *target = (*target).min(Self::MAX_TARGET);
        }
        self.deficit_penalty_x10 = self.deficit_penalty_x10.min(Self::MAX_DEFICIT_PENALTY_X10);
    }

    pub fn sanitized(&self) -> Self {
        let mut rules = Self {
            groups: self.groups.iter().take(5).cloned().collect(),
            overflow_discount_pct: self.overflow_discount_pct.min(100),
            skill_pt_scale_pct: self.skill_pt_scale_pct.map(|v| v.clamp(20, 300)),
            ..self.clone()
        };
        rules.lower_to_search_limits();
        rules
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioExtrasConfig {
    /// Neither had a page. Read and dropped.
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub uaf_prefer_consultation_save: (),
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub uaf_heat_up_auto_trigger: (),
    /// Keep the on-disk key so existing configurations and profiles migrate on read.
    #[serde(default)]
    pub uaf_model: UafSearchProfile,
    /// Threads of the search program. None takes a quarter of the processor.
    #[serde(default)]
    pub uaf_search_threads: Option<u8>,
}

impl ScenarioExtrasConfig {
    pub fn uaf_search(&self) -> UafSearchSettings {
        let mut search = UafSearchSettings::from(self.uaf_model);
        if let Some(threads) = self.uaf_search_threads {
            search.threads = threads;
        }
        search
    }
}

/// What the search program is started with. Threads never change an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UafSearchSettings {
    pub profile: UafSearchProfile,
    pub threads: u8,
}

impl UafSearchSettings {
    pub const MAX_THREADS: u8 = 16;
}

impl From<UafSearchProfile> for UafSearchSettings {
    /// More than eight threads were no faster on 16 cores.
    fn from(profile: UafSearchProfile) -> Self {
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        Self { profile, threads: (processors / 4).clamp(2, 8) as u8 }
    }
}

/// Both profiles use the same network and search program. The names in the settings are older than it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UafSearchProfile {
    #[default]
    #[serde(rename = "shared_r83_search_fast", alias = "shared_r82_search_fast", alias = "classic",
            alias = "shared_r82", alias = "shared_r83")]
    Fast,
    #[serde(rename = "shared_r83_search", alias = "shared_r82_search")]
    Full,
}

impl UafSearchProfile {
    pub fn argument(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Full => "full",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlarmPhase {
    #[default]
    All,
    Years1To3,
    FinalsOnly,
    G1Only,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailyRaceKind {
    #[default]
    Money,
    Sp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerRegion {
    #[default]
    Cn,
    Tw,
    Jp,
}

impl ServerRegion {
    pub fn default_package(self) -> &'static str {
        match self {
            Self::Cn => "com.bilibili.umamusu",
            Self::Tw => "com.komoe.kmumamusumegp",
            Self::Jp => "jp.co.cygames.umamusume",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceBackend {
    #[default]
    MuMuIpc,
    AdbFallback,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StagedSkillBudget {
    pub min_turn: u16,
    pub max_turn: u16,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub max_spend_pt: Option<u32>,
    pub reserve_pt: u32,
    pub allowed_skill_tiers: Vec<Vec<u32>>,
    pub allow_fallback_skills: bool,
}

/// Numeric discriminants are the surface IDs used in the breeding skill priors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum RaceSurface {
    #[default]
    Turf = 1,
    Dirt = 2,
}

/// When a running career opens the skill list. The visit after the career always stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillBuyTiming {
    /// Once after each of the two inheritances.
    #[default]
    AfterInheritance,
    /// As `pre_race_min_sp` and `pre_race_spacing_turns` allow.
    BeforeRaces,
    /// On `mid_run_buy_turns`.
    ChosenTurns,
}

/// What a visit may buy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillBuyRule {
    /// The skills the player named, by priority. After the career the points
    /// that are left follow `leftover_rule`.
    #[default]
    ConfiguredOnly,
    BestValue,
}

/// How the points left after the named skills are spent once the career is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillLeftoverRule {
    /// In the order of `skill_types`.
    #[default]
    ByType,
    /// The best mix by factor value and price.
    BestValue,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillPrefConfig {
    /// These, down to `skill_order`, are left out of the file for the default, so an older
    /// build can still read it.
    #[serde(default, skip_serializing_if = "is_default")]
    pub buy_timing: SkillBuyTiming,
    #[serde(default, skip_serializing_if = "is_default")]
    pub buy_rule: SkillBuyRule,
    #[serde(default, skip_serializing_if = "is_default")]
    pub skill_types: SkillTypes,
    /// Only `ConfiguredOnly` leaves points over.
    #[serde(default, skip_serializing_if = "is_default")]
    pub leftover_rule: SkillLeftoverRule,
    /// Skills to buy only after the career.
    #[serde(default, skip_serializing_if = "is_default")]
    pub end_only_skill_ids: Vec<u32>,
    /// Skills in the order the player wants them. It counts among skills of the same rank.
    /// A skill that is not in it comes after those that are.
    #[serde(default, skip_serializing_if = "is_default")]
    pub skill_order: Vec<u32>,
    pub surface: RaceSurface,
    pub avoid_double_circle: bool,
    /// Never had an effect. In older files, read and dropped.
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub buy_inherited_unique: (),
    pub max_discount_only: bool,
    pub must_buy_skill_ids: Vec<u32>,
    pub banned_skill_ids: Vec<u32>,
    pub mid_run_buy_turns: Vec<u16>,
    pub min_pt_to_buy: u32,
    /// None disables extra skill visits before races.
    #[serde(deserialize_with = "crate::config::required_option")]
    pub pre_race_min_sp: Option<u32>,
    pub pre_race_spacing_turns: u16,
    pub staged_budgets: Vec<StagedSkillBudget>,
    pub skill_priorities: BTreeMap<u32, i8>,
    pub skip_unknown_skills: bool,
    pub skip_skill_evolution: bool,
}

impl Default for SkillPrefConfig {
    fn default() -> Self {
        Self {
            buy_timing: SkillBuyTiming::default(),
            buy_rule: SkillBuyRule::default(),
            skill_types: SkillTypes::default(),
            leftover_rule: SkillLeftoverRule::default(),
            end_only_skill_ids: Vec::new(),
            skill_order: Vec::new(),
            surface: RaceSurface::default(),
            avoid_double_circle: false,
            buy_inherited_unique: (),
            max_discount_only: false,
            must_buy_skill_ids: Vec::new(),
            banned_skill_ids: Vec::new(),
            mid_run_buy_turns: Vec::new(),
            min_pt_to_buy: 0,
            pre_race_min_sp: None,
            pre_race_spacing_turns: 6,
            staged_budgets: Vec::new(),
            skill_priorities: BTreeMap::new(),
            skip_unknown_skills: false,
            skip_skill_evolution: false,
        }
    }
}

impl SkillPrefConfig {
    /// 0 for a must-buy skill, then 1 to 3 for priority 3 to 1. None when the player
    /// did not ask for the skill, or only for the end of the career.
    pub fn wish_rank(&self, skill_id: u32) -> Option<usize> {
        if self.buy_rule == SkillBuyRule::BestValue || self.banned_skill_ids.contains(&skill_id) || self.end_only_skill_ids.contains(&skill_id) {
            return None;
        }
        if self.must_buy().contains(&skill_id) {
            return Some(0);
        }
        let level = self.skill_priorities.get(&skill_id).copied().filter(|&p| p > 0)?;
        Some(usize::from(4 - level.min(3).unsigned_abs()))
    }

    /// The software chooses under `BestValue`, so the list of the player asks for nothing.
    /// Bans always count.
    pub fn must_buy(&self) -> &[u32] {
        if self.buy_rule == SkillBuyRule::BestValue { &[] } else { &self.must_buy_skill_ids }
    }

    pub fn end_only(&self) -> &[u32] {
        if self.buy_rule == SkillBuyRule::BestValue { &[] } else { &self.end_only_skill_ids }
    }

    pub fn wished_skills(&self) -> impl Iterator<Item = u32> + '_ {
        self.must_buy_skill_ids.iter().chain(self.skill_priorities.keys()).copied()
            .filter(|&id| self.wish_rank(id).is_some())
    }

    /// Whether the player asked for the skill, now or for the end of the career.
    pub fn names(&self, skill_id: u32) -> bool {
        self.wish_rank(skill_id).is_some()
            || self.end_only().contains(&skill_id) && !self.banned_skill_ids.contains(&skill_id)
    }

    /// The place of a named skill in the order of the player, if it has one.
    pub fn place(&self, skill_id: u32) -> Option<usize> {
        self.skill_order.iter().position(|&id| id == skill_id).filter(|_| self.names(skill_id))
    }

    /// A stage that lists its skills names them as well.
    fn names_skills(&self, turn: u16) -> bool {
        self.wished_skills().next().is_some()
            || self.staged_budgets.iter().any(|s| (s.min_turn..=s.max_turn).contains(&turn)
                && s.allowed_skill_tiers.iter().any(|tier| !tier.is_empty()))
    }

    /// False when a visit during the career could not buy anything.
    pub fn can_buy_mid_career(&self, turn: u16) -> bool {
        self.buy_rule == SkillBuyRule::BestValue || self.names_skills(turn)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactorConditionGroup {
    pub min_blue_stars: u8,
    pub blue_stats: Vec<u8>,
    pub min_red_stars: u8,
    pub red_tags: Vec<String>,
    pub required_white_tags: Vec<String>,
    /// Stars a white factor needs to count for this group. 0 accepts any.
    #[serde(default)]
    pub min_white_stars: u8,
    /// How many of the named white factors must be there, 0 for all of them.
    /// Without names, how many white factors of any kind.
    #[serde(default)]
    pub min_white_count: u8,
    pub weight: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactorTargetConfig {
    /// Explicit ceiling for a visually confirmed TP-only reroll.
    #[serde(deserialize_with = "crate::config::required_option")]
    pub max_tp_per_reroll: Option<u32>,
    /// The page of a kept trainee shows no factors to mark it by. Read and dropped.
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub auto_star_mark_3star: (),
    pub stop_on_target_3star: bool,
    /// All zero scores every stat alike.
    pub blue_weights: [u32; 5],
    /// Empty scores every aptitude alike. Otherwise an unnamed one is worth nothing.
    pub red_weights: BTreeMap<String, u32>,
    #[serde(default = "default_green_weight")]
    pub green_weight: u32,
    /// White factors by their printed name.
    #[serde(default)]
    pub white_weights: BTreeMap<String, u32>,
    /// Display order within a score. The score alone decides which factors to keep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub white_order: Vec<String>,
    /// Every white factor without a weight of its own, whatever its stars.
    #[serde(default = "default_white_weight")]
    pub white_weight: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub star_percent: StarPercent,
    /// One multiplier for all colours, in files from before `star_percent`. Read and dropped.
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub star_points: (),
    pub groups: Vec<FactorConditionGroup>,
    /// The factor to fix at the end of a career, by its key in [`ORDERABLE_FACTORS`], best first.
    /// Used while 指定因子通行证 is active, never for jewels. Empty fixes none.
    #[serde(default, skip_serializing_if = "is_default")]
    pub order: Vec<String>,
}

/// The factors the game lets the player fix, with the names it prints.
pub const ORDERABLE_FACTORS: [(&str, &str); 15] = [
    ("speed", "速度"), ("stamina", "耐力"), ("power", "力量"), ("guts", "毅力"), ("wit", "智力"),
    ("turf", "草地"), ("dirt", "泥地"),
    ("sprint", "短距离"), ("mile", "英里"), ("medium", "中距离"), ("long", "长距离"),
    ("front", "领跑"), ("pace", "跟前"), ("late", "居中"), ("end", "后追"),
];

/// The part of its weight a factor scores with one, two and three stars.
/// A green factor uses the white numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StarPercent {
    pub blue: [u16; 3],
    pub red: [u16; 3],
    pub white: [u16; 3],
}

impl StarPercent {
    pub const MAX: u16 = 1000;
}

impl Default for StarPercent {
    fn default() -> Self {
        Self { blue: [20, 30, 100], red: [20, 30, 100], white: [50, 80, 100] }
    }
}

fn default_green_weight() -> u32 {
    10
}

fn default_white_weight() -> u32 {
    10
}

impl Default for FactorTargetConfig {
    fn default() -> Self {
        Self {
            max_tp_per_reroll: None,
            auto_star_mark_3star: (),
            stop_on_target_3star: false,
            blue_weights: [0; 5],
            red_weights: BTreeMap::new(),
            green_weight: default_green_weight(),
            white_weights: BTreeMap::new(),
            white_order: Vec::new(),
            white_weight: default_white_weight(),
            star_percent: StarPercent::default(),
            star_points: (),
            groups: Vec::new(),
            order: Vec::new(),
        }
    }
}
