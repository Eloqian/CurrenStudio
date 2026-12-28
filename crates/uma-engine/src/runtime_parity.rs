//! Live adapters for the catalog, named profiles, operations and device fallback.
mod config;
pub use config::RACE_SCHEDULE_INVALID;
pub(crate) mod daily_persistence;
pub(crate) mod receipts;
mod standalone;
mod follow_control;
mod schedules;
pub(crate) mod state;
#[cfg(test)]
mod tests;
pub(crate) use standalone::StandaloneFlow;
pub use standalone::{
    ClubAuditReport, StandaloneObservation,
};

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::ControlError;
use crate::runtime_loop::unix_now_ms;
use crate::{
    AlertKind, CaptureSessionState, DailyRunner, EngineService, EventAlert, ProfileStore,
    WebhookNotifier,
};
use serde_json::{Value, to_value};
use uma_core::{AppConfig, DeviceBackend, DevicePort};

/// Catalog entries that have a picture.
#[derive(Debug, Copy, Clone, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtKind {
    Trainees,
    Supports,
}

#[derive(Debug, Copy, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    Trainees,
    Supports,
    Skills,
    Courses,
    /// White factors have a name and no ID.
    Factors,
    /// Every skill that is sold, with its color and what limits it.
    ShopSkills,
    /// Events with a choice, for fixing an answer.
    Events,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CatalogSearchFilter {
    pub id: Option<u32>,
    pub card_type: Option<u32>,
    pub rarity: Option<u8>,
    pub category: Option<i32>,
}

impl state::RuntimeController {
    /// The view and the executor ledger have their own lifetimes. Only pause
    /// keeps a resumable decision owner.
    pub(crate) fn detach_terminal_daily(&mut self, next: &crate::SessionRunStatus) {
        if let Err(error) = self.save_daily_usage() {
            self.persistence_error = Some(error);
        }
        if let Some(runner) = DailyRunner::release(&mut self.daily, next)
            && runner.pending_key().is_some()
        {
            self.detached_daily = Some(runner);
        }
    }

    /// Only a career that was to follow is held up by a task that could not be done.
    pub(crate) fn dailies_over(&self, reason: &str) -> bool {
        matches!(reason, "daily suite complete" | "daily suite partially complete" | "daily suite unavailable")
            && self.daily.as_ref().is_some_and(|daily| daily.mode() == crate::daily_flow::DailyMode::DailyOnly)
    }

    /// Config activation calls this after invalidating observations under
    /// frame_step. Keep the old runner solely to settle any in-flight spend.
    pub(crate) fn pause_edited_daily(
        &self,
        prev: &AppConfig,
        next: &AppConfig,
        status: &mut crate::SessionRunStatus,
    ) {
        if self.daily.is_some()
            && (prev.daily != next.daily || prev.parity.daily != next.parity.daily)
        {
            *status = crate::SessionRunStatus::paused(DAILY_POLICY_CHANGED);
        }
    }
}

#[cfg(test)]
mod ops_tests;

pub(crate) const STANDALONE_CAPTURE_CHANGED: &str = "standalone capture changed; stop and relaunch";
pub(crate) const DAILY_POLICY_CHANGED: &str = "daily policy changed, stop and restart the suite";

impl crate::SessionRunStatus {
    fn standalone_revoked(&self) -> bool {
        matches!(self, Self::Paused { reason, .. }
            if reason == STANDALONE_CAPTURE_CHANGED)
    }

    pub(crate) fn requires_relaunch(&self) -> bool {
        self.standalone_revoked() || matches!(self, Self::Paused { reason, .. } if reason == DAILY_POLICY_CHANGED)
    }
}

impl EngineService {
    /// Called while holding frame_step. Resume and an identical repeated start
    /// keep the current owner and do not enter this transition.
    pub(crate) fn check_new_mode(
        &self,
        status: &crate::SessionRunStatus,
        ops: &uma_core::OpsConfig,
        career: bool,
    ) -> Result<(), String> {
        self.check_automation(|tx| career && tx.settles_on_sight())?;
        if !matches!(
            status,
            crate::SessionRunStatus::Idle | crate::SessionRunStatus::Complete
        ) {
            return Err("stop the active session before switching modes".into());
        }
        crate::validate_ops_config(ops).map_err(str::to_owned)
    }

