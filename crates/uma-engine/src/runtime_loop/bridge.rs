use super::*;

#[derive(Clone)]
pub(super) struct RuntimeFrameBridge {
    pub(super) frame_step: Arc<Mutex<()>>,
    pub(super) solve: crate::runtime_solve::SolveRuntime,
    pub(super) catalog: Arc<RwLock<Option<Arc<uma_brain::GameCatalog>>>>,
    pub(super) committer: Arc<RwLock<StateCommitter>>,
    pub(super) executor: Arc<Mutex<Option<ActionExecutor<dyn uma_core::DevicePort>>>>,
    pub(super) run_status: Arc<RwLock<SessionRunStatus>>,
    pub(super) capture_state: Arc<RwLock<CaptureSessionState>>,
    pub(super) frame_observer: Arc<RwLock<Option<crate::FrameObserver>>>,
    pub(super) runtime: Arc<Mutex<RuntimeController>>,
    pub(super) runtime_views: Arc<RwLock<RuntimeViews>>,
    pub(super) diagnostics: Arc<DiagnosticRecorder>,
    pub(super) watch_tx: Arc<tokio::sync::watch::Sender<u64>>,
    pub(super) rev_seq: Arc<AtomicU64>,
}

pub(super) struct FrameOrigin {
    pub(super) scene_hint: Option<(SceneId, Option<u16>)>,
    pub(super) capture_generation: Option<u64>,
    pub(super) animation_probe: bool,
    pub(super) chrome: Option<uma_vision::chrome::ChromeFacts>,
}

pub(super) struct Observation {
    pub(super) scene: SceneId,
    pub(super) tag: Option<u16>,
    pub(super) controls: crate::ObservedControls,
    pub(super) available: bool,
    pub(super) playback: Option<crate::career_playback::Candidate>,
}

impl RuntimeFrameBridge {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe_frame(
        &self, frame: &Frame, mapper: &ViewportMapper, stable: bool, supplied: bool,
        cfg: &AppConfig, hint: Option<(SceneId, Option<u16>)>,
        chrome: &uma_vision::chrome::ChromeFacts, auto: bool,
    ) -> Observation {
        let pending = self.executor.lock().expect("executor poisoned")
            .as_ref().is_some_and(|ex| ex.ledger().active().is_some() && !ex.resumed_on_sight());
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let running = *self.run_status.read().expect("run status poisoned") == SessionRunStatus::Running;
        let hint = hint.unwrap_or_else(|| rt.scene_hint(frame, mapper, chrome));
        let prior = rt.recovery.previous_scene().or(rt.last_known_scene);
        let mut playback = if running && auto && rt.owns_career_navigation(cfg, pending) {
            rt.playback.classify(chrome, hint.0, prior, cfg.prep.time_saver_mode)
        } else { None };
        // Never discard evidence already read for this frame by a network probe.
        let protected = |rt: &RuntimeController| rt.cached_ocr_frame.as_ref().is_some_and(|(f, boxes)| {
            f.frame_id == frame.frame_id && Arc::ptr_eq(&f.bytes, &frame.bytes)
                && (uma_vision::structural_screen::has_protected_modal_text(boxes)
                    || uma_vision::structural_screen::classify_modal_ocr(frame, mapper, boxes).is_some())
        });
        let bypass = !supplied && playback.is_some_and(|p| p.bypass_ocr(hint.0)) && !protected(&rt);
        let (scene, tag) = if stable && !bypass {
            rt.recognize_settled_scene_with_hint(frame, mapper, hint, chrome)
        } else { (SceneId::Unknown, None) };
        if let Some(candidate) = playback {
            let text = rt.cached_ocr_frame.as_ref().filter(|(f, _)| {
                stable && f.frame_id == frame.frame_id && Arc::ptr_eq(&f.bytes, &frame.bytes)
            }).map(|(_, boxes)| boxes.as_slice());
            playback = candidate.verify_bubble(mapper, text);
        }
        if playback.is_some() && !bypass && (protected(&rt) || (stable && scene != hint.0)) {
            playback = None;
        }
        drop(rt);
        let observer = self.frame_observer.read().expect("frame observer poisoned").clone();
        let available = supplied || observer.is_some() || bypass
            || tag == Some(crate::runtime_parity::state::AUTH_HOLD_SUBPAGE);
        let controls = match observer {
            Some(observe) if !supplied && !bypass => observe(frame, mapper, stable, scene),
            _ => Default::default(),
        };
        Observation { scene, tag, controls, available, playback }
    }

    /// Event texts pass while the picture still moves, so every frame is looked at.
    pub(super) fn observe_event_text(&self, frame: &Frame, mapper: &ViewportMapper) {
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let Some(turn) = rt.vision_tracker.bundle.as_ref().map(|b| b.turn) else { return };
        let RuntimeController { vision_tracker, ocr, follow, .. } = &mut *rt;
        vision_tracker.observe_event_text(
            frame.captured_at_ms, uma_vision::event_panel::probe_event_panel(frame, mapper),
            |panel| {
                let ocr = ocr.as_ref()?;
                let lines = panel.read_effects(frame, ocr)?;
                if let Some(follow) = follow && uma_vision::event_panel::rest_result(frame, mapper, ocr, &lines) {
                    follow.note_rest(turn);
                }
                Some(lines)
            },
        );
    }

