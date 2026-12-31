use super::advice::{FollowAdvice, FollowKind};
use super::{FollowMissing, FollowPhase, FollowStatus, GoalDue};
use crate::runtime_parity::state::RuntimeController;
use crate::vision_career::VisionCareerTracker;
use crate::{CommittedSnapshot, DecisionAdvice, ObservedControls, PartnerReferences};
use std::sync::Arc;
use uma_brain::{UafDecision, UafSolver, UafTurnInput};
use uma_core::{AppConfig, SceneId, SourceEpoch, UafAction, UafSportColor};
mod encounter;
#[derive(Debug, Default)]
pub(super) struct FollowTraining {
    cached: Option<Cached>,
    comparison: Option<crate::vision_uaf_reading::comparison::Comparison>,
    pub(super) missing_cards: Vec<uma_brain::uaf_input::MissingCard>,
    pub(super) raw: Vec<String>,
    board: Option<Board>,
    pub(super) portraits: super::board::Portraits,
    last_remaining: Option<u8>,
    plan: Option<SwapPlan>,
    /// Who the lobby gave this turn to. The training page does not show it.
    owner: Option<super::pages::Owner>,
    /// The fans a goal still needs are printed in the lobby only.
    goal_due: Option<GoalDue>,
    read: Option<Read>,
    pub(super) views: ([u8; 5], Option<usize>), // visit counts and last training
    pub(super) friend: Option<uma_brain::UafFriendState>,
}

/// The training on screen as it was last read.
#[derive(Debug)]
struct Read {
    slot: usize,
    detail: uma_vision::ObservedTileDetail,
    /// Two pictures agreed. It cannot change while it stays selected.
    certain: bool,
}

/// An advised consultation and the training that was chosen with it.
#[derive(Debug)]
struct SwapPlan {
    advice: FollowAdvice,
    /// A swap has been made. The training stays chosen, as in the automatic career.
    begun: bool,
    board: [Option<UafSportColor>; 5],
}

impl SwapPlan {
    fn of(decision: &UafDecision, advice: &FollowAdvice, input: &UafTurnInput) -> Option<Self> {
        matches!(decision.action, UafAction::Train { consultation, .. } if !consultation.atomic_steps().is_empty())
            .then(|| Self { advice: advice.clone(), begun: false, board: input.state.training_colors })
    }

