//! Authoritative pure-vision session coordinator wiring StateCommitter, vision tracker, and solvers.

pub mod capture_loop;
mod art_pack;
pub use art_pack::{ArtPackSource, ArtPackState, ArtPackStatus};
mod control_error;
pub use control_error::ControlError;
mod career_playback;
pub mod committer;
pub mod daily_flow;
pub mod daily_parity;
pub mod daily_parity_state;
mod device_target;
mod download;
pub mod diagnostics;
pub mod executor;
pub mod frame_stream;
pub mod flow;
mod http_client;
pub mod follow;
pub mod ledger;
pub mod model_loader;
pub mod parity_ops;
mod advice;
pub mod runtime_loop;
pub mod runtime_observer;
pub mod runtime_parity;
pub use runtime_parity::*;
pub(crate) use runtime_parity::daily_persistence::AccountKey;
mod runtime_solve;
pub mod scenarios;
mod self_update;
pub use self_update::{InstallUpdate, UpdateSource, UpdateState, UpdateStatus};
pub mod runtime_resources;
pub mod vision_aptitudes;
mod verified_deck;
pub use verified_deck::VerifiedDeck;
mod vision_assemble;
pub mod career_report;
mod vision_career;
mod training_partners;
mod uaf_search_process;
mod vision_career_uaf;
mod vision_factor;
mod vision_prep;
mod vision_prep_legacy;
mod vision_race;
mod vision_skill_shop;
mod vision_sweep;
mod vision_uaf_announce;
mod vision_uaf_badge;
mod vision_uaf_conditions;
mod vision_uaf_deck;
mod vision_uaf_outing;
mod vision_uaf_state;
mod vision_uaf_reading;
mod resource_ocr;
mod veteran_candidates;
pub use veteran_candidates::{VeteranCandidate, VeteranCandidatePage, VeteranFactorSummary};
pub mod watchdog;
#[cfg(test)]
mod runtime_tests;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use tracing::info;
use uma_brain::CardDatabase;
use uma_core::{
    AppConfig, ActionIntent, SourceEpoch, StateSource,
    UafTurnState,
};

pub use capture_loop::{CONNECT_WHILE_RUNNING, DEVICE_TRANSITION_BUSY, CaptureSessionState, SessionRunStatus};
pub use committer::{
    CommitError, CommittedSnapshot, StateCommitter, StateProposal, VisionObservationValidity,
};
pub use daily_flow::{
    DailyObservation, DailyRunner, DailyTaskKind, DailyTaskProgress, DailyTaskStatus, ShopOffer,
};
pub use daily_parity::*;
pub use daily_parity_state::DailyParityState;
pub use diagnostics::{DiagnosticEvent, DiagnosticRecorder};
pub use executor::{ActionExecutor, ExecutionError, LedgerJournal};
pub use frame_stream::{
    EncodedFrame, FrameBroadcaster, FrameHeader, FrameStreamMetrics, decode_atomic_ws_payload,
    encode_atomic_ws_payload,
};
pub use flow::{FlowDecision, FlowInput, BatchPolicy};
pub use ledger::{ConsumableLedger, ConsumableTx, LedgerError, TxState};
pub use model_loader::{
    BREEDER_PRIORS_FILE, UAF_MODEL_FILENAME, UAF_MODEL_MISSING,
    UafOnnxProvider, load_uaf_solver,
    load_breeder_priors, verify_optional_model_sha256, verify_skill_models_dir,
};
pub use parity_ops::*;
pub use runtime_loop::{OwnedSideStoryObs, ParityFrameControls};
pub use runtime_parity::RACE_SCHEDULE_INVALID;
pub use advice::DecisionAdvice;
pub use runtime_observer::{
    DefaultFrameObserver, FrameObserver, ObservedControls, OwnedDailyObservation,
    SceneControlLayout, load_config_file, save_config_file,
};
pub use scenarios::*;
pub use runtime_resources::{
    RuntimeResourcePaths, RuntimeReadiness, TEXT_RECOGNITION_MISSING,
    SkillPlanSummary,
};
pub use uma_device::{
    MuMuInstanceInfo, MuMuTargetSelector, find_mumu_adb, parse_hwnd_hex, select_mumu_instance,
};
pub use uma_vision::{
    AnchoredRegion, AssetEntry, AssetError, AssetKind, AssetManifest, load_and_verify_manifest, sha256_file,
};
pub use vision_career::VisionParityStatus;
pub use training_partners::PartnerReferences;
pub use vision_factor::{FactorChoice, FactorChoiceRoll};
pub use vision_race::{PaddockNavigation, match_card_to_catalog};
pub use watchdog::{StallLevel, StallReport, Watchdog};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnginePublicSnapshot {
    /// Goes up with every change of the settings. A page that shows an older one reads them again.
    #[serde(default)]
    pub config_rev: u64,
    pub active_source: StateSource,
    pub source_epoch: SourceEpoch,
    pub target_instance_index: i32,
    pub run_status: SessionRunStatus,
    pub capture: CaptureSessionState,
    pub game: Option<CommittedSnapshot>,
    pub active_consumable: Option<ConsumableTx>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_consumable_instance_id: Option<String>,
    #[serde(default)]
    pub active_consumable_unverified_endpoint: bool,
    pub frame_stream: FrameStreamMetrics,
    pub latest_ai_advice: Option<DecisionAdvice>,
    pub follow: Option<follow::FollowStatus>,
    pub latest_skill_plan: Option<SkillPlanSummary>,
    pub latest_factor_choice: Option<FactorChoice>,
    #[serde(default)]
    pub career: career_report::CareerView,
    pub latest_flow_intent: Option<ActionIntent>,
    /// The long wait the session is in. Unlike the intent it stays while the picture moves.
    #[serde(default)]
    pub waiting: Option<String>,
    #[serde(default)]
    pub active_tool: Option<String>,
    #[serde(default)]
    pub ops_decision: Option<String>,
    /// The runner owns this session, including a resumable pause. Progress outlives it.
    #[serde(default)]
    pub daily_active: bool,
    pub daily_progress: Vec<DailyTaskProgress>,
    pub watchdog_stall: Option<StallReport>,
    pub sidecars_ready: RuntimeReadiness,
    #[serde(default)]
    pub vision_parity: Option<VisionParityStatus>,
    #[serde(default)]
    pub uaf: Option<UafTurnState>,
    #[serde(default)]
    pub art_pack: ArtPackStatus,
    #[serde(default)]
    pub update: UpdateStatus,
}

