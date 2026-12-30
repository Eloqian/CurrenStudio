use super::*;
use crate::{
    DailyObservation, DailyRunner, DailyTaskKind, SessionRunStatus, ShopOffer,
};
use serde_json::Value;
use std::path::PathBuf;
use uma_core::{AppConfig, DailyTaskConfig, StateSource};
use uma_device::write_file_atomic;
use uma_vision::{AnchoredRegion, SceneSignatureBundle};

#[derive(Debug, Clone, Default)]
pub struct OwnedDailyObservation {
    pub scene: SceneId,
    pub stable: bool,
    pub downloading: bool,
    pub tickets_remaining: Option<u32>,
    pub rp_remaining: Option<u32>,
    pub task_entry: Option<(DailyTaskKind, (i32, i32))>,
    pub primary_action: Option<(i32, i32)>,
    pub confirm_button: Option<(i32, i32)>,
    pub home_button: Option<(i32, i32)>,
    pub dismiss_modal: Option<(i32, i32)>,
    pub shop_offers: Vec<ShopOffer>,
    pub layout_issue: Option<crate::daily_flow::DailyLayoutIssue>,
    pub paid_retry_required: bool,
    pub account_takeover_detected: bool,
    pub receipt: Option<String>,
    pub task_completed: bool,
}

impl OwnedDailyObservation {
    pub fn as_borrowed(&self) -> DailyObservation<'_> {
        DailyObservation {
            scene: self.scene,
            stable: self.stable,
            downloading: self.downloading,
            tickets_remaining: self.tickets_remaining,
            rp_remaining: self.rp_remaining,
            task_entry: self.task_entry,
            primary_action: self.primary_action,
            confirm_button: self.confirm_button,
            home_button: self.home_button,
            dismiss_modal: self.dismiss_modal,
            shop_offers: &self.shop_offers,
            layout_issue: self.layout_issue,
            paid_retry_required: self.paid_retry_required,
            account_takeover_detected: self.account_takeover_detected,
            receipt: self.receipt.as_deref(),
            task_completed: self.task_completed,
        }
    }
}

#[path = "verified_bundle.rs"]
mod verified_bundle;

impl DefaultFrameObserver {
    pub fn load_layouts_from_dir(dir: &Path) -> Result<Self, String> {
        verified_bundle::ReferenceFiles::calibration(dir).observer()
    }
}

pub(super) fn trainer_id(text: &str) -> Option<String> {
    let compact: String = text.split_whitespace().collect();
    let digits = if let Some(rest) = compact.strip_prefix("训练员ID").or_else(|| compact.strip_prefix("ID")) {
        rest.strip_prefix([':', '：']).unwrap_or(rest)
    } else {
        &compact
    };
    (digits.len() >= 6 && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.to_owned())
}

pub fn load_config_file(path: &Path) -> Result<AppConfig, String> {
    let raw = read_text_file(path)?;
    parse_config(&raw)
}

pub(crate) fn parse_config(raw: &str) -> Result<AppConfig, String> {
    let mut cfg = AppConfig::from_json_str(raw).map_err(|e| e.to_string())?;
    cfg.training.lower_to_search_limits();
    cfg.daily.drop_unsupported();
    cfg.validate_values()?;
    crate::validate_ops_config(&cfg.ops)?;
    cfg.veteran_retain.normalize()?;
    Ok(cfg)
}

pub(crate) fn config_body(cfg: &AppConfig) -> Result<String, crate::ControlError> {
    cfg.validate_values().map_err(crate::ControlError::InvalidConfig)?;
    crate::validate_ops_config(&cfg.ops).map_err(|e| crate::ControlError::InvalidConfig(e.into()))?;
    cfg.to_json_pretty().map_err(|e| crate::ControlError::Internal(e.to_string()))
}

pub fn save_config_file(path: &Path, cfg: &AppConfig) -> Result<(), crate::ControlError> {
    write_file_atomic(path, &config_body(cfg)?).map_err(crate::ControlError::Storage)
}

pub(crate) fn map_source_for_config(_cfg: &AppConfig) -> StateSource {
    StateSource::Vision
}

impl EngineService {
    pub fn set_config_path(&self, path: PathBuf) {
        self.runtime
            .lock()
            .expect("runtime mutex poisoned")
            .config_path = Some(path);
    }

    pub fn set_frame_observer(&self, observer: Option<FrameObserver>) {
        *self
            .frame_observer
            .write()
            .expect("frame_observer rwlock poisoned") = observer;
    }