    /// The board after `spent` swaps has to be the one the plan leads to.
    fn follows(&mut self, spent: u8, seen: [Option<UafSportColor>; 5]) -> bool {
        for _ in 0..spent {
            if self.advice.swaps.is_empty() {
                return false;
            }
            let swap = self.advice.swaps.remove(0);
            self.board = self.board.map(|c| if c == Some(swap.from) { Some(swap.to) } else { c });
        }
        if spent > 0 {
            self.begun = true;
            // The numbers were those before the swap.
            self.advice.reasons.retain(|r| matches!(r.code.as_str(), "friendship" | "linked" | "heat" | "history_comparison"));
            self.advice.reasons.push(super::advice::reason("chosen_with_swap", None));
            self.advice.options.clear();
        }
        if self.advice.swaps.is_empty() {
            self.advice.kind = FollowKind::Train;
        }
        self.board.iter().zip(seen).all(|(plan, seen)| seen.is_none() || *plan == seen)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Board {
    instance: String,
    epoch: SourceEpoch,
    run: String,
    turn: u16,
}

#[derive(Debug)]
struct Cached {
    input: UafTurnInput,
    objective_hash: String,
    solver: Arc<UafSolver>,
    decision: Result<UafDecision, String>,
}

impl FollowTraining {
    pub(super) fn collect(
        &mut self,
        tracker: &mut VisionCareerTracker,
        scene: SceneId,
        controls: &ObservedControls,
        refs: PartnerReferences<'_>,
    ) {
        let Some(b) = tracker.bundle.as_ref() else { return };
        if self.board.as_ref().is_none_or(|scope| {
            scope.instance != b.instance_id
                || scope.epoch != b.source_epoch
                || scope.run != b.run_id
                || scope.turn != b.turn
        }) {
            self.board = Some(Board {
                instance: b.instance_id.clone(),
                epoch: b.source_epoch,
                run: b.run_id.clone(),
                turn: b.turn,
            });
            self.cached = None;
            self.comparison = None;
            self.last_remaining = None;
            self.plan = None;
            self.portraits = Default::default();
            (self.owner, self.goal_due) = (None, None);
            self.read = None;
            self.views = Default::default();
        }
        if scene == SceneId::UafConsultation {
            // A preview can be cancelled or applied. Collect the resulting colors and tiles
            // from the board, never from the proposed swap or the projected remaining count.
            return;
        }
        // Only the trainings show whether a lower count goes with changed cards.
        if scene == SceneId::Training && let Some(now) = tracker.uaf.history.consultations_remaining {
            if let Some(spent) = self
                .last_remaining
                .and_then(|old| old.checked_sub(now))
                .filter(|&n| n > 0)
            {
                tracker.uaf.history.consulted_steps_this_turn = tracker
                    .uaf
                    .history
                    .consulted_steps_this_turn
                    .saturating_add(spent);
                self.cached = None;
                self.views = Default::default();
                let seen = tracker.uaf.history.training_colors;
                self.plan = self.plan.take().and_then(|mut plan| plan.follows(spent, seen).then_some(plan));
            } else if controls.uaf.training.as_ref().is_some_and(|t| t.consultations_remaining.is_some())
                && self.last_remaining == Some(now)
            {
                let seen = tracker.uaf.history.training_colors;
                self.plan = self.plan.take().and_then(|mut plan| plan.follows(0, seen).then_some(plan));
            } else if self.last_remaining.is_some_and(|old| old < now) {
                self.plan = None;
            }
            self.last_remaining = Some(now);
        }
        if scene == SceneId::Training {
            self.observe_slot(tracker, controls, refs);
            tracker.read_previous_turn(refs.cards);
            let b = tracker.bundle.as_mut().expect("bound board");
            if b.uaf_state
                .as_ref()
                .is_none_or(|state| state.input_rev != b.input_rev)
            {
                b.uaf_state = Some(tracker.uaf.history.to_public_state(b.input_rev));
                tracker.uaf.observed_state.clone_from(&b.uaf_state);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe(
        &mut self,
        rt: &RuntimeController,
        game: &CommittedSnapshot,
        scene: SceneId,
        controls: &ObservedControls,
        cfg: &AppConfig,
        solver: Option<&Arc<UafSolver>>,
        owner: Option<super::pages::Owner>,
    ) -> (FollowStatus, Option<DecisionAdvice>) {
        self.missing_cards.clear();
        self.raw.clear();
        let tracker = &rt.vision_tracker;
        let mut status = FollowStatus::default();
        // Pages opened from the lobby to read a value of this turn.
        let reads_the_turn = tracker.bundle.is_some() && (scene == SceneId::UafSportOverview
            || scene == SceneId::SystemModal && (controls.formation_summary || controls.trainee_status.is_some()));
        let doubted = tracker.uaf.career_doubted;
        if doubted {
            // Nothing on record is known to belong to this career.
            (self.plan, self.cached, self.comparison, self.owner, self.goal_due) = (None, None, None, None, None);
        }
        if scene == SceneId::UafConsultation {
            status.turn = game.valid_turn();
            self.consultation(controls, &mut status);
            return (status, None);
        }
        let turn_page = reads_the_turn || matches!(scene, SceneId::Training | SceneId::CultivationLobby);
        if doubted && turn_page {
            let mut needs = crate::vision_uaf_reading::ReadingNeeds::default();
            needs.formation(tracker, rt.card_db.as_ref());
            (self.raw, status.missing) = (needs.raw, needs.items);
            (status.phase, status.turn) = (FollowPhase::Collecting, game.valid_turn());
            return (status, None);
        }
        if !turn_page {
            let mut needs = crate::vision_uaf_reading::ReadingNeeds::default();
            self.missing_cards = needs.formation(tracker, rt.card_db.as_ref());
            if matches!(scene, SceneId::PrepConfirm | SceneId::PrepDeck)
                || controls.formation_summary
                || controls.trainee_status.is_some()
                || controls.observed_uma_id.is_some()
                || controls.deck_slots.is_some()
            {
                self.raw = needs.raw;
                status.missing = needs.items;
            }
            return (status, None);
        }
        if tracker.turn_bundle(game).is_none() || tracker.is_pending_rewind() || !game.fresh || game.valid_turn().is_none() {
            status.phase = FollowPhase::Collecting;
            self.raw.push("turn".into());
            status.missing.push(FollowMissing::new("turn_date", None, true));
            self.cached = None;
            return (status, None);
        }
        status.phase = FollowPhase::Collecting;
        status.turn = Some(game.turn);
        // The lobby shows all of it anew. The trainings do not.
        self.owner = owner.or(self.owner.take().filter(|_| scene != SceneId::CultivationLobby));
        if let Some(owner) = &self.owner {
            // No training is compared on a turn that is already given away.
            status.phase = FollowPhase::Ready;
            status.advice = Some(FollowAdvice::of_owner(owner));
            return (status, None);
        }
        let bundle = tracker.bundle.as_ref().expect("matched career board");
        let left = tracker.uaf.history.consultations_remaining;
        if scene == SceneId::CultivationLobby && self.plan.is_some() && left < self.last_remaining && left.is_some() {
            // A swap made from the lobby. The cards are only shown with the trainings.
            status.next = super::advice::step("open_training", None);
            return (status, None);
        }
        if let Some(plan) = self.plan.as_ref().filter(|plan| plan.begun
            && plan.advice.slot.is_some_and(|slot| bundle.target_mask & (1 << slot) != 0))
        {
            status.phase = FollowPhase::Ready;
            status.advice = Some(plan.advice.clone());
            return (status, None);
        }
        let catalog = rt.catalog.as_deref();
        let races = &cfg.races;
        let profile = crate::vision_career_uaf::UafProfile {
            trainee_id: None,
            goal: Some(&cfg.skill_prefs),
        };
        let (input, mut needs) = tracker
            .assemble_uaf_input(races, catalog, rt.card_db.as_ref(), profile)
            .expect("matched career board");
        self.missing_cards.clone_from(&input.missing_cards);
        self.friend = Some(input.friend.clone());
        if solver.is_none_or(|s| !s.has_model()) {
            needs.model_failure("uaf_solver_model_unattached");
        }
        if !rt.aptitudes.complete(&game.identity) {
            needs.need("aptitudes", "aptitudes", None, false);
        }
        let advice = if !needs.complete() {
            self.cached = None;
            self.compare_history(rt, &input, cfg, solver, &mut needs, &mut status);
            None
        } else {
            self.comparison = None;
            let solver = solver.expect("model available");
            let dates = uma_brain::resolve_planned_race_turns(races, game.scenario, catalog);
            let spec = uma_brain::compile_objective_with_races(&cfg.training, &dates);
            let known = self.cached.as_ref().is_some_and(|c| {
                c.input == input && c.objective_hash == spec.objective_hash && Arc::ptr_eq(&c.solver, solver)
            });
            status.phase = if known || {
                let decision = solver.solve_nn(&input, &spec);
                self.answered(Cached { input, objective_hash: spec.objective_hash, solver: Arc::clone(solver), decision })
            } { FollowPhase::Ready } else { FollowPhase::Searching };
            match self.cached.as_ref().map(|c| (&c.input, &c.decision)) {
                None => None,
                Some((input, Ok(decision))) => {
                    let advice = FollowAdvice::of_decision(decision, input);
                    self.plan = SwapPlan::of(decision, &advice, input);
                    status.advice = Some(advice);
                    Some(crate::advice::uaf_summary(
                        &game.identity,
                        bundle.input_rev,
                        decision,
                    ))
                }
                Some((_, Err(reason))) => {
                    status.phase = FollowPhase::Collecting;
                    needs.model_failure(reason);
                    None
                }
            }
        };
        self.raw = needs.raw;
        status.missing = needs.items;
        (status, advice)
    }

    pub(super) fn record_forecast(&self, tracker: &mut VisionCareerTracker) {
        if let Some(Cached { input, objective_hash, decision: Ok(decision), .. }) = &self.cached {
            tracker.forecast(input, objective_hash, decision);
        }
    }

    /// Whether the search has answered. Until then the same cards keep the advice they had,
    /// because one number that is read differently seldom changes it.
    fn answered(&mut self, asked: Cached) -> bool {
        // A search that fell silent is started anew by the next picture. It has had its time by then.
        let answered = !asked.decision.as_ref().is_err_and(|reason| matches!(reason.as_str(),
            uma_brain::UAF_SEARCH_PENDING | "uaf_search_no_answer" | "uaf_search_timeout"));
        let cards = |c: &Cached| (c.input.state.training_colors, c.input.state.consultations_remaining);
        if answered || self.cached.as_ref().is_some_and(|old| old.decision.is_err() || cards(old) != cards(&asked)) {
            self.cached = answered.then_some(asked);
        }
        answered
    }

    /// The goal to remind the player of on the two pages where a turn is chosen.
    pub(super) fn goal_due(&mut self, scene: SceneId, seen: Option<GoalDue>) -> Option<GoalDue> {
        match scene {
            SceneId::CultivationLobby => self.goal_due = seen,
            SceneId::Training => self.goal_due = seen.or(self.goal_due),
            _ => return None,
        }
        self.goal_due
    }

    /// The game leaves nothing but the race of a goal today.
    pub(super) fn race_day(&self) -> bool {
        matches!(self.owner, Some((FollowKind::Race, _)))
    }

    /// The turn was judged and going out came first.
    pub(super) fn goes_out(&self) -> bool {
        self.cached.as_ref().and_then(|c| c.decision.as_ref().ok())
            .is_some_and(|decision| decision.action == UafAction::Outing)
    }

    /// The window shows a choice of colours, but not what it is good for.
    fn consultation(&self, controls: &ObservedControls, status: &mut FollowStatus) {
        let Some(page) = controls.uaf.consultation.as_ref().filter(|page| page.modal_visible) else { return };
        status.phase = FollowPhase::Ready;
        let Some(plan) = self.plan.as_ref().filter(|plan| !plan.advice.swaps.is_empty()) else {
            // Without a decision for this board nothing speaks for or against a swap.
            if self.cached.is_some() || self.plan.is_some() || self.owner.is_some() {
                status.advice = Some(FollowAdvice::new(FollowKind::Close).because("no_consultation", None));
            } else {
                status.phase = FollowPhase::Collecting;
            }
            status.next = super::advice::step("close_page", None);
            return;
        };
        let swap = plan.advice.swaps[0];
        let after = plan.board.map(|c| if c == Some(swap.from) { Some(swap.to) } else { c });
        let picked = !page.no_selection && page.after_board == after;
        status.advice = Some(plan.advice.clone());
        status.next = super::advice::step(match (picked, page.is_confirm_submodal) {
            (true, _) => "confirm_swap",
            (false, true) => "cancel_swap",
            (false, false) => "select_swap",
        }, None);
    }
}

impl FollowTraining {
    fn observe_slot(&mut self, tracker: &mut VisionCareerTracker, controls: &ObservedControls, refs: PartnerReferences<'_>) {
        let Some(slot) = controls.selected_training.and_then(|s| usize::try_from(s).ok()).filter(|&s| s < 5) else { return };
        if self.views.1.replace(slot) != Some(slot) {
            self.views.0[slot] = self.views.0[slot].saturating_add(1);
        }
        let kept = |tracker: &VisionCareerTracker| tracker.bundle.as_ref()
            .filter(|b| b.swept_mask & (1 << slot) != 0).and_then(|b| b.tiles[slot].clone());
        let last = self.read.take().filter(|read| read.slot == slot && kept(tracker).is_some());
        let certain = last.as_ref().is_some_and(|read| read.certain);
        let groups = refs.groups(&tracker.deck_slots);
        if certain && last.as_ref().is_some_and(|read| whole(&read.detail, &groups)) {
            self.read = last;
            return;
        }
        store_slot(tracker, controls, refs, slot, certain);
        self.read = kept(tracker).map(|detail| Read {
            slot, certain: certain || last.is_some_and(|read| alike(&read.detail, &detail)),
            detail,
        });
        if self.read.as_ref().is_some_and(|read| read.certain) {
            tracker.doubt_partners(slot, refs);
        }
    }
}

/// The vitality bar pulses, marks jump and rings fade in, so these can be hidden for a while.
fn whole(detail: &uma_vision::ObservedTileDetail, groups: &[Option<bool>; 6]) -> bool {
    detail.vital_delta_pct.is_some() && detail.partners.iter().all(|p| {
        p.bond_pct.is_some() && match (p.deck_slot, p.npc_slot) {
            (Some(s), None) => groups[s] != Some(true) || p.is_rainbow.is_some(),
            (None, Some(_)) => true,
            _ => false,
        }
    })
}

/// Everything the model is given about a training.
fn alike(a: &uma_vision::ObservedTileDetail, b: &uma_vision::ObservedTileDetail) -> bool {
    let people = |detail: &uma_vision::ObservedTileDetail| detail.partners.iter()
        .map(|p| (p.deck_slot, p.npc_slot, p.bond_pct, p.has_hint, p.is_rainbow)).collect::<Vec<_>>();
    (a.stat_gains, a.skill_pt_gain, a.fail_rate, a.facility_level) == (b.stat_gains, b.skill_pt_gain, b.fail_rate, b.facility_level)
        && people(a) == people(b)
}

/// What is `certain` stays as it is, and only what was hidden then is added.
fn store_slot(tracker: &mut VisionCareerTracker, controls: &ObservedControls, refs: PartnerReferences<'_>, slot: usize, certain: bool) {
    let Some(b) = tracker.bundle.as_mut() else {
        return;
    };
    if b.target_mask & (1 << slot) == 0 {
        return;
    }
    let Some(detail) = controls
        .selected_tile_detail
        .as_ref()
        .filter(|d| d.slot == slot)
    else {
        return;
    };
    // One picture hides a number under an effect, the next one another.
    let detail = &match &b.tiles[slot] {
        Some(old) => completed(old, detail, certain),
        None => detail.clone(),
    };
    if crate::vision_assemble::tile_rewards(detail).is_some() {
        tracker.record_swept_tile(
            slot,
            detail.clone(),
            controls.trainings[slot].as_ref(),
            refs,
        );
    } else if b.tiles[slot].as_ref() != Some(detail)
        && (b.swept_mask & (1 << slot) == 0
            || b.tiles[slot].as_ref().is_some_and(|old| {
                old.stat_gains
                    .iter()
                    .zip(detail.stat_gains)
                    .any(|(&a, b)| differs(a, b))
                    || differs(old.skill_pt_gain, detail.skill_pt_gain)
                    || differs(old.fail_rate, detail.fail_rate)
                    || differs(old.vital_delta_pct, detail.vital_delta_pct)
            }))
    {
        b.swept_mask &= !(1 << slot);
        b.sweep_complete = false;
        b.rule_tiles[slot] = None;
        b.tiles[slot] = Some(detail.clone());
        b.input_rev += 1;
    }
}

/// Prefer a confirmed reading, but take fresh portrait evidence for anyone still unnamed.
fn completed(
    previous: &uma_vision::ObservedTileDetail, fresh: &uma_vision::ObservedTileDetail, certain: bool,
) -> uma_vision::ObservedTileDetail {
    let (old, new) = if certain { (fresh, previous) } else { (previous, fresh) };
    let mut whole = new.clone();
    let contradicts = old.stat_gains.iter().zip(new.stat_gains).any(|(&a, b)| differs(a, b))
        || differs(old.skill_pt_gain, new.skill_pt_gain)
        || differs(old.fail_rate, new.fail_rate)
        || old.partners.len() != new.partners.len();
    if !contradicts {
        for (gain, known) in whole.stat_gains.iter_mut().zip(old.stat_gains) {
            *gain = gain.or(known);
        }
        whole.skill_pt_gain = new.skill_pt_gain.or(old.skill_pt_gain);
        whole.fail_rate = new.fail_rate.or(old.fail_rate);
        whole.facility_level = new.facility_level.or(old.facility_level);
        whole.vital_delta_pct = new.vital_delta_pct.or(old.vital_delta_pct);
        // The hint mark of the next person jumps over a bond. Nobody moves while the turn lasts.
        for (person, known) in whole.partners.iter_mut().zip(&old.partners) {
            let bond = person.bond_pct.or(known.bond_pct);
            let low = person.low_bond.or(known.low_bond);
            let ring = person.ring.or(known.ring);
            if certain && person.deck_slot.is_none() && person.npc_slot.is_none() {
                *person = known.clone();
            }
            (person.bond_pct, person.low_bond, person.ring) = (bond, low, ring);
        }
    }
    whole
}

fn differs<T: PartialEq>(previous: Option<T>, observed: Option<T>) -> bool {
    previous.zip(observed).is_some_and(|(a, b)| a != b)
}

#[cfg(test)]
mod tests;
