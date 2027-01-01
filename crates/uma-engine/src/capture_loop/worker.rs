use super::*;
use super::preview::PreviewPacer;
use crate::runtime_loop::recovery::{CaptureLoss, PackageNotForeground};
use uma_vision::{AnchoredRegion, scene::is_prep_page};

const HEALTH_INTERVAL: Duration = Duration::from_secs(1);

/// A single fallback picture can be a display change while entering a race.
/// Only a newer picture at least one health interval later confirms the loss.
#[derive(Default)]
struct OwnerLoss {
    pending: Option<(u64, u64, Instant)>,
}

impl OwnerLoss {
    fn confirmed(&mut self, generation: u64, frame_id: Option<u64>, now: Instant) -> bool {
        let Some(id) = frame_id else {
            self.pending = None;
            return false;
        };
        let Some((_, last, since)) = self.pending.as_mut().filter(|(owner, ..)| *owner == generation) else {
            self.pending = Some((generation, id, now));
            return false;
        };
        if id <= *last {
            return false;
        }
        *last = id;
        now.saturating_duration_since(*since) >= HEALTH_INTERVAL
    }
}

fn prep_possible(scene: SceneId) -> bool {
    is_prep_page(scene) || matches!(scene, SceneId::Unknown | SceneId::SystemModal)
}

fn cached_prep(
    rt: &crate::runtime_parity::state::RuntimeController, frame: &Frame, mapper: &ViewportMapper,
) -> Option<(SceneId, Vec<AnchoredRegion>)> {
    let (cached, boxes) = rt.cached_ocr_frame.as_ref()?;
    if cached.frame_id != frame.frame_id || !Arc::ptr_eq(&cached.bytes, &frame.bytes) {
        return None;
    }
    let scene = rt.prep_header(frame, mapper, boxes)?;
    Some((scene, rt.stability_regions.get(&scene).cloned().unwrap_or_default()))
}

pub(super) struct CaptureWorkerContext {
    pub(super) frame_step: Arc<std::sync::Mutex<()>>,
    pub(super) runtime: Arc<std::sync::Mutex<crate::runtime_parity::state::RuntimeController>>,
    pub(super) views: Arc<RwLock<crate::runtime_parity::state::RuntimeViews>>,
    pub(super) generation: Arc<std::sync::atomic::AtomicU64>,
    pub(super) state: Arc<RwLock<CaptureSessionState>>,
    pub(super) broadcaster: Arc<crate::FrameBroadcaster>,
    pub(super) watch_tx: Arc<tokio::sync::watch::Sender<u64>>,
    pub(super) rev_seq: Arc<std::sync::atomic::AtomicU64>,
    pub(super) run_status: Arc<RwLock<SessionRunStatus>>,
    pub(super) config: Arc<RwLock<uma_core::AppConfig>>,
    pub(super) on_settled: SettledFrameHintHook,
    pub(super) stability_rois: StabilityProbeHook,
    pub(super) restart_emulator: LostEmulatorHook,
}

impl CaptureWorkerContext {
    fn capture_health(&self, loss: Option<CaptureLoss>, now: Instant) {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let running = *self.run_status.read().expect("run_status poisoned") == SessionRunStatus::Running;
        if loss.is_some() {
            rt.reset_scene_history();
            rt.burst.cancel();
            rt.chosen = None;
            if let Some(follow) = &mut rt.follow {
                follow.picture = None;
                let mut views = self.views.write().expect("runtime views poisoned");
                views.follow = Some(Default::default());
                views.follow_advice = None;
                views.latest_skill_plan = None;
                views.vision_parity = None;
            }
        }
        if !rt.recovery.capture_unavailable(loss.filter(|_| running), now) {
            return;
        }
        if loss == Some(CaptureLoss::Failed) {
            // The restart takes the runtime itself. The frame step keeps the player's stop out until then.
            drop(rt);
            if (self.restart_emulator)() {
                return;
            }
            rt = self.runtime.lock().expect("runtime mutex poisoned");
        }
        let status = SessionRunStatus::paused("Trusted capture unavailable for 90 seconds");
        rt.vision_tracker.trace_interruption(crate::runtime_loop::unix_now_ms(), SceneId::Unknown, "auto_pause", "capture_disconnected");
        rt.invalidate_selections();
        rt.on_untrusted_handoff(false);
        rt.on_return_status(&status);
        rt.notify_lifecycle(&status, crate::runtime_loop::unix_now_ms());
        *self.run_status.write().expect("run_status poisoned") = status;
    }