pub struct EngineService {
    config: Arc<RwLock<AppConfig>>,
    config_rev: AtomicU64,
    config_write_lock: Mutex<()>,
    device_lifecycle: Mutex<()>,
    frame_step: Arc<Mutex<()>>,
    committer: Arc<RwLock<StateCommitter>>,
    executor: Arc<Mutex<Option<ActionExecutor<dyn uma_core::DevicePort>>>>,
    run_status: Arc<RwLock<SessionRunStatus>>,
    capture_state: Arc<RwLock<CaptureSessionState>>,
    capture_worker: Mutex<Option<capture_loop::CaptureWorkerHandle>>,
    uaf_solver: Arc<RwLock<Option<Arc<uma_brain::UafSolver>>>>,
    frame_observer: Arc<RwLock<Option<FrameObserver>>>,
    runtime: Arc<Mutex<runtime_parity::state::RuntimeController>>,
    catalog: Arc<RwLock<Option<Arc<uma_brain::GameCatalog>>>>,
    runtime_views: Arc<RwLock<runtime_parity::state::RuntimeViews>>,
    diagnostics: Arc<DiagnosticRecorder>,
    frame_broadcaster: Arc<FrameBroadcaster>,
    state_watch_tx: Arc<tokio::sync::watch::Sender<u64>>,
    state_rev_seq: Arc<AtomicU64>,
    art_pack: Arc<art_pack::ArtPack>,
    self_update: Arc<self_update::SelfUpdate>,
}

