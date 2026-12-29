//! The question put to a separate U.A.F. search program, and what is taken from its answer.
//! The search looks several turns ahead, so its answer arrives later than the frame that asks.

use serde::Serialize;
use uma_core::UafAction;

use crate::uaf_input::{UAF_NN_V2_INPUT_DIM, UAF_NN_V2_POLICY_DIM, UafTurnInput};
use crate::uaf_decision::{UafCandidate, UafDecision, UafDecisionSource};

/// `solve_nn` reports this while the search is still working. It is not a failure.
pub const UAF_SEARCH_PENDING: &str = "uaf_search_pending";

/// Facts the 1,634 numbers do not carry.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UafSearchMeta {
    pub uma_id: u32,
    /// Card number followed by its limit break digit, in deck order.
    pub support_ids: Vec<u32>,
    pub skill_pt: u32,
    pub comp_color_wins: Vec<[u8; 3]>,
    pub repeat_pairs: Vec<[u32; 3]>,
    /// Always empty. An input with anything missing is never sent.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UafSearchRequest {
    pub features: Vec<f32>,
    pub meta: UafSearchMeta,
    /// The player could enter a race today, so its cost is asked for too.
    pub race: bool,
}

impl UafSearchRequest {
    fn new(input: &UafTurnInput, features: &[f32; UAF_NN_V2_INPUT_DIM]) -> Result<Self, String> {
        let missing = |name: &str| format!("uaf_input_incomplete:{name}");
        let support_ids: Option<Vec<u32>> = input.support_ids.iter().copied().collect();
        let held = uma_core::uaf_completed_tournaments(input.turn);
        let wins: Option<Vec<[u8; 3]>> = input.comp_color_wins[..held].iter().copied().collect();
        let day = usize::from(input.turn.saturating_sub(1));
        Ok(Self {
            // `race_available` speaks for the plan of the automatic career, not for the page.
            race: (13..=71).contains(&day) && input.rule_turn.mandatory_race != Some(true)
                && input.schedule.as_ref().is_some_and(|s| s.slot_type[day] == 3),
            features: features.to_vec(),
            meta: UafSearchMeta {
                uma_id: input.trainee_id.ok_or_else(|| missing("trainee_id"))?,
                support_ids: support_ids.ok_or_else(|| missing("support_ids"))?,
                skill_pt: input.skill_pt.ok_or_else(|| missing("skill_pt"))?,
                comp_color_wins: wins.ok_or_else(|| missing("tournament_wins"))?,
                repeat_pairs: input.repeat_races.clone(),
                missing: Vec::new(),
            },
        })
    }

    /// The same board always asks with the same seed, so an answer can be repeated later.
    pub fn seed(&self) -> u64 {
        self.features.iter().flat_map(|v| v.to_bits().to_le_bytes())
            .fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
    }
}

/// Display-only forecast. Gains compare each evaluated action with the policy
/// choice from the same round. They are signed and do not rank the actions.
#[derive(Debug, Clone, PartialEq)]
pub struct UafForecast {
    pub baseline: f64,
    pub gains: Vec<(UafAction, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UafSearchReply {
    pub forecast: Option<UafForecast>,
    pub action: usize,
    /// How far every action it played out ended behind the chosen one.
    pub behind: Vec<(usize, f64)>,
    /// The same for a race today, which is never chosen here. Below 0 the race is better.
    pub race_loss: Option<f64>,
    pub rollouts: u32,
    pub elapsed_ms: u64,
}

pub trait UafSearch: Send + Sync + std::fmt::Debug {
    /// The release that answers, named beside every decision.
    fn revision(&self) -> &str;
    /// Never blocks. `None` means that this same question is still being worked on.
    /// A different question replaces the one in progress.
    fn poll(&self, request: &UafSearchRequest) -> Option<Result<UafSearchReply, String>>;
    /// How far the next question is looked ahead.
    fn set_search(&self, _settings: uma_core::UafSearchSettings) {}
}

/// The training whose own page holds the number the search refused.
pub fn refused_training(reason: &str) -> Option<usize> {
    let (index, _) = reason.strip_prefix("uaf_search_invalid: features[")?.split_once(']')?;
    match index.parse().ok()? {
        i @ 517..552 => Some((i - 517) / 7),
        i @ (552..567 | 572..577) => Some((i - 552) % 5),
        _ => None,
    }
}

pub(crate) fn ask(
    search: &dyn UafSearch,
    input: &UafTurnInput,
    features: &[f32; UAF_NN_V2_INPUT_DIM],
    legal: &[bool; UAF_NN_V2_POLICY_DIM],
) -> Result<UafSearchReply, String> {
    let reply = search.poll(&UafSearchRequest::new(input, features)?)
        .unwrap_or_else(|| Err(UAF_SEARCH_PENDING.into()))?;
    if legal.get(reply.action) != Some(&true) {
        return Err(format!("uaf_search_illegal_action:{}", reply.action));
    }
    Ok(reply)
}

impl UafSearchReply {
    /// The action is the search's own, and so are the distances to it.
    pub(crate) fn decide(self, revision: &str, mut network: UafDecision) -> Result<UafDecision, String> {
        let action = UafAction::from_index(self.action)
            .ok_or_else(|| format!("uaf_search_illegal_action:{}", self.action))?;
        if let Some(at) = network.top_candidates.iter().position(|c| c.action == action) {
            network.top_candidates[..=at].rotate_right(1);
        }
        for candidate in &mut network.top_candidates {
            candidate.behind = self.behind.iter().find(|(index, _)| UafAction::from_index(*index) == Some(candidate.action))
                .map(|&(_, points)| points);
        }
        if self.race_loss.is_some() {
            network.top_candidates.push(UafCandidate { action: UafAction::Race, policy_prob: 0., score: f64::NEG_INFINITY, behind: self.race_loss });
        }
        network.source = UafDecisionSource::Search { revision: revision.into(), rollouts: self.rollouts };
        network.forecast = self.forecast;
        network.action = action;
        network.elapsed_ms = self.elapsed_ms as f64;
        Ok(network)
    }
}