    fn scene_for_stability(
        &self, frame: &Frame, mapper: &ViewportMapper, chrome: &uma_vision::chrome::ChromeFacts,
        settling: &mut Settling,
    ) -> (SceneId, Option<u16>, Vec<AnchoredRegion>) {
        let raw = if mapper.is_full_width_landscape() {
            (SceneId::RaceResult, None, Vec::new())
        } else {
            (self.stability_rois)(frame, mapper, chrome)
        };
        if !prep_possible(raw.0) || chrome.career_bar.is_some() || chrome.cutscene_skip.is_some() {
            settling.prep_override = None;
        }
        raw
    }

    fn probe_animation(
        &self, frame: &Frame, mapper: &ViewportMapper, stability: &mut FrameStability, settling: &mut Settling,
    ) {
        use uma_vision::UniversalScreenHit as U;
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let notice = rt.animation_notice(frame, mapper);
        settling.prep_override = prep_possible(settling.scene)
            .then(|| cached_prep(&rt, frame, mapper))
            .flatten();
        match notice {
            Some(U::Loading) => {
                rt.universal_loading = true;
                stability.animation_probe = false;
            }
            Some(U::ConnectionError { .. }) => stability.settled = true,
            None if mapper.is_full_width_landscape() || rt.is_tournament_opening(frame, mapper) || rt.is_crane_game(frame, mapper) => stability.settled = true,
            _ => {}
        }
    }

    // No launcher pixels can establish a game observation. An unsettled heartbeat
    // reuses the normal ops dispatch, including lease, receipt and generation checks.
    fn package_lost(&self, frame: &Frame, mapper: &ViewportMapper, generation: u64) {
        if !self.config.read().expect("config poisoned").ops.auto_relaunch_game {
            return;
        }
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        if generation != rt.handoff.generation()
            || *self.run_status.read().expect("run status poisoned") != SessionRunStatus::Running
            || !rt.recovery.signal_fault(PackageNotForeground(frame.frame_id))
        {
            return;
        }
        rt.universal_loading = false;
        drop(rt);
        let health = FrameStability { settled: false, animation_probe: false, chrome: Some(Default::default()) };
        (self.on_settled)(frame, mapper, health, None, generation);
    }

    fn capture_fps(&self) -> u32 {
        self.config.read().expect("config rwlock poisoned").device.capture_fps
    }

    pub(super) fn notify(&self) {
        let next = self.rev_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.watch_tx.send(next);
    }

    /// Health travels on the state watch, independently of pixel observations.
    /// Notify immediately on loss/recovery and keep ticking during a sustained gap.
    fn report_capture(
        &self,
        frame: Option<(&Frame, u64)>,
        settled: bool,
        error: Option<String>,
        last_heartbeat: &mut Option<Instant>,
    ) -> bool {
        let mut st = self.state.write().expect("capture state poisoned");
        let first_frame = frame.is_some() && st.last_frame_id.is_none();
        if let Some((frame, version)) = frame {
            st.width = frame.width;
            st.height = frame.height;
            st.viewport_ver = version;
            st.last_frame_id = Some(frame.frame_id);
        }
        let changed = st.last_error != error;
        st.last_frame_stable = settled;
        st.last_error = error;
        let unavailable = st.last_error.is_some();
        let loss = unavailable.then(|| if frame.is_some() { CaptureLoss::Untrusted } else { CaptureLoss::Failed });
        if unavailable {
            st.last_scene = SceneId::Unknown;
        }
        drop(st);
        let due = unavailable && last_heartbeat.is_none_or(|t| t.elapsed() >= HEALTH_INTERVAL);
        let heartbeat = first_frame || changed || due;
        if heartbeat {
            self.capture_health(loss, Instant::now());
            *last_heartbeat = unavailable.then(Instant::now);
            self.notify();
        }
        heartbeat
    }
}

struct Settling {
    gate: StabilityGate,
    scene: SceneId,
    prev_frame: Option<Arc<Frame>>,
    region_count: usize,
    unsettled_since: Option<Instant>,
    safety_since: Option<Instant>,
    prep_override: Option<(SceneId, Vec<AnchoredRegion>)>,
}

impl Settling {
    fn gate_for(scene: SceneId) -> StabilityGate {
        StabilityGate::new(2.0, if is_prep_page(scene) { 2 } else { 1 })
    }

    fn new(scene: SceneId) -> Self {
        Self {
            gate: Self::gate_for(scene),
            scene,
            prev_frame: None,
            region_count: 0,
            unsettled_since: None,
            safety_since: None,
            prep_override: None,
        }
    }

    fn animation_ocr_due(&mut self, stability: &FrameStability, running: bool, fast: bool, now: Instant) -> bool {
        if !running || stability.settled {
            self.safety_since = None;
            return false;
        }
        let since = self.safety_since.get_or_insert(now);
        let due = if fast {
            stability.animation_probe
        } else {
            now.duration_since(*since) >= Duration::from_millis(1500)
        };
        if due {
            *since = now;
            return true;
        }
        false
    }