impl EngineService {
    pub fn new(config: AppConfig) -> Self {
        let instance_idx = config.device.instance_index;
        let instance_id = format!("mumu-{instance_idx}");
        let initial_source = runtime_observer::map_source_for_config(&config);
        let controller = runtime_parity::state::RuntimeController::from_config(&config);
        let (state_watch_tx, _) = tokio::sync::watch::channel(0u64);
        Self {
            config: Arc::new(RwLock::new(config)),
            config_rev: AtomicU64::new(0),
            config_write_lock: Mutex::new(()),
            device_lifecycle: Mutex::new(()),
            frame_step: Arc::default(),
            committer: Arc::new(RwLock::new(StateCommitter::new(instance_id, initial_source))),
            executor: Arc::new(Mutex::new(None)),
            run_status: Arc::new(RwLock::new(SessionRunStatus::Idle)),
            capture_state: Arc::new(RwLock::new(CaptureSessionState {
                instance_index: instance_idx,
                ..CaptureSessionState::default()
            })),
            capture_worker: Mutex::new(None),
            uaf_solver: Arc::default(),
            frame_observer: Arc::new(RwLock::new(None)),
            runtime: Arc::new(Mutex::new(controller)),
            catalog: Arc::default(),
            runtime_views: Arc::new(RwLock::new(runtime_parity::state::RuntimeViews::default())),
            diagnostics: Arc::new(DiagnosticRecorder::new()),
            frame_broadcaster: Arc::new(FrameBroadcaster::new()),
            state_watch_tx: Arc::new(state_watch_tx),
            state_rev_seq: Arc::new(AtomicU64::new(0)),
            art_pack: Arc::default(),
            self_update: Arc::default(),
        }
    }

    pub fn notify_state_change(&self) {
        let next = self.state_rev_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.state_watch_tx.send(next);
    }

