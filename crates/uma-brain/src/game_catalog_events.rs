use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum BuffTier {
    #[default]
    None,
    Cutler,
    Charm,
    PracticeGood,
    Good,
    Bad,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEvent {
    pub id: u32,
    pub name: String,
    #[serde(rename = "trigger")]
    pub trigger_name: String,
    /// Outer positions are choice indices. Each inner list describes possible outcomes.
    pub choices: Vec<Vec<CatalogEventChoice>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CatalogEventOutcome {
    pub energy_delta: i32,
    pub mood_delta: i32,
    pub skill_pt: i32,
    pub stats_sum: i64,
    pub has_skill_hint: bool,
    pub has_good_buff: bool,
    pub has_bad_buff: bool,
    #[serde(default)]
    pub stats: [i32; 5],
    #[serde(default)]
    pub hint_lv: i32,
    #[serde(default)]
    pub bond_delta: i32,
    #[serde(default)]
    pub skill_names: Vec<String>,
    /// CN names of the skills the trainee knows from then on, without a purchase.
    #[serde(default)]
    pub learned_skills: Vec<String>,
    #[serde(default)]
    pub buff_tier: BuffTier,
    /// The conditions gained, by their number in the client.
    #[serde(default)]
    pub conditions: Vec<u8>,
    /// The other effects are certain, the conditions only possible.
    #[serde(default)]
    pub conditions_by_chance: bool,
    #[serde(default)]
    pub ends_chain: bool,
    #[serde(default)]
    pub cures_illness: bool,
    #[serde(default)]
    pub unique_lv_up: bool,
    #[serde(default)]
    pub max_energy_delta: i32,
    /// Levels of all fifteen sports of U.A.F.
    #[serde(default)]
    pub sport_level_delta: i32,
    /// The character can come along on outings from now on.
    #[serde(default)]
    pub opens_outings: bool,
    /// For the player: what the numbers cannot say, such as a random stat. It is not scored.
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEventChoice {
    pub option: String,
    #[serde(default)]
    pub energy_delta: i32,
    #[serde(default)]
    pub mood_delta: i32,
    #[serde(default)]
    pub skill_pt: i32,
    #[serde(default)]
    pub stats_sum: i64,
    #[serde(default)]
    pub has_skill_hint: bool,
    #[serde(default)]
    pub has_unparsed_effects: bool,
    #[serde(default)]
    pub has_good_buff: bool,
    #[serde(default)]
    pub has_bad_buff: bool,
    #[serde(default)]
    pub stats: [i32; 5],
    #[serde(default)]
    pub hint_lv: i32,
    #[serde(default)]
    pub bond_delta: i32,
    #[serde(default)]
    pub skill_names: Vec<String>,
    /// CN names of the skills the trainee knows from then on, without a purchase.
    #[serde(default)]
    pub learned_skills: Vec<String>,
    #[serde(default)]
    pub buff_tier: BuffTier,
    /// The conditions gained, by their number in the client.
    #[serde(default)]
    pub conditions: Vec<u8>,
    /// The other effects are certain, the conditions only possible.
    #[serde(default)]
    pub conditions_by_chance: bool,
    #[serde(default)]
    pub ends_chain: bool,
    #[serde(default)]
    pub cures_illness: bool,
    #[serde(default)]
    pub unique_lv_up: bool,
    #[serde(default)]
    pub max_energy_delta: i32,
    /// Levels of all fifteen sports of U.A.F.
    #[serde(default)]
    pub sport_level_delta: i32,
    /// The character can come along on outings from now on.
    #[serde(default)]
    pub opens_outings: bool,
    /// For the player: what the numbers cannot say, such as a random stat. It is not scored.
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub failure: Option<Box<CatalogEventOutcome>>,
}

impl CatalogEventChoice {
    pub fn success_outcome(&self) -> CatalogEventOutcome {
        CatalogEventOutcome {
            energy_delta: self.energy_delta,
            mood_delta: self.mood_delta,
            skill_pt: self.skill_pt,
            stats_sum: self.stats_sum,
            has_skill_hint: self.has_skill_hint,
            has_good_buff: self.has_good_buff,
            has_bad_buff: self.has_bad_buff,
            stats: self.stats,
            hint_lv: self.hint_lv,
            bond_delta: self.bond_delta,
            skill_names: self.skill_names.clone(),
            learned_skills: self.learned_skills.clone(),
            buff_tier: self.buff_tier,
            conditions: self.conditions.clone(),
            conditions_by_chance: self.conditions_by_chance,
            ends_chain: self.ends_chain,
            cures_illness: self.cures_illness,
            unique_lv_up: self.unique_lv_up,
            max_energy_delta: self.max_energy_delta,
            sport_level_delta: self.sport_level_delta,
            opens_outings: self.opens_outings,
            notes: self.notes.clone(),
        }
    }
}
