//! Live device capture-to-broadcast session worker and UI/control runtime actions.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard, RwLock, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use uma_core::{AspectMode, DevicePort, Frame, PixelFormat, SceneId, ViewportMapper};
use uma_device::{MuMuIpcSession, candidate_ipc_dlls};
use uma_vision::StabilityGate;

use crate::EngineService;

mod run_status;
pub use run_status::SessionRunStatus;
pub(crate) use run_status::{reason_code, stop_needs_proof};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CaptureSessionState {
    pub connected: bool,
    pub instance_index: i32,
    /// Ledger owner, also available before the first game observation.
    pub instance_id: Option<String>,
    pub backend: Option<String>,
    pub width: u32,
    pub height: u32,
    pub viewport_ver: u64,
    pub last_frame_id: Option<u64>,
    pub last_scene: SceneId,
    pub last_frame_stable: bool,
    pub last_error: Option<String>,
}

#[cfg(test)]
pub(crate) type SettledFrameHook = Arc<dyn Fn(&Frame, &ViewportMapper, bool) + Send + Sync>;
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameStability {
    pub settled: bool,
    pub animation_probe: bool,
    pub chrome: Option<uma_vision::chrome::ChromeFacts>,
}

impl FrameStability {
    fn sample(settled: bool, running: bool, scene: SceneId, since: &mut Option<Instant>, now: Instant) -> Self {
        let animation_probe = if settled || !running {
            *since = None;
            false
        } else if now.duration_since(*since.get_or_insert(now)) >= animation_probe_interval(scene) {
            *since = Some(now);
            true
        } else {
            false
        };
        Self { settled, animation_probe, chrome: None }
    }
}

pub(crate) type SettledFrameHintHook =
    Arc<dyn Fn(&Frame, &ViewportMapper, FrameStability, Option<(SceneId, Option<u16>)>, u64) + Send + Sync>;
pub(crate) type StabilityProbeHook =
    Arc<dyn Fn(&Frame, &ViewportMapper, &uma_vision::chrome::ChromeFacts) -> (SceneId, Option<u16>, Vec<uma_vision::AnchoredRegion>) + Send + Sync>;

pub(crate) type LostEmulatorHook = Arc<dyn Fn() -> bool + Send + Sync>;

pub(crate) struct CaptureWorkerHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CaptureWorkerHandle {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CaptureWorkerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

const ANIMATION_PROBE_INTERVAL: Duration = Duration::from_millis(150);
const MODAL_PROBE_INTERVAL: Duration = Duration::from_millis(1200);

pub(crate) fn animation_probe_interval(scene: SceneId) -> Duration {
    match scene {
        SceneId::AlarmPrompt | SceneId::SystemModal | SceneId::StaminaRecovery | SceneId::FactorConfirm | SceneId::PrepConfirm => MODAL_PROBE_INTERVAL,
        _ => ANIMATION_PROBE_INTERVAL,
    }
}

pub(crate) fn compute_capture_interval_ms(
    configured_fps: u32,
    running: bool,
    following: bool,
    watched: bool,
    stable: bool,
) -> u64 {
    let cap = configured_fps.clamp(1, 60);
    let target_fps = match (running, watched, stable) {
        // A player looks at a training for a second or less, two alike pictures are needed,
        // and event texts pass between two pages.
        (false, true, _) if following => cap.min(20),
        (false, false, _) => 1,
        (false, true, true) => cap.min(3),
        (false, true, false) => cap.min(4),
        (true, _, _) => cap.min(30),
    };
    u64::from((1000 / target_fps.max(1)).max(16))
}

mod preview;
mod sampling;
pub(crate) use sampling::sampled_frame_hash;
mod worker;
use worker::{CaptureWorkerContext, spawn_capture_worker};

pub const DEVICE_TRANSITION_BUSY: &str = "device transition in progress";
pub const CONNECT_WHILE_RUNNING: &str = "Pause or stop the active session before connecting a device";

impl EngineService {
    // A nonblocking reservation keeps slow device discovery and worker joins
    // outside frame_step. The mutex protects no data that a panic can corrupt.
    pub(crate) fn reserve_device(&self) -> Result<MutexGuard<'_, ()>, &'static str> {
        let guard = match self.device_lifecycle.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return Err(DEVICE_TRANSITION_BUSY),
            Err(TryLockError::Poisoned(err)) => err.into_inner(),
        };
        // The program closes in a moment. Nothing may start that would be cut off.
        if self.self_update.closes_program() { Err(DEVICE_TRANSITION_BUSY) } else { Ok(guard) }
    }