    fn update(&mut self, frame: &Arc<Frame>, mapper: &ViewportMapper, scene: SceneId,
              rois: &[AnchoredRegion]) -> bool {
        // Reuse a prior title only for pixel stability. The observer gets the current frame's hint.
        let (scene, rois) = match (scene, &self.prep_override) {
            (s, Some((prep, regions))) if prep_possible(s) => (*prep, regions.as_slice()),
            _ => (scene, rois),
        };
        // When a portrait row disappears, the new regions alone cannot
        // compare it with its last position. Start with the new layout.
        if scene != self.scene || rois.len() != self.region_count {
            self.region_count = rois.len();
            self.scene = scene;
            self.gate = Self::gate_for(scene);
            self.prev_frame = None;
        }
        self.prev_frame.replace(Arc::clone(frame))
            .and_then(|prev| self.gate.update_regions(&prev, frame, mapper, rois))
            .is_some_and(|(settled, _)| settled)
    }
}

fn sleep_responsive(
    total: Duration,
    stop_bg: &AtomicBool,
    service: &CaptureWorkerContext,
    was_running: bool,
    had_sub: bool,
) {
    let deadline = Instant::now() + total;
    while !stop_bg.load(Ordering::Acquire) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let now_running = matches!(
            *service.run_status.read().expect("run_status poisoned"),
            SessionRunStatus::Running
        );
        if (!was_running && now_running) || (!had_sub && service.broadcaster.has_subscribers()) {
            break;
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(50)));
    }
}

fn update_viewport(
    frame: &Frame,
    trusted: bool,
    mapper: &mut Option<ViewportMapper>,
    ver: &mut u64,
) -> bool {
    if mapper.as_ref().is_some_and(|m| {
        m.raw_width == frame.width
            && m.raw_height == frame.height
            && m.aspect_mode != AspectMode::Pillarbox
    }) {
        return false;
    }
    // Fallback pixels must never establish a cached playfield for the next trusted capture.
    let next = if trusted && frame.format == PixelFormat::Rgba8 {
        ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes)
    } else {
        ViewportMapper::from_size(frame.width, frame.height)
    };
    // A failed detection must revoke the previous mapping too.
    let next = next.ok();
    if *mapper == next {
        return false;
    }
    *mapper = next;
    *ver += 1;
    true
}