    /// Loads compiled versioned 24x24 luma+HSV scene signatures (`scene_signatures.json`)
    /// without touching any raw PNG/RGBA image files at runtime.
    pub fn load_vision_references_from_dir(&self, dir: &Path) -> Result<usize, String> {
        let Some(bundle) = verified_bundle::ReferenceFiles::calibration(dir).scenes()? else {
            return Ok(0);
        };
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        rt.scene_recognizer
            .load_signature_bundle(&bundle)
            .map_err(str::to_string)
    }

    pub fn register_vision_reference(
        &self,
        scene: SceneId,
        region: AnchoredRegion,
        frame: &Frame,
        mapper: &ViewportMapper,
    ) -> Result<(), &'static str> {
        self.runtime
            .lock()
            .expect("runtime mutex poisoned")
            .scene_recognizer
            .add_reference(scene, region, frame, mapper)
    }

    pub fn recognize_frame(&self, frame: &Frame, mapper: &ViewportMapper) -> SceneId {
        self.runtime
            .lock()
            .expect("runtime mutex poisoned")
            .recognize_settled_scene(frame, mapper)
            .0
    }

    pub fn start_daily_suite(&self, override_cfg: Option<DailyTaskConfig>) -> Result<(), String> {
        self.start_daily(override_cfg, crate::daily_flow::DailyMode::DailyOnly)
    }

    pub fn start_daily_then_career(&self, override_cfg: Option<DailyTaskConfig>) -> Result<(), String> {
        self.start_daily(override_cfg, crate::daily_flow::DailyMode::ThenCareer)
    }

    fn start_daily(&self, override_cfg: Option<DailyTaskConfig>, mode: crate::daily_flow::DailyMode) -> Result<(), String> {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let _device = self.reserve_device()?;
        let mut cfg = self.config.write().expect("config rwlock poisoned");
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let mut status = self.run_status.write().expect("run status poisoned");
        if *status == SessionRunStatus::Running
            && let Some(active) = rt.daily.as_ref()
            && override_cfg.as_ref().is_none_or(|next| *next == cfg.daily)
            && active.mode() == mode
            && active.policy() == &cfg.parity.daily
        {
            return self.check_pending_spend();
        }
        rt.check_text_recognition()?;
        self.check_new_mode(&status, &cfg.ops, false)?;
        if let Some(next) = override_cfg {
            cfg.daily = next;
            self.config_rev.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
        let mut runner = DailyRunner::with_parity(&cfg.daily, &cfg.parity.daily);
        runner.set_mode(mode);
        if let Some(available) = &rt.daily_layouts {
            runner.apply_layouts(available);
        }
        rt.daily_usage_loaded = false;
        rt.end_follow(&self.runtime_views);
        rt.invalidate_selections();
        rt.standalone = None;
        rt.parity.clear_standalone();
        rt.ops.start_work();
        rt.recovery.start_work();
        rt.recovery.start_daily();
        rt.post_run = Default::default();
        let mut views = self.runtime_views.write().expect("runtime views poisoned");
        views.active_tool = None;
        views.daily_progress = runner.progress();
        rt.daily = Some(runner);
        *status = SessionRunStatus::Running;
        self.notify_state_change();
        Ok(())
    }

    pub fn stop_daily_suite(&self) {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        if rt.daily.is_none() {
            return;
        }
        rt.invalidate_selections();
        rt.on_return_status(&SessionRunStatus::Idle);
        rt.detach_terminal_daily(&SessionRunStatus::Idle);
        *self.run_status.write().expect("run status poisoned") = SessionRunStatus::Idle;
        self.notify_state_change();
    }

    pub fn export_diagnostics(&self) -> Value {
        let (snapshot, career) = {
            let _step = self.frame_step.lock().expect("frame step poisoned");
            let snapshot = self.snapshot_locked();
            let rt = self.runtime.lock().expect("runtime mutex poisoned");
            (snapshot, rt.vision_tracker.diagnostic_report())
        };
        self.diagnostics.export_with_career(&snapshot, career)
    }

    pub fn diagnostic_events(&self) -> (Vec<crate::DiagnosticEvent>, u64) {
        (
            self.diagnostics.snapshot_events(),
            self.diagnostics.dropped_count(),
        )
    }

    pub fn clear_diagnostic_events(&self) {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        self.runtime.lock().expect("runtime mutex poisoned").vision_tracker.clear_diagnostics();
        self.diagnostics.clear();
    }
}
