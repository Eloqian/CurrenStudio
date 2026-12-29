//! U.A.F. `uaf_nn_v2.1` (`1,634 -> 56`) turn input types and 53-action legality mask.

#[path = "uaf_input_encode.rs"]
mod encode;
pub use encode::encode_uaf_nn_v2;

use uma_core::{
    UafAction, UafConsultationKind, UafSportColor, UafTurnState, uaf_is_summer_camp,
};

use crate::rule_eval::{RuleTurnInput, TrainingRestriction};

/// One network for every goal. It was trained with all levels read each turn
/// and leaves races to the calendar.
pub const UAF_NN_V2_CONTRACT_VERSION: &str = "uaf_dual_v2";
pub const UAF_NN_V2_SCHEMA_VERSION: &str = "uaf_nn_v2.1";
pub const UAF_NN_V2_GLOBAL_V1_DIM: usize = 587;
pub const UAF_NN_V2_GLOBAL_DIM: usize = 1100;
pub const UAF_NN_V2_CARD_DIM: usize = 89;
pub const UAF_NN_V2_CARD_NUM: usize = 6;
pub const UAF_NN_V2_INPUT_DIM: usize =
    UAF_NN_V2_GLOBAL_DIM + UAF_NN_V2_CARD_NUM * UAF_NN_V2_CARD_DIM; // 1634
pub const UAF_NN_V2_POLICY_DIM: usize = 53;
pub const UAF_NN_V2_VALUE_DIM: usize = 3;
pub const UAF_NN_V2_OUTPUT_DIM: usize = UAF_NN_V2_POLICY_DIM + UAF_NN_V2_VALUE_DIM; // 56
pub const UAF_NN_V2_LEGAL_MASK_OFFSET: usize = 6;

/// Base internal 5-status caps (display `[1700, 1500, 1500, 1500, 1300]`).
pub const UAF_BASIC_STATUS_LIMIT_INTERNAL: [i32; 5] = [2200, 1800, 1800, 1800, 1400];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UafNpcObservation {
    pub friendship: Option<u8>,
    pub at_train: [bool; 5],
}

/// A friend or group card other than 都留岐凉花. Its progress is on no page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UafGuest {
    Unseen,
    /// A group whose friendship ring is on one of the trainings.
    Passion,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UafCardToken {
    pub friendship: Option<u8>,
    pub is_hint: bool,
    pub guest: Option<UafGuest>,
    /// Progress of the scenario friend.
    pub stage: u8,
    pub desired_hint_weight: f32,
    pub at_train: [bool; 5],
    /// Pre-encoded 77-dim support card parameter vector (`SupportCard::getCardParamNNInputV1`).
    pub card_params: [f32; 77],
}

