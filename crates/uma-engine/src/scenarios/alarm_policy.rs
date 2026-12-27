//! Single-source-of-truth alarm clock retry policy shared across selection and confirm screens.
//!
//! Guarantees identical precedence on every alarm page:
//! 1. Master enable switch, then a known turn, which every receipt needs. No race page prints
//!    one, so an unknown turn declines.
//! 2. What holds for the free retry too: the per-race cap and which races (`AlarmPhase`). No
//!    page prints the race count, so an unknown one declines, and so does an unknown grade
//!    under `G1Only`.
//! 3. Nothing to take: no retry left in this career, a purchase, or no retry button.
//! 4. The free daily retry.
//! 5. The per-run cap on stored clocks. The retry page prints the run count, which includes the
//!    free retry, so that one is taken off. An unread count waits there.
//! 6. Date & stage mode (`Unlimited` / `Denylist` / `Allowlist`) with strictly separated
//!    `denylist_*` and `allowlist_*` tables, explicit `Option` null guards, and a fail-closed
//!    empty allowlist.

use uma_core::{
    AlarmDateMode, AlarmDatePolicyConfig, AlarmPhase, AlarmStage, MAX_ALARM_DATE_SLOTS,
    RaceScheduleConfig, ScenarioKind,
};

/// The game allows this many retries in one career.
pub(crate) const RETRIES_PER_CAREER: u8 = 5;

#[derive(Debug, Clone, Copy)]
pub struct AlarmEvalInput<'a> {
    pub scenario: ScenarioKind,
    /// 1-based career turn (`None` or `Some(0)` means unobserved/unknown).
    pub turn: Option<u16>,
    pub stage: Option<AlarmStage>,
    pub finals: Option<bool>,
    pub grade: Option<uma_brain::RaceGrade>,
    pub free_daily_available: bool,
    /// Every retry of this career, the free one included.
    pub alarms_used_in_run: Option<u8>,
    pub free_alarms_in_run: u8,
    pub alarms_used_this_race: Option<u8>,
    pub has_stock_button: bool,
    pub has_carrot_purchase: bool,
    pub races_cfg: &'a RaceScheduleConfig,
    pub date_cfg: &'a AlarmDatePolicyConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmWaitReason {
    AwaitUsageCount,
    AwaitRaceStage,
    AwaitRacePhase,
}

impl AlarmWaitReason {
    pub const fn message(self) -> &'static str {
        match self {
            Self::AwaitUsageCount => "await alarm usage",
            Self::AwaitRaceStage => "await alarm race stage",
            Self::AwaitRacePhase => "await race phase",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmVerdict {
    UseFree,
    UseStock,
    Wait(AlarmWaitReason),
    Deny(&'static str),
}

impl AlarmVerdict {
    pub const fn allows_retry(self) -> bool {
        matches!(self, Self::UseFree | Self::UseStock)
    }
}

fn slot_contains_turn(slots: &[Option<u16>], turn: u16) -> bool {
    slots
        .iter()
        .take(MAX_ALARM_DATE_SLOTS)
        .flatten()
        .any(|&slot| uma_core::is_valid_alarm_date_turn(slot) && slot == turn)
}

fn has_any_turn_slot(slots: &[Option<u16>]) -> bool {
    slots
        .iter()
        .take(MAX_ALARM_DATE_SLOTS)
        .flatten()
        .any(|&slot| uma_core::is_valid_alarm_date_turn(slot))
}

/// Evaluates whether an alarm clock may be used on the current race failure.
///
/// Both the standings/selection page (`RaceResult`) and the confirmation dialog
/// (`AlarmPrompt`) must call this same pure function so their precedence can never diverge.
pub fn evaluate_alarm(input: &AlarmEvalInput<'_>) -> AlarmVerdict {
    use AlarmWaitReason::*;
    if !input.date_cfg.enabled {
        return AlarmVerdict::Deny("alarm_disabled");
    }
    let Some(turn) = input.turn.filter(|&t| t > 0) else {
        return AlarmVerdict::Deny("alarm_race_date_unknown");
    };
    if input.races_cfg.max_alarms_per_race > 0 {
        let Some(used_this_race) = input.alarms_used_this_race else {
            return AlarmVerdict::Deny("alarm_race_usage_unknown");
        };
        if used_this_race >= input.races_cfg.max_alarms_per_race {
            return AlarmVerdict::Deny("alarm_race_cap_reached");
        }
    }
    match input.races_cfg.alarm_phase {
        AlarmPhase::All => {}
        AlarmPhase::G1Only => {
            if input.grade != Some(uma_brain::RaceGrade::G1) {
                return AlarmVerdict::Deny("alarm_not_a_g1");
            }
        }
        phase => {
            let Some(finals) = input.finals else {
                return AlarmVerdict::Wait(AwaitRacePhase);
            };
            if finals != (phase == AlarmPhase::FinalsOnly) {
                return AlarmVerdict::Deny("alarm_denied_by_phase");
            }
        }
    }
    if input.alarms_used_in_run.is_some_and(|used| used >= RETRIES_PER_CAREER) {
        return AlarmVerdict::Deny("alarm_no_retry_left");
    }
    if input.has_carrot_purchase {
        return AlarmVerdict::Deny("paid_prompt");
    }
    if !input.has_stock_button {
        return AlarmVerdict::Deny("alarm_no_retry_button");
    }
    if input.free_daily_available {
        return AlarmVerdict::UseFree;
    }
    let run_cap = input.races_cfg.max_alarms_per_run;
    let stored = input.alarms_used_in_run.map(|used| used.saturating_sub(input.free_alarms_in_run));
    if run_cap == 0 || stored.is_some_and(|used| used >= run_cap) {
        return AlarmVerdict::Deny("alarm_run_cap_reached");
    }
    if input.alarms_used_in_run.is_none() {
        return AlarmVerdict::Wait(AwaitUsageCount);
    }

    match input.date_cfg.date_mode {
        AlarmDateMode::Unlimited => {}
        AlarmDateMode::Denylist => {
            let stages = input.date_cfg.denylist_uaf_tournament;
            if slot_contains_turn(&input.date_cfg.denylist_turns, turn)
                || (stages && input.stage == Some(AlarmStage::UafTournament))
            {
                return AlarmVerdict::Deny("alarm_denied_by_date_or_stage");
            }
            if stages && input.stage.is_none() {
                return AlarmVerdict::Wait(AwaitRaceStage);
            }
        }
        AlarmDateMode::Allowlist => {
            // Strictly inspect ONLY allowlist containers (never denylist containers).
            let turns = &input.date_cfg.allowlist_turns;
            let stages = input.date_cfg.allowlist_uaf_tournament;
            if !slot_contains_turn(turns, turn) {
                if !stages && !has_any_turn_slot(turns) {
                    return AlarmVerdict::Deny("alarm_allowlist_empty");
                }
                if stages && input.stage.is_none() {
                    return AlarmVerdict::Wait(AwaitRaceStage);
                }
                if !(stages && input.stage == Some(AlarmStage::UafTournament)) {
                    return AlarmVerdict::Deny("alarm_not_in_allowlist");
                }
            }
        }
    }
    AlarmVerdict::UseStock
}