    pub(super) fn reconcile_consult(&self, controls: &crate::ObservedControls, key: &str, now_ms: u64) {
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let RuntimeController { vision_tracker, vision_sweeper, router, .. } = &mut *rt;
        let (rem, cols) = crate::vision_career_uaf::on_consult_reconciled(
            vision_tracker, vision_sweeper, controls, key,
        );
        router.uaf.on_reconciled(key, rem, cols);
        router.note_sweep_progress(now_ms);
    }

    pub(super) fn frame_generation(
        &self,
        captured: Option<u64>,
        frame_id: u64,
        supplied: bool,
    ) -> Option<u64> {
        // The explicit settled-observation API supplies its own controls synchronously.
        // Only the capture worker may feed raw pixels into the connected observer.
        if !supplied
            && captured.is_none()
            && self
                .capture_state
                .read()
                .expect("capture state poisoned")
                .connected
        {
            return None;
        }
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        match captured {
            Some(generation) => rt.handoff.begin(generation, frame_id).then_some(generation),
            None => Some(rt.handoff.generation()),
        }
    }

    pub(super) fn step_observation_with_hint(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        stable: bool,
        supplied: Option<(&FlowInput<'_>, Option<&DailyObservation<'_>>)>,
        now_ms: u64,
        scene_hint: Option<(SceneId, Option<u16>)>,
    ) {
        self.step_observation(
            frame,
            mapper,
            stable,
            supplied,
            now_ms,
            FrameOrigin {
                scene_hint,
                capture_generation: None,
                animation_probe: false,
                chrome: None,
            },
        );
    }

    pub(super) fn notify(&self) {
        let next = self.rev_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.watch_tx.send(next);
    }

    pub(super) fn record_diag(
        &self,
        ts_ms: u64,
        game: Option<&CommittedSnapshot>,
        scene: SceneId,
        summary: String,
        stall: StallLevel,
        note: String,
    ) {
        self.diagnostics.record(DiagnosticEvent {
            ts_ms,
            instance_id: game.map(|g| g.identity.instance_id.clone()),
            run_id: game.map(|g| g.identity.run_id.clone()),
            commit_seq: game.map(|g| g.identity.commit_seq.0),
            scene,
            action_summary: summary,
            stall_level: stall,
            note,
        });
    }
}

impl EngineService {
    pub fn step_settled_observation(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        stable: bool,
        flow_input: &FlowInput<'_>,
        daily_obs: Option<&DailyObservation<'_>>,
        now_ms: u64,
    ) {
        self.runtime_bridge().step_observation_with_hint(
            frame,
            mapper,
            stable,
            Some((flow_input, daily_obs)),
            now_ms,
            None,
        );
    }

    pub fn step_observed_frame(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        stable: bool,
        now_ms: u64,
    ) {
        self.runtime_bridge()
            .step_observation_with_hint(frame, mapper, stable, None, now_ms, None);
    }

    pub(super) fn runtime_bridge(&self) -> RuntimeFrameBridge {
        RuntimeFrameBridge {
            frame_step: Arc::clone(&self.frame_step),
            solve: self.solve_runtime(),
            catalog: Arc::clone(&self.catalog),
            committer: Arc::clone(&self.committer),
            executor: Arc::clone(&self.executor),
            run_status: Arc::clone(&self.run_status),
            capture_state: Arc::clone(&self.capture_state),
            frame_observer: Arc::clone(&self.frame_observer),
            runtime: Arc::clone(&self.runtime),
            runtime_views: Arc::clone(&self.runtime_views),
            diagnostics: Arc::clone(&self.diagnostics),
            watch_tx: Arc::clone(&self.state_watch_tx),
            rev_seq: Arc::clone(&self.state_rev_seq),
        }
    }

    #[cfg(test)]
    pub(crate) fn settled_hook(&self) -> crate::capture_loop::SettledFrameHook {
        let bridge = self.runtime_bridge();
        Arc::new(move |frame, mapper, stable| {
            bridge.step_observation_with_hint(frame, mapper, stable, None, unix_now_ms(), None);
        })
    }

    pub(crate) fn settled_hook_with_hint(&self) -> crate::capture_loop::SettledFrameHintHook {
        let bridge = self.runtime_bridge();
        Arc::new(move |frame, mapper, stability, hint, generation| {
            let origin = FrameOrigin {
                scene_hint: hint,
                capture_generation: Some(generation),
                animation_probe: stability.animation_probe && !stability.settled,
                chrome: stability.chrome,
            };
            let started = std::time::Instant::now();
            bridge.step_observation(
                frame,
                mapper,
                stability.settled,
                None,
                unix_now_ms(),
                origin,
            );
            tracing::debug!(settled = stability.settled, ms = started.elapsed().as_millis() as u64, "frame step");
        })
    }

    /// Called with the frame step held. Returns whether a restart is on its way.
    pub(crate) fn lost_emulator_hook(&self) -> crate::capture_loop::LostEmulatorHook {
        let bridge = self.runtime_bridge();
        Arc::new(move || bridge.restart_lost_emulator(unix_now_ms()))
    }

    pub(crate) fn stability_hook(&self) -> crate::capture_loop::StabilityProbeHook {
        let runtime = Arc::clone(&self.runtime);
        Arc::new(move |frame, mapper, chrome| {
            let rt = runtime.lock().expect("runtime mutex poisoned");
            let (scene, tid) = rt.scene_hint(frame, mapper, chrome);
            let page = rt.page_shown(frame, mapper, scene);
            let mut rois = rt.stability_regions.get(&page).cloned().unwrap_or_default();
            if page == SceneId::Training && let Some(layout) = &rt.uaf_layout {
                rois.extend(layout.portrait_cores(frame, mapper));
            }
            (scene, tid, rois)
        })
    }
}
