//! Shared event-choice query construction and active-transaction receipt reconciliation.

use crate::runtime_parity::receipts::ReconciledTx;
use std::sync::{Mutex, RwLock};

use uma_core::{
    AppConfig, ConsumableKind, DevicePort, SceneId,
};
use uma_vision::ScreenSnapshot;

use crate::{
    ActionExecutor, CommittedSnapshot, DailyObservation, FlowInput, ObservedControls,
    StateCommitter,
};

/// The answers of an event are drawn a moment before its title. Counts the pictures
/// in between, which do not say which event it is.
#[derive(Debug, Default)]
pub(crate) struct UntitledEvent(u8);

impl UntitledEvent {
    /// Some titles are never read. After this many pictures the event is answered without.
    const LIMIT: u8 = 4;

    /// Every picture counts. A moving one names no page and changes nothing.
    pub(crate) fn observe(&mut self, scene: SceneId, controls: &ObservedControls) {
        let untitled = controls.event_title_ocr.is_none() && controls.choice_buttons.len() > 1;
        match scene {
            SceneId::Unknown => {}
            SceneId::EventChoice if untitled => self.0 = self.0.saturating_add(1),
            _ => self.0 = 0,
        }
    }

    pub(crate) fn title_due(&self) -> bool {
        (1..=Self::LIMIT).contains(&self.0)
    }
}

