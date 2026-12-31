use crate::runtime_loop::unix_now_ms;
use crate::runtime_resources::{RuntimeReadiness, SkillPlanSummary};
use crate::{
    DailyRunner, DailyTaskProgress, BatchPolicy, ScenarioRouter, StallReport, Watchdog,
};
use std::{path::PathBuf, sync::Arc};
use uma_brain::GameCatalog;
use uma_core::{ActionIntent, AppConfig, Frame, SceneId, ServerRegion, ViewportMapper};
use uma_vision::{OcrEngine, SceneRecognizer, ScreenSnapshot};

pub(crate) fn region_offset_minutes(region: ServerRegion) -> i64 {
    match region {
        ServerRegion::Jp => 9 * 60,
        ServerRegion::Cn | ServerRegion::Tw => 8 * 60,
    }
}

pub(crate) use super::receipts::matching_receipt_with_uaf;
#[cfg(test)]
pub(crate) fn matching_receipt(
    tx: &crate::ConsumableTx, d: Option<&crate::DailyObservation<'_>>, f: &crate::FlowInput<'_>,
    c: &crate::ObservedControls, g: &crate::CommittedSnapshot, s: &ScreenSnapshot,
) -> Option<String> { matching_receipt_with_uaf(tx, d, f, c, g, s, None).map(|(_, note)| note) }

mod operations;
pub(crate) use operations::OpsFrame;
mod continuation;
pub(crate) use continuation::SESSION_OWNER_PREFIX;
#[cfg(test)]
pub(crate) use continuation::daily_store_owner;

pub(crate) const AUTH_HOLD_SUBPAGE: u16 = 0xF800 + uma_vision::universal_modal::AUTH_HOLD_TAG;

pub(crate) struct VisionProposalInput<'a> {
    pub prev_game: Option<&'a crate::CommittedSnapshot>,
    pub epoch: uma_core::SourceEpoch,
    pub run_id: &'a str,
    pub input_rev: u64,
    pub scenario: uma_core::ScenarioKind,
    pub scene: SceneId,
    pub hud: Option<&'a uma_vision::VisionTurnObservation>,
    pub locked_vital: Option<u16>,
    pub observed_illness: Option<bool>,
    pub conversion_ready: bool,
}

pub(crate) use crate::committer::VisionObservationValidity;

pub(crate) fn vision_observation_validity(snap: &crate::CommittedSnapshot) -> Option<VisionObservationValidity> {
    snap.observed_validity()
}