pub(super) fn spawn_capture_worker(
    instance_index: i32,
    instance_tag: String,
    device: Arc<dyn DevicePort>,
    service: CaptureWorkerContext,
) -> CaptureWorkerHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let backend = device.device_info().backend;

    {
        let mut st = service.state.write().expect("capture state poisoned");
        *st = CaptureSessionState {
            connected: true,
            instance_index,
            backend: Some(backend),
            ..CaptureSessionState::default()
        };
    }
    service.notify();

    let join = std::thread::Builder::new()
        .name(format!("uma-capture-{instance_index}"))
        .spawn(move || {
            let mut mapper: Option<ViewportMapper> = None;
            let mut viewport_ver = 0u64;
            let mut settling = Settling::new(SceneId::Unknown);
            let mut last_heartbeat: Option<Instant> = None;
            let mut owner_loss = OwnerLoss::default();
            let mut settled_generation = service.generation.load(Ordering::Acquire);
            let mut preview = PreviewPacer::default();
            let mut last_observed: Option<Instant> = None;
            let mut observe_every = Duration::ZERO;

            while !stop_bg.load(Ordering::Acquire) {
                let tick = Instant::now();
                let running = matches!(
                    *service.run_status.read().expect("run_status poisoned"),
                    SessionRunStatus::Running
                );
                let has_sub = service.broadcaster.has_subscribers();
                let gen_before = service.generation.load(Ordering::Acquire);
                let capture = device.capture_frame_with_trust();
                let gen_after = service.generation.load(Ordering::Acquire);
                if gen_before != gen_after || gen_before != settled_generation {
                    settled_generation = gen_after;
                    settling = Settling::new(SceneId::Unknown);
                    service.state.write().expect("capture state poisoned").last_frame_stable = false;
                    continue;
                }
                let missing = match &capture {
                    Ok((frame, false)) if running => Some(frame.frame_id),
                    _ => None,
                };
                let confirmed = owner_loss.confirmed(gen_before, missing, Instant::now());
                let stable = match capture {
                    Ok((frame, trusted)) => {
                        let curr = Arc::new(frame);
                        let same_size = mapper.as_ref()
                            .is_some_and(|m| m.raw_width == curr.width && m.raw_height == curr.height);
                        let until_observation = last_observed
                            .map_or(Duration::ZERO, |at| (at + observe_every).saturating_duration_since(tick));
                        if !running && same_size && !until_observation.is_zero() {
                            preview.offer(&service.broadcaster, &instance_tag, viewport_ver, &curr, tick);
                            // Observations wait for a picture tick: an extra capture between two ticks shows as a stutter.
                            let interval = preview.interval(service.capture_fps(), tick).unwrap_or(until_observation);
                            sleep_responsive(interval.saturating_sub(tick.elapsed()), &stop_bg, &service, running, has_sub);
                            continue;
                        }
                        last_observed = Some(tick);
                        let changed = update_viewport(&curr, trusted, &mut mapper, &mut viewport_ver);
                        let verified = mapper.as_ref().filter(|m| trusted && (m.pillarbox_verified || m.is_full_width_landscape()));
                        if changed {
                            service.runtime.lock().expect("runtime mutex poisoned").clear_ocr_cache();
                            preview.forget_picture();
                        }
                        if changed || verified.is_none() {
                            settling = Settling::new(SceneId::Unknown);
                        }
                        preview.offer(&service.broadcaster, &instance_tag, viewport_ver, &curr, tick);
                        let settled = if let Some(m) = verified {
                            let chrome = uma_vision::chrome::probe_chrome(&curr, m);
                            let (scene, tid, rois) = service.scene_for_stability(&curr, m, &chrome, &mut settling);
                            let settled = settling.update(&curr, m, scene, &rois);
                            let mut stability = FrameStability::sample(
                                settled, running, settling.scene, &mut settling.unsettled_since, tick,
                            );
                            stability.chrome = Some(chrome);
                            let fast = chrome.modal_header.is_some() || m.is_full_width_landscape();
                            if settling.animation_ocr_due(&stability, running, fast, tick) {
                                service.probe_animation(&curr, m, &mut stability, &mut settling);
                            }
                            (service.on_settled)(&curr, m, stability, Some((scene, tid)), gen_before);
                            settled
                        } else {
                            false
                        };
                        let error = verified.is_none().then(|| if trusted {
                            "unverified capture viewport".to_owned()
                        } else {
                            "unverified capture owner".to_owned()
                        });
                        let heartbeat = service.report_capture(Some((&curr, viewport_ver)), settled, error, &mut last_heartbeat);
                        if heartbeat && confirmed && let Some(m) = &mapper {
                            service.package_lost(&curr, m, gen_before);
                        }
                        settled
                    }
                    Err(err) => {
                        settling = Settling::new(SceneId::Unknown);
                        service.report_capture(None, false, Some(err.to_string()), &mut last_heartbeat);
                        sleep_responsive(
                            Duration::from_millis(250),
                            &stop_bg,
                            &service,
                            running,
                            has_sub,
                        );
                        continue;
                    }
                };
                let configured_fps = service.capture_fps();
                let following = service.runtime.lock().expect("runtime mutex poisoned").follow.is_some();
                let watched = has_sub || service.watch_tx.receiver_count() > 0 || following;
                observe_every = Duration::from_millis(compute_capture_interval_ms(
                    configured_fps,
                    running,
                    following,
                    watched,
                    stable,
                ));
                let interval = preview.interval(configured_fps, tick).filter(|_| !running)
                    .map_or(observe_every, |quick| quick.min(observe_every));
                sleep_responsive(interval.saturating_sub(tick.elapsed()), &stop_bg, &service, running, has_sub);
            }
        })
        .expect("spawn uma-capture thread");

    CaptureWorkerHandle {
        stop,
        join: Some(join),
    }
}

#[cfg(test)]
#[path = "../../tests/p1a/capture.rs"]
mod p1a_capture;
#[cfg(test)]
mod follow_replay;
#[cfg(test)]
mod lost_emulator_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loss_heartbeat_pauses_without_a_frame_and_recovery_starts_a_new_interval() {
        let svc = EngineService::new(Default::default());
        let ctx = svc.capture_worker_context();
        *ctx.run_status.write().unwrap() = SessionRunStatus::Running;
        let start = Instant::now();
        let heartbeat = |loss, seconds| ctx.capture_health(loss, start + Duration::from_secs(seconds));
        let failed = Some(CaptureLoss::Failed);
        heartbeat(failed, 0);
        heartbeat(None, 89);
        heartbeat(failed, 90);
        heartbeat(failed, 179);
        assert_eq!(*ctx.run_status.read().unwrap(), SessionRunStatus::Running);
        heartbeat(failed, 180);
        assert!(matches!(&*ctx.run_status.read().unwrap(),
            SessionRunStatus::Paused { reason, .. } if reason.contains("capture unavailable")));
        assert!(ctx.state.read().unwrap().last_frame_id.is_none());
    }
}