    pub fn subscribe_state_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.state_watch_tx.subscribe()
    }

    pub fn frame_broadcaster(&self) -> &Arc<FrameBroadcaster> {
        &self.frame_broadcaster
    }

    /// Changes the settings and tells every open page that its own are old.
    pub(crate) fn edit_config<T>(&self, edit: impl FnOnce(&mut AppConfig) -> T) -> T {
        let mut config = self.config.write().expect("config rwlock poisoned");
        self.config_rev.fetch_add(1, Ordering::AcqRel);
        edit(&mut config)
    }

    pub fn config_snapshot(&self) -> AppConfig {
        self.config.read().expect("config rwlock poisoned").clone()
    }

    pub fn attach_card_database(&self, db: CardDatabase) {
        self.runtime.lock().expect("runtime mutex poisoned").card_db = Some(db);
    }

    pub fn attach_catalog(&self, catalog: Arc<uma_brain::GameCatalog>) {
        *self.catalog.write().expect("catalog poisoned") = Some(Arc::clone(&catalog));
        self.runtime.lock().expect("runtime mutex poisoned").catalog = Some(catalog);
    }

    pub fn attach_uaf_solver(&self, solver: Option<Arc<uma_brain::UafSolver>>) {
        self.runtime.lock().expect("runtime mutex poisoned").uaf_model_missing = match &solver {
            Some(solver) => solver.missing_model().map(str::to_owned),
            None => Some("uaf_model_unattached".into()),
        };
        *self.uaf_solver.write().expect("uaf solver poisoned") = solver;
        self.runtime_views.write().expect("runtime views poisoned").sidecars_ready.uaf_model = self.uaf_model_ready();
        self.notify_state_change();
    }

    pub fn snapshot(&self) -> EnginePublicSnapshot {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        self.snapshot_locked()
    }

    fn snapshot_locked(&self) -> EnginePublicSnapshot {
        let committer = self.committer.read().expect("committer rwlock poisoned");
        let (active_consumable, active_consumable_instance_id, active_consumable_unverified_endpoint) =
            self.executor
                .lock()
                .expect("executor mutex poisoned")
                .as_ref()
                .and_then(|e| {
                    let tx = e.ledger().active().cloned()?;
                    let (owner, unverified) = e
                        .pending_review_owner()
                        .map_or((None, false), |(id, u)| (Some(id), u));
                    Some((Some(tx), owner, unverified))
                })
                .unwrap_or((None, None, false));
        let capture = self
            .capture_state
            .read()
            .expect("capture state poisoned")
            .clone();
        let views = self
            .runtime_views
            .read()
            .expect("runtime views poisoned")
            .clone();
        let game = committer
            .latest()
            .filter(|game| game.identity.instance_id == committer.instance_id())
            .cloned();
        let (uaf, latest_ai_advice, career, daily_active) = {
            let rt = self.runtime.lock().expect("runtime mutex poisoned");
            let tracker = &rt.vision_tracker;
            (tracker.bundle.as_ref().and_then(|b| b.uaf_state.clone()), tracker.uaf.reading.advice(),
                rt.career_view(committer.instance_id(), capture.last_scene), rt.daily.is_some())
        };
        let run_status = self.run_status.read().expect("run_status poisoned").clone();

        EnginePublicSnapshot {
            config_rev: self.config_rev.load(Ordering::Acquire),
            active_source: committer.active_source(),
            source_epoch: committer.current_epoch(),
            target_instance_index: capture.instance_index,
            run_status,
            capture,
            game,
            active_consumable,
            active_consumable_instance_id,
            active_consumable_unverified_endpoint,
            frame_stream: self.frame_broadcaster.metrics(),
            latest_ai_advice: if views.follow.is_some() { views.follow_advice } else { latest_ai_advice },
            follow: views.follow,
            latest_skill_plan: views.latest_skill_plan,
            latest_factor_choice: views.latest_factor_choice,
            career,
            latest_flow_intent: views.latest_flow_intent,
            waiting: views.waiting.map(Into::into),
            active_tool: views.active_tool,
            ops_decision: views.ops_decision,
            daily_active,
            daily_progress: views.daily_progress,
            watchdog_stall: views.watchdog_stall,
            sidecars_ready: views.sidecars_ready,
            vision_parity: views.vision_parity,
            uaf,
            art_pack: self.art_pack.status(),
            update: self.self_update.status(),
        }
    }

    fn reset_vision_session(&self) {
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            rt.clear_ocr_cache();
            rt.vision_tracker.suspend();
            rt.vision_sweeper.reset();
        }
        {
            let mut views = self.runtime_views.write().expect("runtime views poisoned");
            views.vision_parity = None;
            views.veteran_candidates = Default::default();
        }
    }

    pub fn switch_source(&self, source: StateSource) -> SourceEpoch {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        self.switch_source_locked(source)
    }

    fn switch_source_locked(&self, source: StateSource) -> SourceEpoch {
        let (previous, epoch) = {
            let mut committer = self.committer.write().expect("committer rwlock poisoned");
            let previous = committer.current_epoch();
            let epoch = committer.switch_source(source);
            (previous, epoch)
        };
        if previous != epoch {
            self.reset_vision_session();
            self.notify_state_change();
            info!(?source, epoch = epoch.0, "switched active state source");
        }
        epoch
    }

    /// Called under frame_step. A new stream cannot attest continuity of the
    /// display owner or account, even when reconnecting to the same index.
    fn reset_capture_instance(&self, cfg: &AppConfig) {
        use runtime_parity::state::{RuntimeController, RuntimeViews};

        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        rt.clear_ocr_cache();
        let mut status = self.run_status.write().expect("run_status poisoned");
        if matches!(*status, SessionRunStatus::Running | SessionRunStatus::Paused { .. })
            && !status.requires_relaunch()
        {
            let reason = if rt.standalone.is_some() {
                runtime_parity::STANDALONE_CAPTURE_CHANGED
            } else {
                "Capture target changed. Start a new session to authorize input."
            };
            *status = SessionRunStatus::paused(reason);
        }
        drop(status);

        // Keep service resources and the monotonic handoff generation. No
        // observation, runner, receipt cache or pending choice crosses owners.
        let mut vision_tracker = std::mem::take(&mut rt.vision_tracker);
        vision_tracker.suspend();
        *rt = RuntimeController {
            vision_tracker,
            // Finished records are filtered by instance, just like the file
            // loaded at startup. Never lose its location on a reconnect.
            parity: crate::runtime_loop::RuntimeParityState {
                archive: std::mem::take(&mut rt.parity.archive),
                ..Default::default()
            },
            handoff: std::mem::take(&mut rt.handoff),
            scene_recognizer: std::mem::take(&mut rt.scene_recognizer),
            stability_regions: std::mem::take(&mut rt.stability_regions),
            daily_layouts: rt.daily_layouts.take(),
            forget_daily_progress: rt.forget_daily_progress,
            ocr: rt.ocr.take(),
            catalog: rt.catalog.take(),
            card_db: rt.card_db.take(),
            partner_index: rt.partner_index.take(),
            uaf_layout: rt.uaf_layout.take(),
            uaf_lexicon: rt.uaf_lexicon.take(),
            skill_models: rt.skill_models.take(),
            config_path: rt.config_path.take(),
            text_recognition_missing: rt.text_recognition_missing.take(),
            uaf_model_missing: rt.uaf_model_missing.take(),
            ..RuntimeController::from_config(cfg)
        };
        drop(rt);
        let mut views = self.runtime_views.write().expect("runtime views poisoned");
        *views = RuntimeViews {
            sidecars_ready: std::mem::take(&mut views.sidecars_ready),
            ..RuntimeViews::default()
        };
    }

}