    pub(crate) fn check_pending_spend(&self) -> Result<(), String> {
        self.check_automation(|_| false)
    }

    /// A resumed owner can observe a normal receipt. Legacy journals only accept review.
    fn check_automation(&self, allowed: impl Fn(&crate::ConsumableTx) -> bool) -> Result<(), String> {
        if let Some(ex) = self.executor.lock().expect("executor mutex poisoned").as_ref() {
            ex.ensure_automation().map_err(|e| e.to_string())?;
            if ex.ledger().active().is_some_and(|tx| !allowed(tx)) {
                return Err("consumable receipt pending".into());
            }
        }
        Ok(())
    }

    pub fn search_catalog_filtered(
        &self,
        kind: CatalogKind,
        query: &str,
        filter: CatalogSearchFilter,
        limit: usize,
    ) -> Result<Value, ControlError> {
        let catalog = self
            .runtime
            .lock()
            .expect("runtime mutex poisoned")
            .catalog
            .clone()
            .ok_or(ControlError::CatalogUnavailable)?;
        match (kind, filter.id) {
            (CatalogKind::Trainees, Some(exact_id)) => {
                to_value(catalog.trainee_by_id(exact_id).into_iter().collect::<Vec<_>>())
            }
            (CatalogKind::Supports, Some(exact_id)) => to_value(
                catalog
                    .support_card_by_id(exact_id)
                    .into_iter()
                    .collect::<Vec<_>>(),
            ),
            (CatalogKind::Skills, Some(exact_id)) => {
                to_value(catalog.skill_by_id(exact_id).into_iter().collect::<Vec<_>>())
            }
            (CatalogKind::Courses, Some(exact_id)) => {
                to_value(catalog.race_by_id(exact_id).into_iter().collect::<Vec<_>>())
            }
            (CatalogKind::Trainees, None) => to_value(catalog.search_trainees(query, limit)),
            (CatalogKind::Supports, None) => to_value(catalog.search_support_cards_filtered(
                query,
                filter.card_type,
                filter.rarity,
                limit,
            )),
            (CatalogKind::Skills, None) => to_value(catalog.search_skills_filtered(
                query,
                filter.rarity,
                filter.category,
                limit,
            )),
            (CatalogKind::Courses, None) => to_value(catalog.search_courses(query, limit)),
            (CatalogKind::Factors, _) => to_value(catalog.search_factors(query, limit)),
            (CatalogKind::Events, Some(exact_id)) => to_value(
                catalog.event_by_id(exact_id).map(|event| catalog.event_entry(event)).into_iter().collect::<Vec<_>>(),
            ),
            (CatalogKind::Events, None) => to_value(catalog.search_events(query, limit)),
            (CatalogKind::ShopSkills, _) => to_value(catalog.shop_skills()),
        }
        .map_err(|err| ControlError::Internal(err.to_string()))
    }

    /// A picture of the game: the one the player put beside the settings, else the one of the downloaded pack.
    fn picture(&self, folder: &str, file: String) -> Option<Vec<u8>> {
        let config = self.runtime.lock().expect("runtime mutex poisoned").config_path.clone()?;
        std::fs::read(config.parent()?.join(folder).join(&file)).ok().or_else(|| self.art_pack.picture(folder, &file))
    }

    pub fn skill_icon(&self, icon: u32) -> Option<Vec<u8>> {
        self.picture("skill_icons", format!("{icon}.png"))
    }

    pub fn catalog_art(&self, kind: ArtKind, id: u32) -> Option<Vec<u8>> {
        let folder = match kind {
            ArtKind::Trainees => "card_art/trainees",
            ArtKind::Supports => "card_art/supports",
        };
        self.picture(folder, format!("{id}.webp"))
    }

    fn data_base_dir(&self) -> Result<PathBuf, ControlError> {
        let path = self
            .runtime
            .lock()
            .expect("runtime mutex poisoned")
            .config_path
            .clone();
        match path {
            Some(path) if path.file_name().is_some() && !path.is_dir() => std::path::absolute(path)
                .map_err(|e| ControlError::Storage(e.to_string()))?
                .parent()
                .ok_or_else(|| ControlError::Storage("Invalid config path".into()))
                .map(PathBuf::from),
            Some(_) => Err(ControlError::Storage("Config path must identify a file".into())),
            None => std::env::current_dir().map_err(|e| ControlError::Storage(e.to_string())),
        }
    }

