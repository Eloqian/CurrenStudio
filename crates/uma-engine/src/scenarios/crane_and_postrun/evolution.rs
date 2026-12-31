use super::{RunResults, SkillListObservation, same_run, skill_policy_signature};
use crate::scenarios::{ScenarioContext, ScenarioRouter, navigate, spend, tap, wait};
use crate::vision_skill_shop::evo_bind::{EvolutionRank, evolution_key, is_evolution};
use std::collections::{BTreeMap, BTreeSet};
use uma_core::{ActionIntent, ConsumableKind, SceneId, SnapshotIdentity};

/// Retain evidence across pages, never tap coordinates from another frame.
pub(super) struct Portfolio {
    origin: SnapshotIdentity,
    policy: u64,
    candidates: BTreeMap<u32, (i32, EvolutionRank)>,
    checked: BTreeSet<u32>,
    started_at_top: bool,
    scanned_to_end: bool,
    toward_top: bool,
    choice: Option<Choice>,
    /// The evolutions the game was last told to make, none when every skill stays gold. The page it came from can be proposed
    /// again before the next one opens.
    sent: Option<BTreeSet<u32>>,
}

impl Portfolio {
    fn start(owner: &SnapshotIdentity, policy: u64) -> Self {
        Self {
            origin: owner.clone(),
            policy,
            candidates: BTreeMap::new(),
            checked: BTreeSet::new(),
            started_at_top: false,
            scanned_to_end: false,
            toward_top: false,
            choice: None,
            sent: None,
        }
    }

    fn observe(&mut self, list: &SkillListObservation) {
        if !self.started_at_top {
            // Only a positively verified top-of-list (or non-paginated) frame opens a sweep;
            // mid-list/bottom frames rewind first and empty Unknown-scrollbar frames stay unverified.
            if list.evolution_scroll_up.is_some()
                || (list.evolution_unfinished
                    && list.scroll.is_none()
                    && list.evolution_rows.is_empty()
                    && list.evolution.is_empty())
            {
                return;
            }
            self.started_at_top = true;
        }
        self.scanned_to_end |= !list.evolution_unfinished;
        for &(id, group, rank, _) in &list.evolution_rows {
            if list.evolution.contains(&id) {
                self.candidates.insert(id, (group, rank));
            }
            // Checked banned rows must also be revisited before confirmation.
            if list.evolution_checked.contains(&id) {
                self.checked.insert(id);
            } else {
                self.checked.remove(&id);
            }
        }
    }

    fn planned(&self) -> BTreeSet<u32> {
        let mut planned = BTreeSet::new();
        let mut families = BTreeMap::new();
        for (&id, &(group, rank)) in &self.candidates {
            if group <= 0 {
                planned.insert(id);
            } else {
                // A check only breaks ties of wish and fit. ID makes equal rows independent of page order.
                let key = (rank, self.checked.contains(&id), id);
                let winner = families.entry(group).or_insert(key);
                *winner = (*winner).max(key);
            }
        }
        planned.extend(families.into_values().map(|(_, _, id)| id));
        planned
    }

    fn scroll(&mut self, list: &SkillListObservation) -> ActionIntent {
        // Sweep in one direction through middle pages, turning only at an edge.
        let up = list.evolution_scroll_up;
        let down = list.scroll;
        if up.is_some() != down.is_some() {
            self.toward_top = self.scanned_to_end && up.is_some();
        }
        let Some(swipe) = (if self.toward_top { up } else { down }) else {
            return wait("await verified evolution list end");
        };
        self.choice = None;
        swipe.intent("scroll to planned evolution")
    }

    /// The same tap is not proposed again before the page had time to answer.
    fn propose(
        &mut self, ctx: &ScenarioContext<'_>, planned: BTreeSet<u32>, checked: BTreeSet<u32>, action: ActionIntent, final_selection: bool,
    ) -> ActionIntent {
        if self.choice.as_ref().is_some_and(|choice| {
            choice.dispatched
                && choice.planned == planned
                && choice.checked == checked
                && choice.intent == action
                && ctx.now_ms.saturating_sub(choice.proposed_ms) < ANSWER_MS
        }) {
            return wait("await evolution selection change");
        }
        if matches!(action, ActionIntent::Tap { .. }) {
            self.choice = Some(Choice {
                origin: ctx.game.identity.clone(),
                planned,
                checked,
                intent: action.clone(),
                final_selection,
                dispatched: false,
                proposed_ms: ctx.now_ms,
            });
        }
        action
    }

