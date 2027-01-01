//! Settled-frame pure-vision runtime loop connecting observations, flows, diagnostics, and execution.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use crate::runtime_parity::state::{RuntimeController, RuntimeViews};
use uma_core::{
    ActionIntent, AppConfig, Frame, InputLease, ScenarioKind, SceneId, StateSource, ViewportMapper,
};
use uma_vision::ScreenSnapshot;
use crate::{
    ActionExecutor, CaptureSessionState, CommittedSnapshot, DailyObservation, DiagnosticEvent,
    DiagnosticRecorder, EngineService, FlowDecision, FlowInput, ScenarioContext,
    SessionRunStatus, StallLevel, StallReport, StateCommitter,
};

pub(crate) fn unix_now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

mod bridge;
pub(crate) mod burst;
pub(crate) mod confirm;
mod daily;
mod follow;
mod dispatch;
pub(crate) mod emulator;
mod boundary;
mod parity_wiring;
pub(crate) mod pre_career;
pub(crate) mod recovery;
mod rules;
pub(crate) use rules::{bind_alarm_history, bind_alarm_page, by_hand::SkillStop};
mod standalone;
pub(crate) mod stop_proof;
#[cfg(test)]
mod tests;
use bridge::{FrameOrigin, RuntimeFrameBridge};
use dispatch::{DispatchFrame, FrameOutcome, observed_decision};
pub use parity_wiring::{OwnedSideStoryObs, ParityFrameControls};
pub(crate) use parity_wiring::RuntimeParityState;