pub(crate) fn observed_event_decision(
    game: &CommittedSnapshot,
    screen_scene: SceneId,
    controls: &ObservedControls,
    catalog: Option<&uma_brain::GameCatalog>,
    tracker: &crate::vision_career::VisionCareerTracker,
    cfg: &AppConfig,
) -> Option<uma_brain::EventDecision> {
    use uma_brain::event_advisor::{ObservedEvent, RaceResult};

    if screen_scene != SceneId::EventChoice {
        return None;
    }
    let turn = game.valid_turn();
    let mut curated: std::collections::BTreeSet<u32> =
        cfg.skill_prefs.wished_skills().collect();
    if let Some(stage) = turn
        .and_then(|t| {
            cfg.skill_prefs
                .staged_budgets
                .iter()
                .find(|s| (s.min_turn..=s.max_turn).contains(&t))
        })
        .or_else(|| cfg.skill_prefs.staged_budgets.iter().max_by_key(|s| s.max_turn))
    {
        curated.extend(stage.allowed_skill_tiers.iter().flatten().copied());
    }
    let confirmed = tracker.uma_id.and_then(|id| u32::try_from(id).ok());
    let max_vital = controls.max_vital_reading().or(tracker.max_vital);
    let query = uma_brain::EventQuery {
        event_id: None,
        title_ocr: controls.event_title_ocr.clone(),
        choice_texts: controls.choice_texts.clone(),
        available_choices: controls.choice_buttons.iter().map(|(id, _)| *id).collect(),
        scenario: Some(game.scenario),
        // What the settings name says nothing about the career on screen.
        trainee_id: controls.event_trainee.or(confirmed).or(cfg.prep.trainee_id),
        owner: controls.event_owner,
        // The committer and EventQuery.vital both use a 0..=100 energy percentage;
        // scoring converts to absolute points against max_vital where needed.
        vital: turn.and_then(|_| game.valid_vital()).filter(|&pct| pct <= 100),
        max_vital,
        mood: game.valid_mood(),
        turn,
        five_status: turn.and_then(|_| game.valid_five_status()),
        five_status_limit: controls.observed_caps.or_else(|| {
            let [Some(a), Some(b), Some(c), Some(d), Some(e)] = tracker.bundle.as_ref()?.caps else {
                return None;
            };
            Some([a, b, c, d, e])
        }),
        has_illness: turn.and_then(|_| game.valid_illness()),
        stat_targets: cfg.training.groups.first().map(|g| g.targets),
        stat_priorities: cfg.training.groups.first().map(|g| g.priorities),
        is_breeder: true,
        curated_skill_ids: curated.into_iter().collect(),
        banned_skill_ids: cfg.skill_prefs.banned_skill_ids.clone(),
    };
    // Treatment and fixed-title rules also apply before a catalog is loaded.
    static EMPTY: std::sync::LazyLock<uma_brain::GameCatalog> = std::sync::LazyLock::new(Default::default);
    Some(uma_brain::EventAdvisor::advise_observed(
        catalog.unwrap_or_else(|| std::sync::LazyLock::force(&EMPTY)),
        &query,
        &controls.choice_labels,
        &cfg.events,
        cfg.parity.event_reward_mode,
        ObservedEvent {
            row_count: controls.event_row_count,
            vitality_rules: cfg.events.vitality_rules,
            race_result: match controls.race.finish_rank {
                Some(1) => Some(RaceResult::Win),
                Some(2..) => Some(RaceResult::Placing),
                _ => None,
            },
        },
    ))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn reconcile_active_tx<D: DevicePort + ?Sized>(
    committer: &RwLock<StateCommitter>,
    executor: &Mutex<Option<ActionExecutor<D>>>,
    game: Option<&CommittedSnapshot>,
    screen: &ScreenSnapshot,
    daily_obs: Option<&DailyObservation<'_>>,
    flow_input: &FlowInput<'_>,
    controls: &ObservedControls,
    evidence: Option<crate::runtime_parity::receipts::TurnEvidence>,
    daily_runner_active: bool,
    current_region: uma_core::ServerRegion,
) -> (Option<ReconciledTx>, Option<crate::ConsumableTx>) {
    let authority = committer.read().expect("committer rwlock poisoned");
    let mut exec = executor.lock().expect("executor mutex poisoned");
    let Some(ex) = exec.as_mut() else {
        return (None, None);
    };
    let Some(active_tx) = ex.ledger().active().cloned() else {
        return (None, None);
    };
    if !screen.stable {
        return (None, Some(active_tx));
    }
    // An orphaned daily spend (after region switch or detached runner) cannot
    // update its originating checkpoint automatically; keep it for explicit review.
    if active_tx.action_key.starts_with("daily-")
        && (!daily_runner_active || ex.journal_region().is_some_and(|r| r != current_region))
    {
        return (None, Some(active_tx));
    }
    // Undated legacy alarms stay pending for operator reconciliation, even on
    // an otherwise unambiguous purchase success screen.
    let reconciled = if let Some(g) = game
        && let Some((receipt, rcpt)) = crate::runtime_parity::state::matching_receipt_with_uaf(
            &active_tx, daily_obs, flow_input, controls, g, screen, evidence,
        )
    {
        let visual_fallback = matches!(active_tx.kind, ConsumableKind::RerollFactor
            | ConsumableKind::UseStaminaItem | ConsumableKind::BuyShopItem
            | ConsumableKind::UseGachaTicket | ConsumableKind::UseAlarmClock)
            || receipt.uaf_consult_key.is_some()
            || active_tx.action_key.starts_with("larc-upgrade-")
            || active_tx.action_key.starts_with("mant-use-")
            || active_tx.action_key.starts_with("daily-parfait-")
            || (active_tx.kind == ConsumableKind::CommitTraining && active_tx.action_key.ends_with("-action-5"))
            || (active_tx.kind == ConsumableKind::PurchaseSkill
                && (active_tx.action_key.starts_with("vision-skill-buy-")
                    || active_tx.action_key.starts_with("evolve-")));
        let visual = |ex: &mut ActionExecutor<D>| ex.reconcile_visual(&authority, &g.identity, screen, active_tx.tx_id, &rcpt);
        let res = match ex.reconcile(&authority, &g.identity, active_tx.tx_id, &rcpt) {
                Err(crate::ExecutionError::UnverifiedReceipt) if visual_fallback => visual(ex),
            other => other,
        };
        res.ok().map(|_| receipt)
    } else {
        None
    };
    if reconciled.is_none() {
        ex.note_unanswered(screen);
    }
    let reconciled = reconciled.or_else(|| {
        let seen = ex.resumed_on_sight()
            .then(|| crate::runtime_parity::receipts::sighted(&active_tx, controls, screen.scene))??;
        let note = format!("resumed-{:?}-{seen:?}", screen.scene);
        ex.settle_on_sight(&authority, &game?.identity, active_tx.tx_id, &note).ok()?;
        Some(ReconciledTx::on_sight(&active_tx, seen))
    });
    let pending = reconciled.is_none().then_some(active_tx);
    (reconciled, pending)
}

#[cfg(test)]
#[path = "pre_career_tests.rs"]
mod pre_career_tests;