    pub(super) fn revert_unsent(&mut self, owner: &SnapshotIdentity, intent: &ActionIntent) {
        if self
            .choice
            .as_ref()
            .is_some_and(|choice| choice.matches_action(owner, intent))
        {
            self.choice = None;
        }
    }
}

/// Recorded pickers answer a touch within half a second.
const ANSWER_MS: u64 = 2_000;

/// A toggle is not repeated until the checked set changes or the touch is lost.
/// Only a dispatched final selection can authorize the modal.
struct Choice {
    origin: SnapshotIdentity,
    planned: BTreeSet<u32>,
    checked: BTreeSet<u32>,
    intent: ActionIntent,
    final_selection: bool,
    dispatched: bool,
    proposed_ms: u64,
}

impl Choice {
    fn matches_action(&self, owner: &SnapshotIdentity, intent: &ActionIntent) -> bool {
        self.origin == *owner && self.intent == *intent
    }
}

impl ScenarioRouter {
    pub(crate) fn note_evolution_dispatched(
        &mut self,
        owner: &SnapshotIdentity,
        intent: &ActionIntent,
    ) {
        if let Some(ticks) = &mut self.results.scenario {
            ticks.note_dispatched(intent);
        }
        if let Some(portfolio) = &mut self.results.evolution
            && let Some(choice) = &mut portfolio.choice
            && choice.matches_action(owner, intent)
        {
            choice.dispatched = true;
            portfolio.sent = choice.final_selection
                .then(|| choice.planned.iter().copied().filter(|&id| is_evolution(id)).collect());
        } else if matches!(intent, ActionIntent::ConsumableTap { action_key, .. } if action_key.starts_with("evolve-"))
        {
            self.results.evolution = None;
        }
    }
}

impl RunResults {
    pub(crate) fn observe_evolution_scene(&mut self, scene: SceneId) {
        if scene != SceneId::SkillEvolution && scene != SceneId::Unknown {
            self.evolution = None;
            self.scenario = None;
        }
        self.no_evolution_choice |= scene == SceneId::SkillPurchase;
    }