    fn profile_store(&self) -> Result<ProfileStore, ControlError> {
        Ok(ProfileStore::new(self.data_base_dir()?))
    }

    pub fn list_profiles(&self) -> Result<Vec<String>, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        self.profile_store()?.list()
    }

    /// No profile switches what belongs to the program.
    fn keep_program_settings(&self, profile: &mut AppConfig) {
        profile.ops.keep_program_settings(&self.config.read().expect("config rwlock poisoned").ops);
    }

    /// Reading a named profile is side-effect free. Saving it with its own active name selects it.
    pub fn load_profile(&self, name: &str) -> Result<AppConfig, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        self.load_profile_locked(name)
    }

    fn load_profile_locked(&self, name: &str) -> Result<AppConfig, ControlError> {
        let mut cfg = self.profile_store()?.load(name)?;
        cfg.ops.active_profile = name.into();
        cfg.fill_shared_profile(&self.config.read().expect("config rwlock poisoned"));
        self.keep_program_settings(&mut cfg);
        Ok(cfg)
    }

    pub fn save_profile(&self, name: &str, mut config: AppConfig) -> Result<(), ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        let store = self.profile_store()?;
        let activate =
            config.ops.active_profile == name || self.config_snapshot().ops.active_profile == name;
        config.ops.active_profile = name.into();
        self.keep_program_settings(&mut config);
        config.veteran_retain.normalize().map_err(|e| ControlError::InvalidConfig(e.into()))?;
        let prev_saved = if activate {
            match store.load(name) {
                Ok(saved) => Some(saved),
                Err(ControlError::ProfileNotFound | ControlError::InvalidConfig(_)) => None,
                Err(error) => return Err(error),
            }
        } else { None };
        store.save(name, &config)?;
        if activate && let Err(err) = self.apply_config_locked(config) {
            match prev_saved {
                Some(prev) => {
                    let _ = store.save(name, &prev);
                }
                None => {
                    let _ = store.delete(name);
                }
            }
            return Err(err);
        }
        Ok(())
    }

    pub fn delete_profile(&self, name: &str) -> Result<(), ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        self.profile_store()?.delete(name)
    }

    pub fn export_profiles(&self) -> Result<String, ControlError> {
        let _guard = self.config_write_lock.lock().expect("config write lock poisoned");
        self.profile_store()?.export_bundle()
    }

    pub fn import_profiles(&self, bundle: &str) -> Result<Vec<String>, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        let store = self.profile_store()?;
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(bundle).map_err(|e| ControlError::InvalidProfile(e.to_string()))?;
        let mut configs = BTreeMap::new();
        for (name, value) in raw {
            let mut cfg = crate::runtime_observer::parse_config(&value.to_string())
                .map_err(|e| ControlError::InvalidConfig(format!("{name}.{e}")))?;
            cfg.ops.active_profile = name.clone();
            self.keep_program_settings(&mut cfg);
            configs.insert(name, cfg);
        }
        store.write_profiles(&configs)?;
        let active = self.config_snapshot().ops.active_profile;
        if configs.contains_key(&active) {
            self.apply_config_locked(self.load_profile_locked(&active)?)?;
        }
        store.list()
    }

    pub fn reset_daily_suite(&self) -> Result<(), String> {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        self.check_pending_spend()?;
        let cfg = self.config_snapshot();
        let rt = &mut *self.runtime.lock().expect("runtime mutex poisoned");
        // Resetting an inactive suite must not select it as the next running flow.
        let progress = match rt.daily.as_mut().or(rt.detached_daily.as_mut()) {
            Some(runner) => {
                if !runner.reset_daily_progress() {
                    return Err("daily receipt pending".into());
                }
                runner.progress()
            }
            None => DailyRunner::with_parity(&cfg.daily, &cfg.parity.daily).progress(),
        };
        // The next start would read the finished tasks back.
        match &mut rt.daily_store {
            Some(store) => store.forget_progress()?,
            None => rt.forget_daily_progress = true,
        }
        self.runtime_views
            .write()
            .expect("runtime views poisoned")
            .daily_progress = progress;
        self.notify_state_change();
        Ok(())
    }

    pub async fn test_webhook_async(&self) -> Result<bool, String> {
        let mut config = self.config_snapshot().ops.notifications;
        // An explicit delivery test exercises the endpoint independently of event subscriptions.
        config.notify_3star_factor = true;
        WebhookNotifier::new(&config)
            .send(&EventAlert {
                kind: AlertKind::ThreeStarFactor,
                title: "Curren Studio 测试通知".into(),
                body: "通知通道已连通，后续状态变化、每局汇总与 3 星因子提醒会发到这里。".into(),
                timestamp_ms: unix_now_ms(),
            })
            .await
    }

    pub fn send_test_webhook(&self) -> Result<bool, String> {
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| e.to_string())?
                        .block_on(self.test_webhook_async())
                })
                .join()
                .map_err(|_| "webhook worker failed".to_owned())?
        })
    }

    pub fn connect_configured_capture(
        &self,
        instance: Option<i32>,
    ) -> Result<CaptureSessionState, String> {
        if self.config_snapshot().ops.device_backend == DeviceBackend::MuMuIpc {
            return self.connect_mumu_capture(instance);
        }
        let _lifecycle = self.begin_connect()?;
        self.locate_mumu(uma_device::running_mumu_root)?;
        let adb = std::env::var_os("ANDROID_HOME")
            .map(PathBuf::from)
            .into_iter()
            .map(|root| root.join("platform-tools"))
            .chain(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            ))
            .map(|dir| dir.join(if cfg!(windows) { "adb.exe" } else { "adb" }))
            .find(|path| path.is_file())
            .or_else(|| uma_device::find_mumu_adb(std::path::Path::new(&self.config_snapshot().device.mumu_root)))
            .ok_or("ADB executable not found")?;
        self.connect_adb_reserved(adb, instance, None)
    }

    pub fn connect_adb_capture(
        &self,
        adb_exe: PathBuf,
        serial: String,
    ) -> Result<CaptureSessionState, String> {
        // Direct callers may supply the first stream for an already started session.
        let _lifecycle = self.reserve_device()?;
        self.connect_adb_reserved(adb_exe, None, Some(serial))
    }

    fn connect_adb_reserved(
        &self,
        adb_exe: PathBuf,
        instance: Option<i32>,
        requested_serial: Option<String>,
    ) -> Result<CaptureSessionState, String> {
        let _save = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        let cfg = self.config_snapshot();
        if cfg.ops.device_backend != DeviceBackend::AdbFallback {
            return Err("ADB fallback backend is not selected".into());
        }
        let vm_requested = instance.is_some_and(|i| i >= 0) || cfg.device.instance_index >= 0
            || cfg.device.instance_player_name.as_deref().is_some_and(|name| !name.trim().is_empty());
        let (serial, target) = if vm_requested {
            let vm = self.resolve_vm_target(instance)?;
            let endpoint = vm.adb_endpoint()?;
            if requested_serial.as_deref().is_some_and(|s| !crate::device_target::same_endpoint(s, endpoint)) {
                return Err("ADB serial does not match the selected VM".into());
            }
            (endpoint.to_owned(), Some(vm))
        } else {
            let serial = requested_serial.or_else(|| std::env::var("ANDROID_SERIAL").ok())
                .ok_or("set ANDROID_SERIAL to select an ADB device")?;
            let serial = serial.trim().to_owned();
            let target = self.vm_for_serial(std::path::Path::new(&cfg.device.mumu_root), &serial)?;
            (serial, target)
        };
        let session = uma_device::AdbDeviceSession::new(
            adb_exe,
            serial.clone(),
            cfg.device.app_package.clone(),
        )
        .map_err(|e| e.to_string())?
        .with_app_cloned_index(cfg.device.app_cloned_index);
        session
            .capture_frame()
            .map_err(|e| format!("ADB capture unavailable: {e}"))?;
        if let Some(target) = target {
            return self.attach_vm_locked(cfg.device, target, Arc::new(session));
        }
        let journal = crate::device_target::adb_journal(&serial);
        self.replace_capture_locked(
            &cfg.device,
            format!("adb-{serial}"),
            Arc::new(session),
            &journal,
        )
    }
}