impl RuntimeFrameBridge {
    fn step_observation(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        stable: bool,
        supplied: Option<(&FlowInput<'_>, Option<&DailyObservation<'_>>)>,
        now_ms: u64,
        origin: FrameOrigin,
    ) {
        let started = std::time::Instant::now();
        let FrameOrigin { scene_hint, capture_generation, chrome, animation_probe } = origin;
        let (active_source, active_epoch, lease, generation, prev_game, mut cfg) = {
            let _step = self.frame_step.lock().expect("frame step poisoned");
            let Some(generation) = self.frame_generation(capture_generation, frame.frame_id, supplied.is_some()) else { return };
            if supplied.is_none() { self.observe_event_text(frame, mapper); }
            let cfg = self.solve.with_config(Clone::clone);
            if self.runtime.lock().expect("runtime mutex poisoned").follow.is_some() {
                self.observe_follow(frame, mapper, stable, scene_hint, generation, &cfg, chrome);
                return;
            }
            if supplied.is_none() && (self.step_burst(frame, mapper, now_ms)
                || self.step_chosen(frame, mapper, stable, &cfg, now_ms)) {
                return;
            }
            let c = self.committer.read().expect("committer rwlock poisoned");
            (c.active_source(), c.current_epoch(), c.input_lease(), generation, c.latest().cloned(), cfg)
        };

        let chrome = chrome.unwrap_or_else(|| uma_vision::chrome::probe_chrome(frame, mapper));
        let bridge::Observation {
            scene: recognized_scene, tag: recognized_subpage, mut controls, available: controls_available, playback,
        } = self.observe_frame(frame, mapper, stable, supplied.is_some(), &cfg, scene_hint, &chrome,
            active_source == StateSource::Vision && lease == InputLease::Auto);
        let auth_hold = recognized_subpage == Some(crate::runtime_parity::state::AUTH_HOLD_SUBPAGE);
        // Hold frame_step from revalidation through dispatch, including preview taps.
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let playback = {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            if !rt.handoff.current(generation, capture_generation.map(|_| frame.frame_id)) { return; }
            let hint = scene_hint.map_or(SceneId::Unknown, |h| h.0);
            let scene = if recognized_scene == SceneId::Unknown { hint } else { recognized_scene };
            if supplied.is_none() && active_source == StateSource::Vision && lease == InputLease::Auto {
                rt.result_candidate(frame, mapper, now_ms, scene, &chrome, &controls).or(playback)
            } else { playback }
        };
        // A negative animation sample breaks debounce, but its hint is HUD-only.
        if animation_probe && playback.is_none() {
            self.runtime.lock().expect("runtime poisoned").playback.sample(frame.frame_id, now_ms, &chrome, None);
            if let Some((scene, _)) = scene_hint {
                self.capture_state.write().expect("capture state poisoned").last_scene = scene;
            }
            return;
        }
        let mut committed_any = false;
        let capture_instance = {
            let c = self.committer.read().expect("committer rwlock poisoned");
            let owner = |g: &CommittedSnapshot| (g.identity.clone(), g.turn);
            if c.current_epoch() != active_epoch || c.input_lease() != lease
                || c.latest().map(owner) != prev_game.as_ref().map(owner)
            {
                return;
            }
            c.instance_id().to_owned()
        };
        let run_st = self.run_status.read().expect("run_status poisoned").clone();
        let mut parity = std::mem::take(&mut controls.parity);
        let running = run_st == SessionRunStatus::Running;
        // Cold startup navigation precedes ownership. Still reject any explicit mismatch.
        let continuation_frame = stable && !matches!(recognized_scene, SceneId::StartupLogo | SceneId::TitleStart)
            && (recognized_scene != SceneId::Unknown || supplied.is_some());
        let mut scope_error = None;
        let mut rolled = false;
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            let observed = parity.account_id.as_deref().filter(|_| stable);
            // The daily suite starts from any page and finds its own way Home.
            let capture = (recognized_scene == SceneId::Home || rt.daily.is_some()).then_some((&*capture_instance, active_epoch));
            if let Err(error) = rt.observe_account(observed, now_ms, running && continuation_frame, capture) {
                if !running && observed.is_some() {
                    rt.hold_account_error(error.clone());
                }
                scope_error = Some(error);
            }
            parity.account_id.clone_from(&rt.account_id);
        }
        let kept_trainee = recognized_scene == SceneId::SystemModal && recognized_subpage == Some(0xF315);
        if stable && kept_trainee {
            let rt = self.runtime.lock().expect("runtime mutex poisoned");
            parity.final_five_status = rt.ocr.as_ref()
                .and_then(|ocr| uma_vision::structural_screen::finished_stats(frame, mapper, ocr))
                .map(|values| values.map(Some));
        } else if matches!(recognized_scene, SceneId::FactorResult | SceneId::FactorConfirm) {
            parity.final_five_status = controls.hud_turn.as_ref().map(|hud| hud.five_status);
        }
        if stable {
            self.capture_state
                .write()
                .expect("capture state poisoned")
                .last_scene = recognized_scene;
        }
        let visual_confident = stable && recognized_scene != SceneId::Unknown;
        let screen = ScreenSnapshot {
            frame_id: frame.frame_id,
            scene: recognized_scene,
            confidence: if visual_confident { 1.0 } else { 0.0 },
            stable,
        };
        self.runtime_views.write().expect("runtime views poisoned").veteran_candidates =
            crate::VeteranCandidatePage::observe(&screen, controls.veteran_screen.as_ref(), &cfg.veteran_retain);
        if active_source == StateSource::Vision && visual_confident && scope_error.is_none() {
            committed_any |= rules::observe_and_propose_vision(
                &self.committer, &self.runtime, prev_game.as_ref(), active_epoch,
                ScenarioKind::Uaf, &screen, &controls,
            );
        }

