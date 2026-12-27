//! One turn as its pages show it, and the actions it offers.

/// Observed rewards for one training tile. An unread tile stays absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleTraining {
    pub gains: [u16; 5],
    pub skill_points: u16,
    pub low_bonds: u8,
    pub hints: u8,
    pub rainbows: u8,
    pub failure_rate: Option<u8>,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct RuleTurnInput {
    pub fresh: bool,
    /// One-based career turn.
    pub turn: Option<u16>,
    pub restriction: Option<TrainingRestriction>,
    pub stats: [Option<u16>; 5],
    pub vitality: Option<u8>,
    pub mood: Option<u8>,
    pub illness: Option<bool>,
    pub remaining_turns: Option<u16>,
    pub mandatory_race: Option<bool>,
    pub trainings: [Option<RuleTraining>; 5],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainingRestriction {
    Unrestricted,
    Only(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleAction {
    Training(u8),
    Rest,
    Outing,
    Infirmary,
    Race,
    Wait,
}