    pub(super) fn evolution(&mut self, ctx: &ScenarioContext<'_>) -> ActionIntent {
        let policy = skill_policy_signature(ctx.config);
        if self
            .evolution
            .as_ref()
            .is_some_and(|p| !same_run(&p.origin, &ctx.game.identity) || p.policy != policy)
        {
            self.evolution = None;
            self.scenario = None;
        }
        let list = &ctx.skill_list;
        let prefs = &ctx.config.skill_prefs;
        if let Some(point) = list.evolution_complete {
            self.evolution = None;
            return tap(point, "finish evolutions");
        }
        if prefs.skip_skill_evolution && let Some(point) = list.evolution_skip {
            // Cancelling a summary rejects the previous choice. If the scenario appears again,
            // its Back leads to the picker. Going forward would reopen the rejected summary.
            self.evolution = None;
            self.scenario = None;
            self.no_evolution_choice = false;
            return tap(point, "skip skill evolution");
        }
        // The pages after the choice belong to it. Without one of its own, after a restart,
        // the script goes back and chooses.
        self.no_evolution_choice &= list.evolution_rows.is_empty() && list.evolution_stay.is_none();
        let none = BTreeSet::new();
        let sent = self.evolution.as_ref().and_then(|p| p.sent.as_ref())
            .or(self.no_evolution_choice.then_some(&none));
        if sent.is_none() && let Some(back) = list.evolution_back {
            return tap(back, "go back to the evolution choice");
        }
        if let Some(point) = list.evolution_go_on {
            let ticks = self.scenario
                .get_or_insert_with(|| super::scenario_evolution::Ticks::start(ctx.now_ms));
            return ticks.decide(list, point, ctx.now_ms);
        }
        if let Some((ids, point)) = &list.evolution_confirm {
            // The summary names the ticked ones of the scenario too, unless they lie below its edge.
            let ticked = self.scenario.as_mut().map_or(&none, |ticks| ticks.named_in(ids));
            if sent.is_none_or(|own| !own.is_subset(ids) || !ids.difference(own).all(|id| ticked.contains(id))) {
                let Some(back) = list.evolution_back.filter(|_| self.no_evolution_choice) else {
                    return wait("await matching evolution selection");
                };
                // Named after that page was read, it is a choice the player made by hand.
                self.no_evolution_choice = self.scenario.take().is_none();
                return tap(back, "go back to the scenario evolutions");
            }
            let all: BTreeSet<u32> = ids | ticked;
            return if all.is_empty() {
                tap(*point, "confirm that every skill stays gold")
            } else {
                spend(*point, ConsumableKind::PurchaseSkill, evolution_key(&all))
            };
        }
        let portfolio = self.evolution.get_or_insert_with(|| Portfolio::start(&ctx.game.identity, policy));
        if let Some(stay) = list.evolution_stay {
            // The game itself opens the way on only when every gold skill has its answer.
            let (action, last) = match (stay.select, stay.confirm) {
                (Some(point), _) => (tap(point, "keep the gold skill"), false),
                (None, Some(point)) => (tap(point, "confirm checked evolution"), true),
                (None, None) => return wait("await a choice for every gold skill"),
            };
            return portfolio.propose(ctx, BTreeSet::new(), BTreeSet::new(), action, last);
        }
        portfolio.observe(list);
        if !portfolio.started_at_top {
            portfolio.choice = None;
            return list.evolution_scroll_up.map_or_else(
                || wait("await verified evolution list top"),
                |swipe| swipe.intent("rewind evolution list to top"),
            );
        }
        if !portfolio.scanned_to_end && list.scroll.is_some() {
            return portfolio.scroll(list);
        }
        // Direct pickers can supply a complete choice without paginated row metadata.
        let (planned, checked, mut select) =
            if portfolio.candidates.is_empty() && !list.evolution.is_empty() {
                (
                    list.evolution.clone(),
                    list.evolution_checked.clone(),
                    list.evolution_select_tap,
                )
            } else {
                (portfolio.planned(), portfolio.checked.clone(), None)
            };
        let mut uncheck = None;
        for &(id, group, _, point) in &list.evolution_rows {
            // Selecting a radio button clears its neighbours. A tap on the selected one does nothing.
            let cleared_by_selection = || planned.iter().any(|id| {
                !checked.contains(id) && portfolio.candidates.get(id).is_some_and(|c| group > 0 && c.0 == group)
            });
            match (planned.contains(&id), checked.contains(&id)) {
                (true, false) => select.get_or_insert(point),
                (false, true) if !cleared_by_selection() => uncheck.get_or_insert(point),
                _ => continue,
            };
        }
        let (action, final_selection) = if let Some(point) = uncheck {
            (tap(point, "uncheck extra evolution option"), false)
        } else if let Some(point) = select {
            // A single-row picker can open its exact modal directly. Multi-page
            // checkbox taps always need a fresh observation before confirmation.
            (
                tap(point, "select planned evolution"),
                list.evolution_select_tap.is_some()
                    && portfolio.scanned_to_end
                    && planned.len() == 1
                    && checked.is_empty(),
            )
        } else if !portfolio.scanned_to_end || checked != planned {
            return portfolio.scroll(list);
        } else if !planned.is_empty() {
            (
                navigate(
                    list.evolution_list_confirm
                        .or(ctx.flow_input.continue_button),
                    "confirm checked evolution",
                ),
                true,
            )
        } else if let Some(point) = list.evolution_skip {
            self.evolution = None;
            return tap(point, "skip skill evolution");
        } else {
            return wait("await planned evolution");
        };
        portfolio.propose(ctx, planned, checked, action, final_selection)
    }
}

#[cfg(test)]
mod tests;