    pub(crate) fn begin_connect(&self) -> Result<MutexGuard<'_, ()>, &'static str> {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let guard = self.reserve_device()?;
        if *self.run_status.read().expect("run_status poisoned") == SessionRunStatus::Running {
            return Err(CONNECT_WHILE_RUNNING);
        }
        Ok(guard)
    }

    pub(crate) fn pause_on_recovered_spend(&self, executor: &crate::ActionExecutor<dyn DevicePort>) {
        if executor.ledger().active().is_some_and(|tx| !tx.settles_on_sight()) {
            let mut status = self.run_status.write().expect("run_status poisoned");
            if matches!(*status, SessionRunStatus::Running | SessionRunStatus::Complete) {
                *status = SessionRunStatus::paused("consumable receipt pending");
            }
        }
    }

    /// Only built-in backend journals are relocated. Explicit caller paths are left alone.
    pub(crate) fn device_ledger_path(&self, path: &Path) -> std::io::Result<std::path::PathBuf> {
        let Some(name) = path.file_name().and_then(|p| p.to_str()) else {
            return Ok(path.to_owned());
        };
        if !(path == Path::new(name) && name.starts_with("curren_studio_ledger_mumu_")
            || name.starts_with("uma_studio_ledger_adb_") && path == std::env::temp_dir().join(name))
        {
            return Ok(path.to_owned());
        }
        let config = self.runtime.lock().expect("runtime mutex poisoned").config_path.clone();
        let legacy = std::env::temp_dir().join(name);
        let Some(dir) = config.as_deref().and_then(Path::parent) else {
            return Ok(legacy);
        };
        let dir = dir.join("ledger");
        std::fs::create_dir_all(&dir)?;
        let dest = dir.join(name);
        if !dest.try_exists()? && legacy.try_exists()? {
            // Carry forward unresolved records on upgrade. Never truncate the old journal.
            let file = std::fs::File::open(&legacy)?;
            file.try_lock().map_err(std::io::Error::from)?;
            let bytes = std::io::read_to_string(&file)?;
            uma_device::write_file_atomic(&dest, &bytes).map_err(std::io::Error::other)?;
        }
        Ok(dest)
    }

    pub(crate) fn cancel_input(&self, cancel: bool) {
        self.committer.read().expect("committer rwlock poisoned")
            .cancel_input.store(cancel, Ordering::Release);
    }