pub(crate) fn vision_state_proposal(v: VisionProposalInput<'_>) -> Option<crate::StateProposal> {
    let max_turn = v.scenario.max_turn();
    let prev = v.prev_game.filter(|g| {
        g.source == uma_core::StateSource::Vision
            && g.identity.run_id == v.run_id
            && g.identity.source_epoch == v.epoch
    });
    let pv = prev.and_then(vision_observation_validity).unwrap_or_default();
    let prev_turn = prev.filter(|_| pv.turn).map(|g| g.turn);
    let hud_turn = v.hud.and_then(|h| h.turn).filter(|&t| (1..=max_turn).contains(&t));
    let carry = (hud_turn.is_none() || prev_turn == hud_turn).then_some(prev).flatten();
    let stats = std::array::from_fn(|i| {
        v.hud.and_then(|h| h.five_status[i])
            .or_else(|| carry.filter(|_| pv.five_status[i]).map(|g| g.five_status[i]))
    });
    let live_vital = v.hud.and_then(|h| h.vital_pct)
        .filter(|val| val.is_finite() && (0.0..=100.0).contains(val))
        .map(|val| val.round() as u16);
    let prev_vital = carry.filter(|_| pv.vital).map(|g| g.vital);
    let vital = if v.scene == SceneId::Training {
        v.locked_vital.or(prev_vital)
    } else {
        live_vital.or(v.locked_vital).or(prev_vital)
    };
    let turn = hud_turn.or(prev_turn);
    let mood = v.hud.and_then(|h| h.mood).filter(|m| (1..=5).contains(m))
        .or_else(|| carry.filter(|_| pv.mood).map(|g| g.mood));
    let skill_pt = v.hud.and_then(|h| h.skill_pt)
        .or_else(|| carry.filter(|_| pv.skill_pt).map(|g| g.skill_pt));
    let illness = v.observed_illness.or_else(|| carry.filter(|_| pv.illness).map(|g| g.has_illness));
    let validity = VisionObservationValidity {
        five_status: stats.map(|s| s.is_some()), vital: vital.is_some(), mood: mood.is_some(),
        turn: turn.is_some(), skill_pt: skill_pt.is_some(), illness: illness.is_some(),
    };
    let prop = crate::StateProposal {
        run_id: v.run_id.to_owned(), source: uma_core::StateSource::Vision,
        source_epoch: v.epoch, scenario: v.scenario, scene: v.scene,
        turn: turn.unwrap_or(0), max_turn, input_rev: v.input_rev, vital: vital.unwrap_or(0), mood: mood.unwrap_or(0),
        skill_pt: skill_pt.unwrap_or(0), five_status: stats.map(|s| s.unwrap_or(0)),
        has_illness: illness.unwrap_or(false), conversion_phase: validity.format_phase(v.scene),
        conversion_ready: v.conversion_ready && validity.is_complete(), validity: Some(validity),
    };
    let changed = v.prev_game.is_none_or(|g| {
        !g.fresh || g.source != prop.source || g.identity.run_id != prop.run_id
            || g.scenario != prop.scenario || g.scene != prop.scene || g.turn != prop.turn
            || g.input_rev != prop.input_rev
            || g.vital != prop.vital || g.mood != prop.mood || g.skill_pt != prop.skill_pt
            || g.five_status != prop.five_status || g.has_illness != prop.has_illness
            || g.conversion_phase != prop.conversion_phase
            || g.conversion_ready != prop.conversion_ready
            || g.validity != prop.validity
    });
    changed.then_some(prop)
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RuntimeViews {
    pub follow: Option<crate::follow::FollowStatus>,
    pub follow_advice: Option<crate::DecisionAdvice>,
    pub latest_skill_plan: Option<SkillPlanSummary>,
    pub latest_factor_choice: Option<crate::FactorChoice>,
    pub latest_flow_intent: Option<ActionIntent>,
    pub waiting: Option<&'static str>,
    pub daily_progress: Vec<DailyTaskProgress>,
    pub watchdog_stall: Option<StallReport>,
    pub active_tool: Option<String>,
    pub ops_decision: Option<String>,
    pub club_audit_report: Option<Arc<crate::ClubAuditReport>>,
    pub veteran_candidates: crate::VeteranCandidatePage,
    pub sidecars_ready: RuntimeReadiness,
    pub vision_parity: Option<crate::VisionParityStatus>,
}

pub(crate) use recognition::CachedOcrFrame;

#[path = "handoff.rs"]
mod handoff;

pub(crate) struct RuntimeController {
    pub follow: Option<crate::follow::FollowSession>,
    pub handoff: handoff::Handoff,
    pub router: ScenarioRouter,
    pub daily: Option<DailyRunner>,
    pub standalone: Option<crate::StandaloneFlow>,
    pub ops: crate::OpsPolicyState,
    pub tz_offset_minutes: i64,
    pub daily_layouts: Option<Vec<crate::DailyTaskKind>>,
    pub detached_daily: Option<DailyRunner>,
    pub daily_usage_loaded: bool,
    pub persistence_error: Option<String>,
    pub daily_store: Option<super::daily_persistence::DailyStore>,
    /// A reset from before the saved progress was opened.
    pub forget_daily_progress: bool,
    pub account_id: Option<String>,
    /// Failed account check from a page seen while no automation was running.
    pub account_error: Option<String>,
    pub notices: operations::Notices,
    pub post_run: crate::parity_ops::ops_scheduler::post_run::PostRunState,
    pub boundary_seq: u64,
    pub scene_recognizer: SceneRecognizer,
    pub stability_regions: std::collections::HashMap<SceneId, Vec<uma_vision::AnchoredRegion>>,
    pub ocr: Option<OcrEngine>,
    pub burst: crate::runtime_loop::burst::Burst,
    pub chosen: Option<crate::runtime_loop::confirm::Chosen>,
    pub cached_ocr_frame: Option<CachedOcrFrame>,
    #[cfg(test)]
    pub ocr_requests: usize,
    pub catalog: Option<Arc<GameCatalog>>,
    pub card_db: Option<uma_brain::CardDatabase>,
    pub partner_index: Option<Arc<uma_vision::CardSignatureIndex>>,
    pub uaf_layout: Option<Arc<uma_vision::UafRoiLayout>>,
    pub uaf_lexicon: Option<Arc<uma_vision::UafLexicon>>,
    pub skill_models: Option<Arc<uma_brain::BreederPriors>>,
    pub active_scenario: uma_core::ScenarioKind,
    pub config_path: Option<PathBuf>,
    /// Why text recognition is not there, once the program has tried to start it.
    pub text_recognition_missing: Option<String>,
    /// Why the chosen network is not there, once the program has tried to load it.
    pub uaf_model_missing: Option<String>,
    pub vision_tracker: crate::vision_career::VisionCareerTracker,
    pub vision_sweeper: crate::vision_sweep::VisionTrainingSweeper,
    pub vision_skill_shop: crate::vision_skill_shop::VisionSkillShopController,
    pub aptitudes: crate::vision_aptitudes::AptitudeTracker,
    pub aptitude_peek_gate: crate::vision_aptitudes::AptitudePeekGate,
    pub post_career_run_id: Option<String>,
    pub(crate) skill_stop: crate::runtime_loop::SkillStop,
    pub vision_factor_carousel: crate::vision_factor::VisionFactorCarouselController,
    pub lost_taps: super::receipts::LostTaps,
    pub pre_race_visits: crate::scenarios::PreRaceSkillVisits,
    pub vision_race: crate::vision_race::VisionRaceController,
    /// The parent list on screen. Its filter covers the tabs that say which one it is.
    pub legacy_list: Option<crate::scenarios::LegacyList>,
    pub recovery: crate::runtime_loop::recovery::RecoveryMonitor,
    pub last_known_scene: Option<SceneId>,
    pub untitled_event: crate::runtime_loop::pre_career::UntitledEvent,
    pub playback: crate::career_playback::CareerPlaybackController,
    pub universal_close_streak: u8,
    pub universal_loading: bool,
    pub parity: crate::runtime_loop::RuntimeParityState,
}

mod recognition;
mod official_pages;

impl RuntimeController {
    pub(crate) fn on_transaction_reviewed(
        &mut self, tx: &crate::ConsumableTx, completed: bool,
    ) {
        use uma_core::ConsumableKind::*;
        let key = tx.action_key.as_str();
        self.vision_tracker.record_receipt(tx.kind, key, completed);
        match tx.kind {
            PurchaseSkill => self.vision_skill_shop.review_purchase(key, completed, self.catalog.as_deref()),
            UseAlarmClock => self.vision_tracker.review_alarm(key, completed),
            CommitTraining if !completed => {
                self.vision_tracker.uaf.history.pending_action = None;
            }
            UseScenarioItem if self.router.uaf.active.as_ref().is_some_and(|step| step.action_key == key) => {
                self.router.uaf.active = None;
            }
            _ => {}
        }
        self.invalidate_selections();
    }

    pub(crate) fn on_sighted(&mut self, receipt: &super::receipts::ReconciledTx) {
        self.ops.note_online();
        self.vision_tracker.record_receipt(
            receipt.kind, &receipt.action_key, receipt.sighted != Some(super::receipts::Sighted::NotApplied),
        );
        let Some(seen) = receipt.sighted else {
            // A verified skill purchase, reroll or swap advances the same turn.
            // A clock can be accounted for on return without proof of a replay.
            use uma_core::ConsumableKind::{PurchaseSkill, RerollFactor};
            if matches!(receipt.kind, PurchaseSkill | RerollFactor) || receipt.uaf_consult_key.is_some() {
                self.recovery.note_progress();
            }
            return;
        };
        if receipt.kind == uma_core::ConsumableKind::UseScenarioItem {
            // The live board and count decide whether another swap is wanted.
            self.router.uaf.active = None;
            self.router.uaf.clear_uncommitted();
            if seen == super::receipts::Sighted::TurnOver {
                let swapped = crate::scenarios::uaf::parse_uaf_consult_key(&receipt.action_key).map(|key| key.1);
                if self.vision_tracker.bundle.as_ref().is_some_and(|b| Some(b.turn) == swapped) {
                    self.vision_tracker.uaf.history.consulted_steps_this_turn += 1;
                }
                // The swap changed the board, so what was read before it is void.
                self.vision_tracker.on_uaf_handoff(true);
                self.vision_sweeper.reset();
            }
        } else if receipt.kind == uma_core::ConsumableKind::CommitTraining
            && seen == super::receipts::Sighted::NotApplied
        {
            self.vision_tracker.uaf.history.pending_action = None;
        } else if receipt.kind == uma_core::ConsumableKind::UseAlarmClock {
            self.vision_tracker.review_alarm(&receipt.action_key, false);
        }
    }

    pub(crate) fn observe_page(
        &mut self, screen: &ScreenSnapshot, official: Option<&uma_vision::official_auto::OfficialPage>, now_ms: u64,
    ) {
        if screen.stable {
            self.router.official_auto_mut().observe(screen.scene, official, now_ms);
        }
        // However the game got to its title, the page of every unspent choice is gone.
        if screen.stable && screen.scene == SceneId::TitleStart {
            self.router.clear_uncommitted();
            self.vision_factor_carousel.reset();
        }
    }

    pub(crate) fn on_untrusted_handoff(&mut self, clear_post_career: bool) {
        self.reset_scene_history();
        self.recovery.drop_emulator_restart();
        self.legacy_list = None;
        self.aptitudes.clear_on_handoff();
        self.aptitude_peek_gate = Default::default();
        if clear_post_career {
            self.post_career_run_id = None;
        }
    }

    pub(crate) fn invalidate_selections(&mut self) {
        self.handoff.advance();
        self.burst.cancel();
        self.chosen = None;
        self.reset_scene_history();
        self.recovery.reset_freeze();
        self.vision_tracker.on_uaf_handoff(self.router.uaf.has_pending());
        self.vision_tracker.on_alarm_handoff();
        self.vision_race.clear_uncommitted();
        self.router.clear_uncommitted();
        self.vision_factor_carousel.reset();
        self.vision_skill_shop.clear_uncommitted();
    }

    pub fn from_config(cfg: &AppConfig) -> Self {
        let policy = BatchPolicy {
            max_runs: cfg.policy.max_runs,
        };
        Self {
            handoff: Default::default(),
            router: ScenarioRouter::new(
                policy,
                Watchdog::new(5_000, 20_000, 60_000, unix_now_ms()),
            ),
            daily: None,
            follow: None,
            standalone: None,
            daily_layouts: None,
            detached_daily: None,
            daily_usage_loaded: false,
            persistence_error: None,
            daily_store: None,
            forget_daily_progress: false,
            account_id: None,
            account_error: None,
            notices: operations::Notices::new(cfg.ops.notifications.clone()),
            post_run: Default::default(),
            boundary_seq: 0,
            ops: crate::OpsPolicyState::new(&cfg.ops, unix_now_ms()),
            tz_offset_minutes: region_offset_minutes(uma_core::ServerRegion::Cn),
            scene_recognizer: SceneRecognizer::default(),
            stability_regions: Default::default(),
            ocr: None,
            burst: Default::default(),
            chosen: None,
            cached_ocr_frame: None,
            #[cfg(test)]
            ocr_requests: 0,
            catalog: None,
            card_db: None,
            partner_index: None,
            uaf_layout: None,
            uaf_lexicon: None,
            skill_models: None,
            active_scenario: uma_core::ScenarioKind::Uaf,
            config_path: None,
            text_recognition_missing: None,
            uaf_model_missing: None,
            vision_tracker: Default::default(),
            vision_sweeper: Default::default(),
            vision_skill_shop: Default::default(),
            aptitudes: Default::default(),
            aptitude_peek_gate: Default::default(),
            post_career_run_id: None,
            skill_stop: Default::default(),
            vision_factor_carousel: Default::default(),
            lost_taps: Default::default(),
            pre_race_visits: Default::default(),
            vision_race: Default::default(),
            legacy_list: None,
            recovery: Default::default(),
            last_known_scene: None,
            untitled_event: Default::default(),
            playback: Default::default(),
            universal_close_streak: 0,
            universal_loading: false,
            parity: crate::runtime_loop::RuntimeParityState::default(),
        }
    }
}
