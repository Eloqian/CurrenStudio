//! The one thing to do now, why, and what the other choices are worth.
use super::{FollowMissing, FollowStatus};
use crate::ObservedControls;
use serde::{Deserialize, Serialize};
use uma_brain::{UafDecision, UafTurnInput};
use uma_core::{SceneId, UafAction, UafConsultationKind, UafSportColor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowKind {
    Train,
    /// Swap the colours first, then train `slot`.
    Consult,
    Rest,
    Outing,
    Race,
    /// The running style, named in `label`: front, pace, late, end or runaway.
    Style,
    Tournament,
    /// Who comes along on the outing.
    OutingFriend,
    OutingAlone,
    Retry,
    /// Take the result of the race as it is.
    GiveUp,
    /// Leave the page without using it.
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowSwap {
    pub from: UafSportColor,
    pub to: UafSportColor,
}

/// A fact about the advised choice. `value` counts, measures or numbers what `code` names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowReason {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowOption {
    pub kind: FollowKind,
    pub slot: Option<usize>,
    pub label: Option<String>,
    pub swaps: Vec<FollowSwap>,
    /// Points it ended behind the advised one, below 0 for a race that is better. None when the
    /// search never played it out.
    pub behind: Option<f64>,
    pub chosen: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowAdvice {
    pub kind: FollowKind,
    pub slot: Option<usize>,
    /// Text the game prints for it.
    pub label: Option<String>,
    pub swaps: Vec<FollowSwap>,
    pub reasons: Vec<FollowReason>,
    pub options: Vec<FollowOption>,
}

/// The single tap that brings the next missing value on screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowStep {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
}

pub(super) fn reason(code: &str, value: Option<f64>) -> FollowReason {
    FollowReason { code: code.into(), value }
}

pub(super) fn step(code: &str, slot: Option<usize>) -> Option<FollowStep> {
    Some(FollowStep { code: code.into(), slot })
}

impl FollowAdvice {
    pub(crate) fn new(kind: FollowKind) -> Self {
        Self { kind, slot: None, label: None, swaps: Vec::new(), reasons: Vec::new(), options: Vec::new() }
    }

    pub(crate) fn because(mut self, code: &str, value: Option<f64>) -> Self {
        self.reasons.push(reason(code, value));
        self
    }

    pub(super) fn of_owner(&(kind, code): &super::pages::Owner) -> Self {
        Self::new(kind).because(code, None)
    }

    pub(super) fn of_decision(decision: &UafDecision, input: &UafTurnInput) -> Self {
        let (kind, slot, swaps) = parts(decision.action);
        let mut advice = Self::new(kind);
        (advice.slot, advice.swaps) = (slot, swaps);
        advice.reasons = facts(decision.action, input);
        advice.options = options(decision);
        advice
    }
}

fn parts(action: UafAction) -> (FollowKind, Option<usize>, Vec<FollowSwap>) {
    match action {
        UafAction::Train { slot, consultation } => {
            let swaps: Vec<_> = consultation.atomic_steps().iter().map(|&(from, to)| FollowSwap { from, to }).collect();
            let kind = if swaps.is_empty() { FollowKind::Train } else { FollowKind::Consult };
            (kind, Some(usize::from(slot)), swaps)
        }
        UafAction::Rest => (FollowKind::Rest, None, Vec::new()),
        UafAction::Outing => (FollowKind::Outing, None, Vec::new()),
        UafAction::Race => (FollowKind::Race, None, Vec::new()),
    }
}

/// One line for every training, for rest and outing, and for a race the player could enter. A training with a swap and the same
/// training without it are one line, and the better of the two stands for both.
fn options(decision: &UafDecision) -> Vec<FollowOption> {
    let key = |action| match action {
        UafAction::Train { slot, .. } => UafAction::Train { slot, consultation: UafConsultationKind::None },
        other => other,
    };
    let mut lines: Vec<(UafAction, UafAction, Option<f64>)> = Vec::new();
    for c in &decision.top_candidates {
        match lines.iter_mut().find(|(line, ..)| *line == key(c.action)) {
            Some((_, best, behind)) => {
                if c.behind.is_some_and(|new| behind.is_none_or(|old| new < old)) {
                    (*best, *behind) = (c.action, c.behind);
                }
            }
            None => lines.push((key(c.action), c.action, c.behind)),
        }
    }
    let mut options: Vec<_> = lines.into_iter().map(|(line, best, behind)| {
        let chosen = line == key(decision.action);
        let (kind, slot, swaps) = parts(if chosen { decision.action } else { best });
        FollowOption { kind, slot, label: None, swaps, behind, chosen }
    }).collect();
    options.sort_by(|a, b| b.chosen.cmp(&a.chosen)
        .then(a.behind.unwrap_or(f64::INFINITY).total_cmp(&b.behind.unwrap_or(f64::INFINITY))));
    options
}

/// What the screen shows about the choice. The search gives no reasons of its own.
fn facts(action: UafAction, input: &UafTurnInput) -> Vec<FollowReason> {
    let least_risk = || input.tiles.iter().flatten().map(|t| t.fail_rate).min();
    let vital = || input.rule_turn.vitality.map(f64::from);
    match action {
        UafAction::Train { slot, consultation } => {
            let slot = usize::from(slot);
            let mut facts = Vec::new();
            if let Some(tile) = input.tiles[slot] {
                facts.push(reason("stat_gain", Some(f64::from(tile.stat_gains.iter().sum::<i32>()))));
                facts.push(reason("failure_rate", Some(f64::from(tile.fail_rate))));
                if tile.shining {
                    facts.push(reason("friendship", None));
                }
            }
            let mut board = input.state.training_colors;
            for &(from, to) in consultation.atomic_steps() {
                board = board.map(|c| if c == Some(from) { Some(to) } else { c });
            }
            if let Some(color) = board[slot] {
                facts.push(reason("linked", Some(board.iter().filter(|c| **c == Some(color)).count() as f64)));
                if input.state.heat_active[color.index()] == Some(true) {
                    facts.push(reason("heat", None));
                }
            }
            if consultation != UafConsultationKind::None {
                facts.push(reason("consultations_left", input.state.consultations_remaining.map(f64::from)));
            }
            facts
        }
        UafAction::Rest => {
            // Without a risk it says nothing about resting.
            let risk = least_risk().filter(|&rate| rate > 0).map(|rate| reason("least_failure_rate", Some(f64::from(rate))));
            [reason("vitality", vital())].into_iter().chain(risk).chain([reason("rested_gain", None)]).collect()
        }
        UafAction::Outing => vec![reason("mood", input.mood.map(f64::from)), reason("vitality", vital())],
        UafAction::Race => Vec::new(),
    }
}

/// A training that was opened this often and still lacks something will not show it a third time.
const VIEWS: u8 = 2;
const TRAINING: [&str; 9] = ["training_slot", "training_person", "training_gain", "training_skill_points",
    "training_failure_rate", "training_preview", "training_restriction", "training_color", "consultation_count"];

/// Where the missing values are. Values that have been read stay, so this names one page
/// at a time and never a training that is already selected: a second tap would start it.
/// `views` counts how often each training was opened this turn.
pub(super) fn next_step(scene: SceneId, controls: &ObservedControls, status: &FollowStatus, views: [u8; 5]) -> Option<FollowStep> {
    let selected = controls.selected_training.and_then(|s| usize::try_from(s).ok()).filter(|_| scene == SceneId::Training);
    let on_training = |m: &FollowMissing| TRAINING.contains(&m.code.as_str()) || m.code == "npc_bonds";
    let mut missing: Vec<&FollowMissing> = status.missing.iter().filter(|m| m.blocking)
        .filter(|m| {
            // A portrait that is wrong is read already. Waiting on its page brings nothing new.
            let on_screen = m.slot == selected && m.code != "training_person";
            on_screen || !on_training(m) || m.slot.is_none_or(|slot| views.get(slot).is_none_or(|&n| n < VIEWS))
        })
        .collect();
    if missing.iter().any(|m| lost_for_the_career(m, status.turn)) {
        // The network is not asked any more, so nothing has to be looked up for it.
        missing.clear();
    }
    let any = |codes: &[&str]| missing.iter().any(|m| codes.contains(&m.code.as_str()));
    let unread = |slot: usize| missing.iter().any(|m| m.slot == Some(slot) && on_training(m));
    let formation = any(&["career_changed", "trainee_identity", "deck_overview", "support_card_id", "support_limit_break"]);
    // The levels show whether an earlier tournament can still be settled. Nothing else has
    // to be looked up when it cannot.
    let results = any(&["tournament_wins"]);
    match scene {
        SceneId::Training if results => step("back_to_lobby", None),
        SceneId::CultivationLobby if results => step("open_overview", None),
        // The one to look at may be the selected one.
        SceneId::Training if selected.is_none() && (0..5).any(unread) => step("hold", None),
        SceneId::Training => {
            let first = selected.map_or(0, |s| s + 1);
            if let Some(slot) = (first..first + 5).map(|s| s % 5).find(|&s| Some(s) != selected && unread(s)) {
                return step("view_training", Some(slot));
            }
            if selected.is_some_and(unread) || any(&["training_restriction", "training_color", "consultation_count"]) {
                return step("hold", selected);
            }
            (!missing.is_empty() && !only_unreachable(&missing)).then(|| step("back_to_lobby", None)).flatten()
        }
        SceneId::CultivationLobby if formation => step("open_formation", None),
        SceneId::CultivationLobby if any(&["conditions"]) => step("open_details", None),
        // The totals fade in after the buttons and most often settle the levels.
        SceneId::CultivationLobby if any(&["sport_level", "color_totals"])
            && controls.uaf.lobby.as_ref().is_some_and(|l| !l.color_totals.contains(&None)) => step("open_overview", None),
        SceneId::CultivationLobby if any(&["friend_stage"])
            && controls.uaf.lobby.as_ref().and_then(|l| l.friend_badge) == Some(true) => step("open_outing", None),
        SceneId::CultivationLobby if any(&TRAINING) || missing.iter().any(|m| m.code == "npc_bonds" && m.slot.is_some()) =>
            step("open_training", None),
        SceneId::CultivationLobby => None,
        SceneId::UafSportOverview => step(if any(&["sport_level", "color_totals"]) { "hold" } else { "close_page" }, None),
        SceneId::SystemModal if controls.trainee_status.is_some() && any(&["conditions"]) => step("scroll_down", None),
        SceneId::SystemModal if controls.formation_summary && formation => step("hold", None),
        SceneId::SystemModal if controls.formation_summary || controls.trainee_status.is_some() => step("close_page", None),
        _ => None,
    }
}

/// The network needs it on every turn that is left, and the game does not show it again.
/// The deck stays as it is too.
fn lost_for_the_career(missing: &FollowMissing, turn: Option<u16>) -> bool {
    match missing.code.as_str() {
        crate::vision_uaf_reading::TOURNAMENT_WINS_LOST | "support_card_effects" => true,
        "blue_factors" => turn.is_some_and(|turn| turn >= crate::vision_aptitudes::INHERITANCE_TURNS[0]),
        _ => false,
    }
}

/// The page on screen does not help with these.
fn only_unreachable(missing: &[&FollowMissing]) -> bool {
    missing.iter().all(|m| match m.code.as_str() {
        // Without a training they stand on, the staff are not there this turn.
        "npc_bonds" => m.slot.is_none(),
        // The lobby asks for it whenever its button has the badge.
        code => matches!(code, "friend_stage" | "friend_encounter" | "blue_factors" | "model_unavailable" | "model_inference_failed"
            | "no_legal_actions" | "game_data_missing"
            | "trainee_growth" | "race_calendar" | "previous_turn_action"),
    })
}

#[cfg(test)]
#[path = "advice_tests.rs"]
mod tests;