impl Default for UafCardToken {
    fn default() -> Self {
        Self {
            friendship: None,
            is_hint: false,
            guest: None,
            stage: 0,
            desired_hint_weight: 0.0,
            at_train: [false; 5],
            card_params: [0.0; 77],
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UafTileObservation {
    pub stat_gains: [i32; 5],
    pub sp_gain: i32,
    pub vital_change: i32,
    pub fail_rate: u8,
    pub level_gain: Option<u8>,
    pub shining: bool,
    pub card_multiplier: Option<f32>,
}

impl UafTileObservation {
    /// One observability bit covers all training values in v2.1.
    pub fn is_complete(&self) -> bool {
        self.level_gain.is_some() && self.card_multiplier.is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UafRaceSchedule {
    /// 0=none, 1=mandatory, 2=requested optional, 3=optional available.
    pub slot_type: [u8; 78],
    /// 1=G1, 2=G2, 3=G3, 4=OP.
    pub grade: [u8; 78],
    /// 1=sprint, 2=mile, 3=medium, 4=long.
    pub distance_type: [u8; 78],
    /// 1=turf, 2=dirt.
    pub surface: [u8; 78],
    pub enforce_catalog: bool,
}

impl Default for UafRaceSchedule {
    fn default() -> Self {
        Self {
            slot_type: [0; 78],
            grade: [0; 78],
            distance_type: [0; 78],
            surface: [0; 78],
            enforce_catalog: false,
        }
    }
}

impl UafRaceSchedule {
    pub(super) fn grade_norm(g: u8) -> f32 {
        match g {
            1 => 1.0,
            2 => 0.6,
            3 => 0.4,
            4 => 0.2,
            _ => 0.0,
        }
    }

    pub(super) fn distance_norm(d: u8) -> f32 {
        if d <= 4 { f32::from(d) * 0.25 } else { 0.0 }
    }

    pub(super) fn turns_to_next(&self, turn0: usize, include_mandatory: bool) -> Option<usize> {
        (turn0..78)
            .find(|&t| self.slot_type[t] == 2 || (include_mandatory && self.slot_type[t] == 1))
            .map(|t| t - turn0)
    }

    pub(super) fn count_remaining(&self, turn0: usize, target: u8) -> usize {
        (turn0..78).filter(|&t| self.slot_type[t] == target).count()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UafFriendState {
    /// 0 = absent, 1 = SSR, 2 = R.
    pub kind: u8,
    pub deck_slot: Option<usize>,
    /// True iff `stage`, `outings_used`, AND `guyou_effective` are all positively known.
    pub stage_known: bool,
    pub stage: u8,
    pub outings_used: u8,
    pub vital_bonus: f32,
    pub status_bonus: f32,
    pub guyou_effective: bool,
}

impl Default for UafFriendState {
    fn default() -> Self {
        Self {
            kind: 0,
            deck_slot: None,
            stage_known: false,
            stage: 0,
            outings_used: 0,
            vital_bonus: 1.0,
            status_bonus: 1.0,
            guyou_effective: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MissingCard {
    pub card_id: u32,
    pub limit_break: u8,
}

/// Complete observable UAF (`scenario_id = 7`) turn input for the network and the search.
#[derive(Debug, Clone, PartialEq)]
pub struct UafTurnInput {
    /// 1-based career turn (`1..=78`). Converted to `turn0 = turn - 1` inside the encoder.
    pub turn: u16,
    pub rule_turn: RuleTurnInput,
    pub state: UafTurnState,
    pub missing_cards: Vec<MissingCard>,

    /// 0-based consultations completed on this turn (`0..=2`, distinct from sweep `input_rev`).
    pub consulted_steps: u8,
    pub trainee_id: Option<u32>,
    /// Card number followed by its limit break digit, in deck order.
    pub support_ids: [Option<u32>; 6],
    /// `[turn0, turn0 a year later, race]`: winning the first cancels the second.
    pub repeat_races: Vec<[u32; 3]>,
    pub is_link_uma: bool,
    pub is_racing_turn: [bool; 78],
    pub five_status_bonus: [i16; 5],
    /// Display 5-status (`> 1200` allowed); `None` if unobserved.
    pub stats_disp: [Option<u16>; 5],
    /// Display 5-status caps (`> 1200` allowed); `None` emits zero delta from base cap.
    pub caps_disp: [Option<u16>; 5],
    pub vital: Option<u16>,
    pub max_vital: Option<u16>,
    /// `1..=5`; `None` leaves motivation one-hot all zeros.
    pub mood: Option<u8>,
    pub skill_pt: Option<u32>,
    pub skill_score: Option<f32>,
    pub pt_score_rate: f32,
    pub event_strength: Option<i16>,
    pub conditions_known: bool,
    pub failure_rate_bias: i16,
    pub is_ai_jiao: bool,
    pub is_positive_thinking: bool,
    pub zhong_ma_blue: Option<[i16; 5]>,
    pub zhong_ma_extra: Option<[i16; 6]>,
    pub saihou: f32,
    /// Turns since last confirmed read for each of the 15 sports (index `color * 5 + stat`).
    pub sport_level_age: [u16; 15],
    pub last_turn_not_train: Option<bool>,
    /// Exact remaining Heat-Up charge counts when known (or `Some(0)` iff `heat_active == Some(false)`).
    pub buff_num: [Option<u8>; 3],
    /// Confirmed completed tournament wins `[tournament 0..5][color 0..3]` (`0..=5`).
    pub comp_color_wins: [Option<[u8; 3]>; 5],
    pub training_bonus: Option<i16>,
    pub tiles: [Option<UafTileObservation>; 5],
    pub locked_training_id: Option<u8>,
    pub allowed_train_mask: u8,
    pub friend: UafFriendState,
    pub npcs: [UafNpcObservation; 3],
    pub cards: [UafCardToken; 6],
    pub desired_hint_score: f32,
    pub schedule: Option<UafRaceSchedule>,
    pub requested_races_hit: u8,
    pub requested_races_missed: u8,
    pub consecutive_race_turns: u8,
    pub g1_wins: u8,
    pub g2g3_wins: u8,
    pub affinity_score: f32,
    pub race_losses: u8,
    pub missed_race_penalty: f32,
    pub breeder_target_g1_wins: u8,
    pub max_radical_factor: f32,
}

impl Default for UafTurnInput {
    fn default() -> Self {
        Self {
            turn: 1,
            rule_turn: RuleTurnInput::default(),
            state: UafTurnState::default(),
            missing_cards: Vec::new(),
            consulted_steps: 0,
            trainee_id: None,
            support_ids: [None; 6],
            repeat_races: Vec::new(),
            is_link_uma: false,
            is_racing_turn: [false; 78],
            five_status_bonus: [0; 5],
            stats_disp: [None; 5],
            caps_disp: [None; 5],
            vital: None,
            max_vital: None,
            mood: None,
            skill_pt: None,
            skill_score: None,
            pt_score_rate: 2.0,
            event_strength: None,
            conditions_known: false,
            failure_rate_bias: 0,
            is_ai_jiao: false,
            is_positive_thinking: false,
            zhong_ma_blue: None,
            zhong_ma_extra: None,
            saihou: 0.0,
            sport_level_age: [12; 15],
            last_turn_not_train: None,
            buff_num: [None; 3],
            comp_color_wins: [None; 5],
            training_bonus: None,
            tiles: [None; 5],
            locked_training_id: None,
            allowed_train_mask: 0b1_1111,
            friend: UafFriendState::default(),
            npcs: [UafNpcObservation::default(); 3],
            cards: [UafCardToken::default(); 6],
            desired_hint_score: 0.0,
            schedule: None,
            requested_races_hit: 0,
            requested_races_missed: 0,
            consecutive_race_turns: 0,
            g1_wins: 0,
            g2g3_wins: 0,
            affinity_score: 0.0,
            race_losses: 0,
            missed_race_penalty: 1800.0,
            breeder_target_g1_wins: 0,
            max_radical_factor: 0.0,
        }
    }
}

impl UafTurnInput {
    /// What the shared network was always given in training and this input lacks.
    /// A level carried over from an earlier turn counts as missing.
    pub fn unconfirmed_for_shared(&self) -> Vec<&'static str> {
        [
            (self.state.sport_levels.iter().zip(self.sport_level_age).any(|(lv, age)| lv.is_none() || age != 0),
                "uaf_sport_levels"),
            (self.state.color_totals.contains(&None), "uaf_color_totals"),
            (!self.conditions_known, "conditions"),
            (self.zhong_ma_blue.is_none(), "blue_factors"),
            (self.friend.kind != 0 && !self.friend.stage_known, "friend_stage"),
            (self.buff_num.contains(&None), "heat_charges"),
            (self.vital.is_none() || self.max_vital.is_none(), "vital"),
            (self.skill_pt.is_none(), "skill_pt"),
            // An unread bond has no marker of its own and would pass for none at all.
            (self.npcs[..2].iter().any(|npc| npc.friendship.is_none())
                || (self.friend.kind == 0 && self.npcs[2].at_train.contains(&true)
                    && self.npcs[2].friendship.is_none()), "npc_bonds"),
            (self.cards.iter().any(|card| card.friendship.is_none()), "support_bond"),
            (self.last_turn_not_train.is_none(), "previous_turn_action"),
            (self.comp_color_wins[..uma_core::uaf_completed_tournaments(self.turn)].contains(&None), "tournament_wins"),
            ((0..5).any(|i| self.allowed_train_mask & (1 << i) != 0 && self.tiles[i].is_none_or(|t| !t.is_complete())), "training_preview"),
        ].into_iter().filter_map(|(missing, name)| missing.then_some(name)).collect()
    }
}

pub fn is_uaf_consultation_legal(
    kind: UafConsultationKind,
    remaining: Option<u8>,
    colors: &[Option<UafSportColor>; 5],
) -> bool {
    if kind == UafConsultationKind::None {
        return true;
    }
    let Some(rem) = remaining else { return false };
    if rem < kind.cost() {
        return false;
    }
    let mut have = [false; 3];
    for c in colors {
        let Some(col) = c else { return false };
        have[col.index()] = true;
    }
    match kind {
        UafConsultationKind::None => true,
        UafConsultationKind::AllToBlue => have[1] && have[2],
        UafConsultationKind::AllToRed => have[0] && have[2],
        UafConsultationKind::AllToYellow => have[0] && have[1],
        other => other
            .atomic_steps()
            .first()
            .is_some_and(|&(from, _)| have[from.index()]),
    }
}

/// Exact 53-action legality predicate matching `Game::isLegal` with strict `Option` fail-closed guards.
pub fn is_uaf_action_legal(input: &UafTurnInput, action: UafAction) -> bool {
    if !(1..=78).contains(&input.turn) {
        return false;
    }
    let turn0 = usize::from(input.turn - 1);
    if input.is_racing_turn[turn0] || input.rule_turn.mandatory_race == Some(true) {
        return false;
    }
    let effective_lock = input.locked_training_id.or(match input.rule_turn.restriction {
        Some(TrainingRestriction::Only(k)) if k < 5 => Some(k),
        _ => None,
    });
    match action {
        UafAction::Rest => true,
        UafAction::Outing => !uaf_is_summer_camp(input.turn),
        UafAction::Race => {
            if !(13..=71).contains(&turn0) {
                return false;
            }
            if let Some(sched) = &input.schedule
                && sched.enforce_catalog
                && sched.slot_type[turn0] == 0
            {
                return false;
            }
            true
        }
        UafAction::Train { consultation, slot } => {
            if slot >= 5 || (input.allowed_train_mask & (1 << slot)) == 0 {
                return false;
            }
            if let Some(lock) = effective_lock
                && lock < 5
                && slot != lock
            {
                return false;
            }
            if consultation != UafConsultationKind::None
                && input.consulted_steps.saturating_add(consultation.cost()) > 2
            {
                return false;
            }
            if !is_uaf_consultation_legal(
                consultation,
                input.state.consultations_remaining,
                &input.state.training_colors,
            ) {
                return false;
            }
            if consultation.cost() == 1
                && let Some(&(from, to)) = consultation.atomic_steps().first()
                && let Some(tile_col) = input.state.training_colors[usize::from(slot)]
                && tile_col != from
                && tile_col != to
            {
                return false;
            }
            true
        }
    }
}

pub fn legal_action_mask(input: &UafTurnInput) -> [bool; UAF_NN_V2_POLICY_DIM] {
    std::array::from_fn(|i| UafAction::from_index(i).is_some_and(|a| is_uaf_action_legal(input, a)))
}

#[cfg(test)]
#[path = "uaf_input_tests.rs"]
mod tests;