    fn stop_capture_worker(&self) -> std::sync::MutexGuard<'_, ()> {
        self.cancel_input(true);
        if let Some(mut worker) = self.take_capture_worker() {
            worker.stop();
        }
        let step = self.frame_step.lock().expect("frame step poisoned");
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            rt.end_follow(&self.runtime_views);
            rt.clear_ocr_cache();
            rt.invalidate_selections();
            rt.on_untrusted_handoff(true);
            rt.on_return_status(&SessionRunStatus::Idle);
        }
        self.cancel_input(false);
        step
    }

    pub fn start_capture_with_device(
        &self,
        instance_index: i32,
        device: Arc<dyn DevicePort>,
    ) -> CaptureSessionState {
        let Ok(_lifecycle) = self.reserve_device() else {
            return CaptureSessionState {
                last_error: Some(DEVICE_TRANSITION_BUSY.into()),
                ..self.capture_state.read().expect("capture state poisoned").clone()
            };
        };
        let _step = self.stop_capture_worker();
        let old = self.capture_state.read().expect("capture state poisoned").clone();
        // Injected streams may have a pre-attached executor. Never redirect
        // it to an active replacement or a different selected instance.
        let changed = old.instance_index >= 0 && old.instance_index != instance_index;
        if old.connected || changed {
            *self.executor.lock().expect("executor mutex poisoned") = None;
        }
        if old.backend.is_some() || changed {
            self.reset_capture_instance(&self.config_snapshot());
        }
        let tag = format!("mumu-{instance_index}");
        self.publish_capture_locked(instance_index, tag, device, None)
    }

    fn take_capture_worker(&self) -> Option<CaptureWorkerHandle> {
        self.capture_worker.lock().expect("capture_worker mutex poisoned").take()
    }

    fn capture_worker_context(&self) -> CaptureWorkerContext {
        CaptureWorkerContext {
            frame_step: Arc::clone(&self.frame_step),
            runtime: Arc::clone(&self.runtime),
            views: Arc::clone(&self.runtime_views),
            generation: self.runtime.lock().expect("runtime mutex poisoned").handoff.start_stream(),
            state: Arc::clone(&self.capture_state),
            broadcaster: Arc::clone(&self.frame_broadcaster),
            watch_tx: Arc::clone(&self.state_watch_tx),
            rev_seq: Arc::clone(&self.state_rev_seq),
            run_status: Arc::clone(&self.run_status),
            config: Arc::clone(&self.config),
            on_settled: self.settled_hook_with_hint(),
            stability_rois: self.stability_hook(),
            restart_emulator: self.lost_emulator_hook(),
        }
    }

    /// Both production backends hold device_lifecycle across selection and attach.
    pub(crate) fn replace_capture_locked(
        &self,
        settings: &uma_core::DeviceSettings,
        instance_tag: String,
        device: Arc<dyn DevicePort>,
        journal: &Path,
    ) -> Result<CaptureSessionState, String> {
        self.install_capture_locked(settings, instance_tag, device, journal, false, None)
    }

    fn install_capture_locked(
        &self,
        settings: &uma_core::DeviceSettings,
        instance_tag: String,
        device: Arc<dyn DevicePort>,
        journal: &Path,
        is_vm: bool,
        vm_endpoint: Option<&str>,
    ) -> Result<CaptureSessionState, String> {
        let path = self.device_ledger_path(journal).map_err(|e| e.to_string())?;
        let legacy = if is_vm {
            self.legacy_journals(&path, vm_endpoint)
                .map_err(|e| e.to_string())?
        } else {
            Default::default()
        };
        let old = self.capture_state.read().expect("capture state poisoned").clone();
        // A legacy review and its canonical VM have different owners at the same index.
        let same = old.connected
            && (old.instance_id.as_ref() == Some(&instance_tag)
                || (is_vm && old.instance_index == settings.instance_index));
        let open = || {
            let authority = self.committer.read().expect("committer poisoned");
            if let Some(review) = crate::ActionExecutor::open_legacy_review(
                &device,
                legacy,
                &authority,
                vm_endpoint.is_none(),
            )? {
                return Ok(review);
            }
            crate::ActionExecutor::open(Arc::clone(&device), &path, &authority)
                .map_err(|e| format!("初始化消费执行账本失败: {e}"))
        };
        // Preflight B before touching A. A same-target reconnect must first
        // release the exclusive lock on its existing journal.
        let (next, _step) = if same {
            {
                let _step = self.stop_capture_worker();
                self.detach_capture_locked();
            }
            (open()?, self.frame_step.lock().expect("frame step poisoned"))
        } else {
            (open()?, self.stop_capture_worker())
        };
        // An unbound session can start before its first stream. Never transfer
        // work from an existing capture, configured owner or prior observation.
        let previously_bound = old.backend.is_some()
            || (old.instance_index >= 0 && old.instance_index != settings.instance_index)
            || self.committer.read().expect("committer poisoned").latest().is_some()
            || self.executor.lock().expect("executor mutex poisoned").is_some();
        if previously_bound {
            self.reset_capture_instance(&self.config_snapshot());
        }
        {
            let recovery = &mut self.runtime.lock().expect("runtime mutex poisoned").recovery;
            recovery.bind_app(&settings.app_package, settings.app_cloned_index);
            recovery.bind_emulator(device.restarts_emulator());
        }
        Ok(self.publish_capture_locked(settings.instance_index, instance_tag, device, Some(next)))
    }

    fn publish_capture_locked(
        &self,
        instance_index: i32,
        instance_tag: String,
        device: Arc<dyn DevicePort>,
        executor: Option<crate::ActionExecutor<dyn DevicePort>>,
    ) -> CaptureSessionState {
        if let Some(next) = &executor {
            self.pause_on_recovered_spend(next);
        }
        {
            // execute_decision takes the same locks in this order. No stale
            // decision can see B's executor while A still owns the epoch.
            let mut authority = self.committer.write().expect("committer poisoned");
            authority.reset_instance(instance_tag.clone());
            if let Some(next) = executor {
                *self.executor.lock().expect("executor mutex poisoned") = Some(next);
            }
        }
        let fps = {
            let mut cfg = self.config.write().expect("config rwlock poisoned");
            cfg.device.instance_index = instance_index;
            cfg.device.capture_fps
        };
        let ctx = self.capture_worker_context();
        let worker = spawn_capture_worker(instance_index, instance_tag.clone(), device, ctx);
        *self.capture_worker.lock().expect("capture_worker mutex poisoned") = Some(worker);
        info!(instance_index, fps, "started device capture worker");
        let mut state = self.capture_state.write().expect("capture state poisoned");
        state.instance_id = Some(instance_tag);
        state.clone()
    }

    pub fn connect_mumu_capture(
        &self,
        instance_index: Option<i32>,
    ) -> Result<CaptureSessionState, String> {
        let _lifecycle = self.begin_connect()?;
        self.locate_mumu(uma_device::running_mumu_root)?;
        let _save = self.config_write_lock.lock().expect("config write lock poisoned");
        let mut dev_cfg = self.config_snapshot().device;
        let target = self.resolve_vm_target(instance_index)?;
        dev_cfg.instance_index = target.index;
        let dll = candidate_ipc_dlls(Path::new(&dev_cfg.mumu_root))
            .into_iter()
            .find(|p| p.is_file())
            .ok_or_else(|| format!("未在 {} 下找到 MuMu external_renderer_ipc.dll", dev_cfg.mumu_root))?;

        let session = Arc::new(
            MuMuIpcSession::connect(
                &dll,
                Path::new(&dev_cfg.mumu_root),
                dev_cfg.instance_index,
                &dev_cfg.app_package,
                dev_cfg.app_cloned_index,
            )
            .map_err(|e| format!("连接 MuMu #{} IPC 失败: {e}", dev_cfg.instance_index))?,
        );
        self.attach_vm_locked(dev_cfg, target, session)
    }

    pub(crate) fn attach_vm_locked(
        &self,
        mut settings: uma_core::DeviceSettings,
        target: crate::device_target::VmTarget,
        device: Arc<dyn DevicePort>,
    ) -> Result<CaptureSessionState, String> {
        settings.instance_index = target.index;
        let (identity, journal) = target.identity();
        self.install_capture_locked(&settings, identity, device, &journal, true, target.serial.as_deref())
    }

    pub fn disconnect_capture(&self) {
        if let Err(err) = self.try_disconnect_capture() {
            warn!(%err, "capture disconnect refused");
        }
    }

    pub fn try_disconnect_capture(&self) -> Result<(), &'static str> {
        let _lifecycle = self.reserve_device()?;
        let _step = self.stop_capture_worker();
        self.detach_capture_locked();
        info!("disconnected device capture worker");
        Ok(())
    }

    fn detach_capture_locked(&self) {
        *self.executor.lock().expect("executor mutex poisoned") = None;
        {
            let mut st = self.capture_state.write().expect("capture state poisoned");
            st.connected = false;
            st.instance_id = None;
            st.last_error = None;
        }
        let mut status = self.run_status.write().expect("run_status poisoned");
        if *status == SessionRunStatus::Running {
            *status = SessionRunStatus::paused("Capture disconnected");
        }
        self.notify_state_change();
    }

    pub fn shutdown_workers(&self) {
        let _lifecycle = self.device_lifecycle.lock().unwrap_or_else(|err| err.into_inner());
        drop(self.stop_capture_worker());
        {
            let mut views = self.runtime_views.write().expect("runtime views poisoned");
            let ready = &mut views.sidecars_ready;
            ready.ocr_engine = false;
        }
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            rt.ocr = None;
            rt.burst = Default::default();
        }
        drop(_lifecycle);
        self.diagnostics.shutdown();
        warn!("engine capture workers stopped");
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod ownership;

#[cfg(test)]
#[path = "capture_cancellation_tests.rs"]
mod cancellation_tests;