        let observed_flow = controls.as_flow_input();
        let observed_daily = controls.daily.as_ref().map(|d| d.as_borrowed());
        let (flow_input, daily_obs) = supplied.unwrap_or((&observed_flow, observed_daily.as_ref()));
        let (mut game, mut vitals) = {
            let c = self.committer.read().expect("committer rwlock poisoned");
            (c.latest().cloned(), c.observed_vitals)
        };
        let (turn_evidence, pending_rewind, daily_runner_active) = {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            let open = self.executor.lock().expect("executor poisoned").as_ref().and_then(|ex| ex.ledger().active().cloned());
            let evidence = rt.unpaid_skills(game.as_ref(), &screen, &controls, frame.captured_at_ms)
                .or_else(|| rt.lost_taps.observe(open.as_ref()?, game.as_ref()?, &screen, &controls, frame.captured_at_ms))
                .or_else(|| rt.router.uaf.pre_swap_colors().map(crate::runtime_parity::receipts::TurnEvidence::Consult));
            (evidence, active_source == StateSource::Vision
                && rt.daily.is_none() && rt.standalone.is_none() && rt.vision_tracker.is_pending_rewind(),
                rt.daily.is_some() || rt.detached_daily.is_some())
        };
        let blocked = pending_rewind || scope_error.is_some();
        let request_open = recognized_scene == SceneId::ConnectionError || self.runtime.lock().expect("runtime mutex poisoned").universal_loading;
        if request_open && let Some(ex) = self.executor.lock().expect("executor poisoned").as_mut() {
            ex.note_request_open(frame.frame_id);
        }
        let (reconciled_tx, pending_tx) = pre_career::reconcile_active_tx(
            &self.committer, &self.executor, game.as_ref().filter(|_| !blocked), &screen,
            daily_obs, flow_input, &controls, turn_evidence, daily_runner_active, uma_core::ServerRegion::Cn,
        );
        let awaiting_receipt = blocked || pending_tx.is_some();
        // The page a reopened game shows settles a training or a swap. Real spending needs its own receipt.
        let blocking_receipt = blocked || pending_tx.as_ref().is_some_and(|tx| !tx.settles_on_sight());
        let receipt_resumed = pending_tx.is_some()
            && self.executor.lock().expect("executor poisoned").as_ref().is_some_and(|ex| ex.resumed_on_sight());
        let playback_held = blocked || (pending_tx.is_some() && !receipt_resumed);
        let reconciled_spend = reconciled_tx.is_some();
        if let Some(key) = reconciled_tx.as_ref().and_then(|tx| tx.uaf_consult_key.as_ref()) {
            self.reconcile_consult(&controls, key, now_ms);
            if active_source == StateSource::Vision && stable && recognized_scene != SceneId::Unknown {
                committed_any |= rules::observe_and_propose_vision(
                    &self.committer, &self.runtime, game.as_ref(), active_epoch, ScenarioKind::Uaf, &screen, &controls,
                );
                let c = self.committer.read().expect("committer rwlock poisoned");
                game = c.latest().cloned();
                vitals = c.observed_vitals;
            }
        }
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            rt.observe_page(&screen, parity.official_auto.as_ref(), now_ms);
            if let Some(evolution) = &controls.skill_evolution {
                rt.vision_tracker.trace_evolution(screen.frame_id, evolution, &cfg);
            }
            // The game shows the trainee only after the server has taken the factors.
            if stable && kept_trainee && let Some(career) = rt.vision_factor_carousel.accepted_career().cloned() {
                rt.note_return_home(&career, screen.frame_id);
            }
            rt.untitled_event.observe(screen.scene, &controls);
            if let Some(receipt) = &reconciled_tx {
                rt.on_shop_receipt(receipt, screen.scene);
                rt.on_sighted(receipt);
                if let Some(progress) = rt.resolve_daily_receipt(&receipt.action_key) {
                    self.runtime_views.write().expect("runtime views poisoned").daily_progress = progress;
                }
            }
            if continuation_frame && scope_error.is_none() {
                match rt.sync_continuation(&cfg, now_ms, awaiting_receipt) {
                    Ok(changed) => rolled = changed,
                    Err(reason) => scope_error = Some(reason),
                }
            }
            if let Some(g) = game.as_ref().filter(|g| g.scenario == ScenarioKind::Uaf && g.fresh && !pending_rewind) {
                if let Some(result) = rt.vision_race.confirm_turn_change(g) {
                    rt.vision_tracker.uaf.history.record_race(result);
                }
                crate::runtime_solve::bind_uaf_dates(
                    g, &rt.vision_tracker, &rt.aptitudes, &mut cfg.races, rt.catalog.as_deref(),
                );
            }
        }
        let summary;
        let mut playback_tap = false;
        let mut outcome = {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            let career_auto = run_st == SessionRunStatus::Running && lease == InputLease::Auto
                && rt.daily.is_none() && rt.standalone.is_none();
            let can_act = career_auto && !rolled && visual_confident && !rt.universal_loading && controls_available
                && game.as_ref().is_some_and(|g| g.fresh);
            summary = if pending_rewind || scope_error.is_some() || awaiting_receipt { None } else {
                parity_wiring::observe_return(&mut rt, game.as_ref(), &screen, &cfg, &mut parity, can_act)
            };
            if let Some(used) = reconciled_tx.as_ref().and_then(|r| r.alarm) {
                rt.vision_tracker.note_alarm_receipt(used);
            }
            let ops_screen = if stable
                && recognized_scene == SceneId::Unknown
                && let Some(obs) =
                    daily_obs.filter(|obs| obs.stable && obs.scene != SceneId::Unknown)
            {
                ScreenSnapshot {
                    scene: obs.scene,
                    ..screen
                }
            } else {
                screen.clone()
            };
            let dl = rt.universal_loading || daily_obs.is_some_and(|d| d.downloading);
            if dl && let Some(shown) = rt.download_progress(frame) && rt.recovery.note_download_progress(shown, now_ms) {
                rt.router.note_sweep_progress(now_ms);
            }
            let crashed = rt.recovery.observe_ops_frame(
                running, frame, ops_screen.scene, game.as_ref(), dl, now_ms,
            );
            let (ops_label, ops_intent) = rt.ops_intent(crate::runtime_parity::state::OpsFrame {
                screen: &ops_screen, subpage: recognized_subpage, button: controls.login_exit.or(flow_input.continue_button), login_exit: controls.login_exit.is_some(),
                takeover: auth_hold || flow_input.account_takeover_detected
                    || daily_obs.is_some_and(|d| d.account_takeover_detected),
                crashed, pending:blocking_receipt, now_ms, delay:cfg.ops.network_retry_delay_secs,
            });
            let mut views = self.runtime_views.write().expect("runtime views poisoned");
            if views.ops_decision != ops_label {
                views.ops_decision.clone_from(&ops_label);
                committed_any = true;
            }
            drop(views);
            let trusted = active_source == StateSource::Vision && visual_confident
                && !pending_rewind && scope_error.is_none() && !rolled;
            if trusted && let Some(g) = game.as_ref().filter(|g| g.fresh) {
                crate::vision_aptitudes::sync_aptitudes(&mut rt, g, screen.scene, &controls, awaiting_receipt);
            }
            let candidate = playback.filter(|_| career_auto && scope_error.is_none() && !rolled && controls_available
                && ops_intent.is_none() && !dl && !flow_input.account_takeover_detected
                && rt.owns_career_navigation(&cfg, playback_held));
            let dispatch_ms = now_ms.saturating_add(started.elapsed().as_millis() as u64);
            let playback_action = rt.playback.sample(frame.frame_id, dispatch_ms, &chrome, candidate);
            // Account, login, device and daily stops are decisions, not unread pages.
            let career_page = running && scope_error.is_none() && ops_intent.is_none()
                && rt.daily.is_none() && rt.standalone.is_none();
            let mut result = if let Some(reason) = scope_error {
                FrameOutcome::simple(None, ActionIntent::Stop { reason }, None)
            } else if rolled {
                FrameOutcome::wait("reobserve after schedule or profile change")
            } else if !controls_available {
                FrameOutcome::wait("vision controls unavailable")
            } else if ops_label.as_deref() == Some("RelaunchGame") && running && lease == InputLease::Auto && !blocking_receipt {
                stop_proof::restart_stalled(&mut rt, now_ms)
            } else if let Some(intent) = ops_intent {
                let decision = game
                    .as_ref()
                    .map(|g| observed_decision(g, &screen, &intent, "ops"));
                FrameOutcome::simple(decision, intent, None)
            } else if screen.scene == SceneId::SystemModal
                && pending_tx.as_ref().is_some_and(|tx| tx.action_key.starts_with("evolve-"))
            {
                FrameOutcome::wait("await evolution receipt reconciliation")
            } else if rt.daily.is_some() {
                let may_restart = cfg.ops.auto_relaunch_game && !blocking_receipt && lease == InputLease::Auto;
                daily::decide(&mut rt, &run_st, &screen, dl, daily_obs, &controls, &parity, &cfg, game.as_ref(), now_ms, may_restart)
            } else if run_st != SessionRunStatus::Running {
                FrameOutcome::wait("session paused or idle")
            } else if rt.standalone.is_some() {
                self.step_tool(&mut rt, &screen, game.as_ref(), &controls, &parity, now_ms)
            } else if pending_rewind {
                FrameOutcome::wait("await provisional turn rewind confirmation")
            } else if let Some(intent) = playback_action {
                playback_tap = matches!(intent, ActionIntent::Tap { .. });
                FrameOutcome::simple(None, intent, None)
            } else if let Some(g) = game.as_ref().filter(|g| g.fresh) {
                if screen.scene == SceneId::CareerPlayback && !rt.owns_career_navigation(&cfg, playback_held) {
                    FrameOutcome::wait("await playback ownership")
                } else {
                let mut ctx = ScenarioContext::new(g, &screen, &cfg, now_ms);
                ctx.style_aptitudes = rt.aptitudes.project_style_aptitudes();
                ctx.current_frame = Some(frame);
                ctx.official_page = parity.official_auto.as_ref();
                ctx.scene_subpage = recognized_subpage;
                ctx.downloading = rt.universal_loading;
                ctx.skipped_optional_race_turn = rt.vision_race.is_turn_skipped(&g.identity.run_id, g.turn);
                ctx.goal_fan_urgency = controls.goal_fan_urgency;
                ctx.planned_race_turns = uma_brain::resolve_planned_race_turns(
                    &cfg.races,
                    g.scenario,
                    self.catalog.read().expect("catalog poisoned").as_deref(),
                );
                rules::bind_pre_sweep(&mut ctx, &rt.vision_tracker, &controls, vitals);
                ctx.awaiting_receipt = awaiting_receipt;
                ctx.receipt_resumed = receipt_resumed;
                ctx.last_skill_visit = rt.vision_tracker.last_skill_visit(g.valid_turn());
                ctx.flow_input = flow_input.clone();
                let observed_event_decision = pre_career::observed_event_decision(
                    g,
                    screen.scene,
                    &controls,
                    rt.catalog.as_deref(),
                    &rt.vision_tracker,
                    &cfg,
                );
                ctx.event_decision = observed_event_decision.as_ref();
                ctx.event_title_due = rt.untitled_event.title_due();

                let turn_res = rules::drive_vision_turn(
                    self.solve.uaf_solver().as_ref(), &self.runtime_views, &mut rt, &mut ctx, &controls, frame, mapper, now_ms,
                );
                if rt.vision_skill_shop.take_plan_dirty() {
                    committed_any = true;
                }
                if let Some((intent, stall)) = turn_res {
                    let dec = FlowDecision {
                        identity: g.identity.clone(), frame_id: screen.frame_id, intent: intent.clone(), stall: stall.clone(),
                    };
                    FrameOutcome::simple(Some(dec), intent, Some(stall))
                } else {
                    rules::bind_turn(&mut ctx, &rt.vision_tracker, &controls, vitals, rt.catalog.as_deref());
                    if screen.scene == SceneId::PrepLegacy {
                        crate::vision_prep_legacy::bind_prep_legacy(
                            &mut ctx,
                            frame,
                            mapper,
                            &controls,
                            &mut rt.legacy_list,
                            controls.trainee_index.as_deref(),
                        );
                    } else {
                        crate::vision_prep::bind_vision_prep_with_indexes(
                            &mut ctx, frame, mapper, &controls, rt.catalog.as_deref(),
                            controls.trainee_index.as_deref(), controls.support_index.as_deref(),
                        );
                    }
                    rules::bind_alarm_history(&mut ctx, &rt);
                    let uaf_state_snap = rt.vision_tracker.bundle.as_ref().and_then(|b| b.uaf_state.clone());
                    ctx.uaf_state = uaf_state_snap.as_ref();
                    let decision = rt.vision_tracker.uaf.reading.decided.as_ref().map(|d| d.decision.clone());
                    ctx.uaf_decision = decision.as_ref();
                    ctx.uaf_swaps = rt.vision_tracker.uaf.history.consulted_steps_this_turn;
                    ctx.uaf_has_ryoka = crate::vision_career_uaf::deck_has_ryoka(&rt.vision_tracker.deck_slots) == Some(true);
                    ctx.uaf_guests = crate::vision_uaf_state::guests(&rt.vision_tracker.deck_slots, rt.card_db.as_ref());
                    let dec = rt.router.propose(&ctx);
                    let intent = dec.intent.clone();
                    let stall = dec.stall.clone();
                    FrameOutcome {
                        event_decision: observed_event_decision,
                        ..FrameOutcome::simple(Some(dec), intent, Some(stall))
                    }
                }
                }
            } else {
                FrameOutcome::wait("await committed game state")
            };
            if trusted {
                rt.checkpoint_after_frame(game.as_ref(), screen.scene, recognized_subpage, &controls);
            }
            if career_page {
                stop_proof::settle(&mut rt, &mut result, cfg.ops.auto_relaunch_game && !blocking_receipt, now_ms);
            }
            let held = running && ops_label.as_deref().is_some_and(|label| crate::HELD_NOTICES.contains(&label));
            stop_proof::settle_notice(&mut rt, &mut result, held, screen.scene, now_ms);
            if rt.recovery.note_wait(&result.intent, screen.scene) {
                // The session is not idle. It has a start ahead of it.
                rt.ops.note_activity(now_ms);
            }
            result
        };

        let mut exec_screen = screen;
        if playback_tap {
            exec_screen = ScreenSnapshot { frame_id: frame.frame_id, scene: SceneId::CareerPlayback, confidence: 1., stable: true };
            if game.is_none() {
                committed_any |= rules::observe_and_propose_vision(
                    &self.committer, &self.runtime, None, active_epoch, ScenarioKind::Uaf, &exec_screen, &Default::default());
                game = self.committer.read().expect("committer poisoned").latest().cloned();
            }
            outcome.decision = game.as_ref().map(|g| observed_decision(g, &exec_screen, &outcome.intent, "playback"));
        }
        outcome.diag_note = outcome.diag_note.or(summary);
        let frame = DispatchFrame {
            controls: &controls,
            receipt: reconciled_tx.as_ref(),
            account: parity.account_id.as_deref(),
            raw_frame: frame,
            game: game.as_ref(),
            screen: exec_screen,
            scene_subpage: if playback_tap { None } else { recognized_subpage },
            daily_obs, flow_input,
            cfg: &cfg,
            run_st,
            now_ms,
            started,
        };
        if running {
            self.apply_boundary(&frame, &mut outcome, awaiting_receipt);
        }
        self.finish_frame(frame, outcome, committed_any || reconciled_spend);
    }
}
#[cfg(test)]
mod career_checkpoint_tests;
#[cfg(test)]
mod formation_summary_tests;
#[cfg(test)]
mod trouble_tests;
#[cfg(test)]
mod emulator_tests;
#[cfg(test)]
mod daily_ops_tests;
#[cfg(test)]
mod official_auto_tests;
#[cfg(test)]
mod skill_payment_tests;
#[cfg(test)]
mod lost_tap_tests;
