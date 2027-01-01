use super::*;

mod recording;

pub(super) fn observed_decision(
    game: &CommittedSnapshot,
    screen: &ScreenSnapshot,
    intent: &ActionIntent,
    reason: &str,
) -> FlowDecision {
    FlowDecision {
        identity: game.identity.clone(),
        frame_id: screen.frame_id,
        intent: intent.clone(),
        stall: StallReport {
            level: StallLevel::Healthy,
            elapsed_ms: 0,
            scene: screen.scene,
            reason: reason.into(),
        },
    }
}

pub(super) struct FrameOutcome {
    pub(super) decision: Option<FlowDecision>,
    pub(super) event_decision: Option<uma_brain::EventDecision>,
    pub(super) daily_progress: Option<Vec<crate::DailyTaskProgress>>,
    pub(super) intent: ActionIntent,
    pub(super) stall: Option<StallReport>,
    pub(super) daily_active: bool,
    pub(super) relaunch_package: Option<&'static str>,
    pub(super) restart_emulator: bool,
    pub(super) restart_reason: Option<&'static str>,
    pub(super) diag_note: Option<String>,
}

impl FrameOutcome {
    pub(super) fn wait(reason: &str) -> Self {
        Self {
            decision: None,
            daily_progress: None,
            intent: ActionIntent::Wait {
                ms: 0,
                reason: reason.into(),
            },
            stall: None,
            daily_active: false,
            relaunch_package: None,
            restart_emulator: false,
            restart_reason: None,
            event_decision: None,
            diag_note: None,
        }
    }

    pub(super) fn simple(
        decision: Option<FlowDecision>,
        intent: ActionIntent,
        stall: Option<StallReport>,
    ) -> Self {
        Self {
            decision,
            daily_progress: None,
            intent,
            stall,
            daily_active: false,
            relaunch_package: None,
            restart_emulator: false,
            restart_reason: None,
            event_decision: None,
            diag_note: None,
        }
    }

    pub(super) fn relaunch(package: &'static str, reason: &str) -> Self {
        Self { relaunch_package: Some(package), ..Self::wait(reason) }
    }
}

pub(super) struct DispatchFrame<'a> {
    pub(super) controls: &'a crate::ObservedControls,
    pub(super) receipt: Option<&'a crate::runtime_parity::receipts::ReconciledTx>,
    pub(super) account: Option<&'a str>,
    pub(super) raw_frame: &'a uma_core::Frame,
    pub(super) game: Option<&'a CommittedSnapshot>,
    pub(super) screen: ScreenSnapshot,
    pub(super) scene_subpage: Option<u16>,
    pub(super) daily_obs: Option<&'a DailyObservation<'a>>,
    pub(super) flow_input: &'a FlowInput<'a>,
    pub(super) cfg: &'a AppConfig,
    pub(super) run_st: SessionRunStatus,
    pub(super) now_ms: u64,
    /// When work on this picture began, at `now_ms`.
    pub(super) started: std::time::Instant,
}

impl RuntimeFrameBridge {
    pub(super) fn finish_frame(
        &self,
        frame: DispatchFrame<'_>,
        outcome: FrameOutcome,
        mut dirty: bool,
    ) {
        let running = frame.run_st == SessionRunStatus::Running;
        let replay = self.diagnostics.uaf.get().filter(|_| {
            !outcome.daily_active && running
        });
        let mut dispatch = None;
        let FrameOutcome {
            decision: decision_opt,
            event_decision,
            daily_progress: daily_progress_opt,
            intent,
            stall: stall_report,
            daily_active,
            relaunch_package,
            restart_emulator,
            restart_reason,
            diag_note,
        } = outcome;
        let DispatchFrame {
            receipt: _,
            account,
            controls: _,
            raw_frame,
            game,
            ref screen,
            scene_subpage,
            daily_obs,
            flow_input,
            cfg,
            run_st: _,
            now_ms,
            started,
        } = frame;
        let screen_scene = screen.scene;
        let router_active = stall_report.is_some();
        if running
            && let ActionIntent::Stop { ref reason } = intent
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            let next_st = if reason == "post-run idle" {
                SessionRunStatus::Idle
            } else if matches!(
                reason.as_str(),
                "batch complete"
                    | "daily suite complete"
                    | "club fan audit complete"
                    | "story reader stopped"
            ) || rt.dailies_over(reason) {
                SessionRunStatus::Complete
            } else {
                SessionRunStatus::Paused {
                    reason: reason.clone(),
                    missing: rt.vision_tracker.uaf.reading.paused_missing(reason),
                }
            };
            {
                if reason == "target three-star factors reached" && let Some(g) = game {
                    let (title, body) = rt.vision_factor_carousel.accepted_roll()
                        .or_else(|| rt.parity.run_evidence.accepted_roll())
                        .map(|roll| crate::parity_ops::format_factor_notice(roll, true))
                        .unwrap_or_else(|| ("已抽到目标因子".into(), "已达到设定的目标因子条件，脚本将停止。".into()));
                    rt.notices.send(crate::ExtendedAlertTopic::FactorTargetReached, g.identity.run_id.clone(), title, body, now_ms);
                }
                if matches!(next_st, SessionRunStatus::Paused { .. }) {
                    rt.vision_tracker.trace_interruption(now_ms, screen_scene, "auto_pause", crate::capture_loop::reason_code(reason));
                } else {
                    rt.vision_tracker.trace_event(next_st.label());
                }
                rt.invalidate_selections();
                rt.on_return_status(&next_st);
                rt.notify_lifecycle(&next_st, now_ms);
                rt.detach_terminal_daily(&next_st);
                if matches!(next_st, SessionRunStatus::Idle | SessionRunStatus::Complete) {
                    rt.detach_standalone(&self.runtime_views);
                }
            }
            drop(rt);
            let mut st = self.run_status.write().expect("run_status poisoned");
            if *st == SessionRunStatus::Running {
                tracing::warn!(scene = ?screen_scene, %reason, next = next_st.label(), "session stopped from running");
                *st = next_st;
                dirty = true;
            }
        }

        self.record_diag(
            now_ms,
            game,
            screen.scene,
            format!("{intent:?}"),
            stall_report
                .as_ref()
                .map_or(StallLevel::Healthy, |s| s.level),
            String::new(),
        );

        {
            let mut views = self.runtime_views.write().expect("runtime views poisoned");
            dirty |= views.latest_flow_intent.as_ref() != Some(&intent);
            let waiting = crate::scenarios::declared_wait(&intent);
            let unread = !screen.stable || screen.scene == SceneId::Unknown;
            // A moving picture says nothing about the wait.
            if waiting.is_some() || !matches!(intent, ActionIntent::Wait { .. }) || !unread || !running {
                dirty |= views.waiting != waiting;
                views.waiting = waiting;
            }
            views.latest_flow_intent = Some(intent);
            if let Some(progress) = daily_progress_opt
                && views.daily_progress != progress
            {
                views.daily_progress = progress;
                dirty = true;
            }
            let stall_changed = match (&views.watchdog_stall, &stall_report) {
                (None, None) => false,
                (Some(a), Some(b)) => {
                    (a.level, a.scene, &a.reason) != (b.level, b.scene, &b.reason)
                }
                _ => true,
            };
            if stall_changed {
                views.watchdog_stall = stall_report;
                dirty = true;
            }
        }

        let mut dispatched_daily_intent = None;
        if running
            && let Some(ref dec) = decision_opt
            && matches!(
                dec.intent,
                ActionIntent::Tap { .. }
                    | ActionIntent::Swipe { .. }
                    | ActionIntent::LongPress { .. }
                    | ActionIntent::ConsumableTap { .. }
            )
        {
            let exec_screen = if daily_active && let Some(obs) = daily_obs {
                ScreenSnapshot {
                    scene: obs.scene,
                    stable: screen.stable && obs.stable,
                    ..*screen
                }
            } else {
                screen.clone()
            };
            let live_running =
                *self.run_status.read().expect("run_status poisoned") == SessionRunStatus::Running;
            let authority = self.committer.read().expect("committer rwlock poisoned");
            let mut exec = self.executor.lock().expect("executor mutex poisoned");
            if live_running
                && authority.input_lease() == InputLease::Auto
                && let Some(ex) = exec.as_mut()
            {
                let had_spend = ex.ledger().active().is_some();
                // Reading a picture can take half a second. Every wait for the
                // game to answer starts at the tap, not at the picture.
                let now_ms = now_ms + started.elapsed().as_millis() as u64;
                let exec_res = ex.execute_for_account(
                    &authority,
                    &dec.identity,
                    &exec_screen,
                    &dec.intent,
                    account,
                    Some(uma_core::ServerRegion::Cn),
                );
                // The title leads back to the last saved page, which may show the old date.
                if exec_res.is_ok()
                    && matches!(&dec.intent, ActionIntent::Tap { reason, .. } if reason == "return to title")
                {
                    ex.note_start();
                }
                let dispatched = ex.ledger().active().filter(|tx| tx.state == crate::TxState::Dispatched);
                let pending = dispatched.is_some();
                let sent = dispatched.filter(|tx| !had_spend && matches!(&dec.intent,
                    ActionIntent::ConsumableTap { action_key, consumable, .. }
                    if tx.action_key == *action_key && tx.kind == *consumable)).cloned();
                let contact = match (&exec_res, &sent) {
                    (Ok(_), _) => "sent",
                    (Err(_), Some(_)) => "possible_contact",
                    (Err(_), None) => "error",
                };
                dispatch = Some(contact);
                drop(exec);
                drop(authority);

                // Only a new journal dispatch proves possible contact after a device error.
                let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
                let input = rt.vision_tracker.trace_input(now_ms, game, exec_screen.scene, raw_frame, &dec.intent, contact);
                if let (Some(row), Some(event)) = (input, event_decision) {
                    frame.record_event_choice(row, &event, &dec.intent);
                    rt.vision_tracker.keep_event_choice();
                }
                if let Some(tx) = &sent {
                    rt.router.note_spend_dispatched(tx.kind, &tx.action_key);
                    if tx.kind == uma_core::ConsumableKind::UseAlarmClock {
                        rt.vision_tracker.note_alarm_dispatched(&tx.action_key);
                    }
                    if tx.kind == uma_core::ConsumableKind::CommitTraining
                        && let Some(g) = game
                    {
                        rt.note_turn_action(g, &dec.intent, flow_input.turn_options);
                    }
                }
                if exec_res.is_ok() || sent.is_some() {
                    if let Some(g) = game {
                        rt.vision_skill_shop.note_dispatched(exec_screen.frame_id, g, &dec.intent);
                    }
                    if daily_active {
                        dispatched_daily_intent = Some(dec.intent.clone());
                    }
                }
                match exec_res {
                    Ok(()) => {
                        rt.ops.note_activity(now_ms);
                        rt.burst.note_sent(now_ms);
                        rt.playback.note_race_contact(&exec_screen, &dec.intent, frame.now_ms + started.elapsed().as_millis() as u64);
                        rt.chosen = confirm::Chosen::after(dec, &exec_screen, flow_input.turn_options, &rt.vision_tracker.uaf.reading, now_ms);
                        if exec_screen.scene == SceneId::CareerPlayback && scene_subpage.is_none() {
                            rt.playback.note_dispatched(now_ms);
                        }
                        if rt.router.note_prep_dispatched(exec_screen.frame_id, &dec.intent) {
                            rt.router.note_sweep_progress(now_ms);
                            rt.recovery.note_swipe(now_ms);
                        }
                        rt.router.note_evolution_dispatched(&dec.identity, &dec.intent);
                        rt.router.official_auto_mut().note_dispatched(&dec.intent, now_ms);
                        match &dec.intent {
                            ActionIntent::Tap { x, y, .. } => {
                                rt.recovery.note_tap(exec_screen.scene, *x, *y, now_ms);
                            }
                            ActionIntent::Swipe { .. } => {
                                rt.recovery.note_swipe(now_ms);
                            }
                            _ => {}
                        }
                        rt.router.note_nav_dispatched_with_roi(
                            exec_screen.scene,
                            scene_subpage,
                            now_ms,
                            &dec.intent,
                            Some(raw_frame),
                        );
                        if let Some(g) = game {
                            rt.vision_sweeper
                                .note_dispatched(exec_screen.frame_id, now_ms, g, &dec.intent);
                            rt.vision_factor_carousel
                                .note_dispatched(exec_screen.frame_id, now_ms, &dec.intent);
                            rt.vision_race
                                .note_dispatched(exec_screen.frame_id, now_ms, &dec.intent);
                            if matches!(&dec.intent, ActionIntent::Tap { reason, .. } if reason == "finish vision skill shop") {
                                let post = rt.vision_skill_shop.visit_phase()
                                    == crate::vision_skill_shop::SkillVisitPhase::PostCareer;
                                let sig = crate::vision_skill_shop::skill_policy_signature(cfg);
                                rt.router.mark_skills_finished_for(&g.identity, g.turn, post, sig);
                                if !post {
                                    rt.vision_tracker.end_skill_visit(g.valid_turn());
                                }
                            }
                            if matches!(&dec.intent, ActionIntent::Tap { reason, .. } if reason == crate::scenarios::RETURN_HOME_AFTER_CAREER) {
                                rt.note_return_home(&g.identity, exec_screen.frame_id);
                            }
                            if let ActionIntent::Tap { reason, .. } = &dec.intent {
                                match reason.as_str() {
                                    "continue without alarm" | "cancel alarm purchase" => {
                                        if let Some(turn) = g.valid_turn() {
                                            rt.vision_tracker.note_alarm_declined(turn);
                                        }
                                    }
                                    "confirm selected factors" => {
                                        let rolls = rt.vision_factor_carousel.accepted_rolls();
                                        if let Some(roll) = rolls.first().map(|roll| &roll.factors)
                                            && (roll.blue_stars == 3 || roll.red_stars == 3)
                                        {
                                            let (title, body) = crate::parity_ops::format_factor_notice(roll, false);
                                            rt.notices.send(crate::ExtendedAlertTopic::ThreeStarFactor, g.identity.run_id.clone(), title, body, now_ms);
                                        }
                                        let accepted = rt.vision_factor_carousel.accepted_choice();
                                        rt.parity.run_evidence.note_accepted_rolls(rolls, accepted);
                                    }
                                    _ => {}
                                }
                            }
                            if !matches!(
                                dec.intent,
                                ActionIntent::ConsumableTap {
                                    consumable: uma_core::ConsumableKind::CommitTraining,
                                    ..
                                }
                            ) {
                                rt.note_turn_action(g, &dec.intent, flow_input.turn_options);
                            }
                        }
                        if matches!(&dec.intent, ActionIntent::Tap {reason, ..} if matches!(reason.as_str(), "relogin" | "return to title")) {
                            // Each one starts the game anew, and hours of them are no fault of the daily task.
                            if rt.ops.note_network_dispatched(now_ms) && let Some(daily) = &mut rt.daily {
                                daily.note_relaunched();
                                rt.recovery.start_daily();
                            }
                        }
                        if let Some(scanner) = &mut rt.parity.side_story {
                            scanner.note_dispatched(&dec.intent);
                        }
                        if matches!(dec.intent, ActionIntent::ConsumableTap { .. }) {
                            dirty = true;
                        }
                    }
                    Err(err) => {
                        if router_active && !pending {
                            rt.router.revert_unsent(&dec.identity, &dec.intent);
                        }
                        drop(rt);
                        self.record_diag(
                            now_ms,
                            game,
                            exec_screen.scene,
                            "execute_error".into(),
                            StallLevel::Minor,
                            err.to_string(),
                        );
                        dirty = true;
                    }
                }
            } else if router_active {
                drop(exec);
                drop(authority);
                self.runtime
                    .lock()
                    .expect("runtime mutex poisoned")
                    .router
                    .revert_unsent(&dec.identity, &dec.intent);
            }
        }
        if let Some(recorder) = replay {
            self.record_uaf_frame(recorder, &frame, dispatch);
        }
        if let Some(summary) = diag_note {
            self.record_diag(now_ms, game, screen_scene, "run_summary".into(), StallLevel::Healthy, summary);
            dirty = true;
        }

        if let Some(ref sent) = dispatched_daily_intent {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            if let Some(ref mut daily) = rt.daily {
                daily.note_dispatched(sent);
                let updated = daily.progress();
                let mut views = self.runtime_views.write().expect("runtime views poisoned");
                if views.daily_progress != updated {
                    views.daily_progress = updated;
                    dirty = true;
                }
                drop(views);
                if let Err(error) = rt.save_daily_usage() {
                    rt.persistence_error = Some(error);
                }
            }
        }

        if running && let Some(pkg) = relaunch_package {
            let res = {
                let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
                let mut exec = self.executor.lock().expect("executor mutex poisoned");
                let cause = restart_reason.unwrap_or_else(|| rt.recovery.stall_code());
                exec.as_mut().filter(|ex| self.may_restart(ex)
                    && rt.recovery.take_relaunch_allowed(now_ms) == Ok(true)).map(|ex| {
                    rt.vision_tracker.trace_interruption(now_ms, screen_scene, "relaunch_game", cause);
                    rt.reset_scene_history();
                    let res = ex.relaunch_app(pkg);
                    rt.vision_tracker.trace_restart_result(res.is_ok());
                    rt.recovery.note_relaunched(res.is_ok());
                    if res.is_ok() {
                        stop_proof::reset_for_restart(&mut rt, cause);
                        ex.note_start();
                        rt.ops.note_relaunched();
                        if let Some(daily) = &mut rt.daily { daily.note_relaunched(); }
                    }
                    res
                })
            };
            if let Some(res) = res {
                let (ev, msg) = match res {
                    Ok(()) => ("relaunch_game", pkg.into()),
                    Err(e) => ("relaunch_error", e.to_string()),
                };
                self.record_diag(now_ms, game, screen_scene, ev.into(), StallLevel::Minor, msg);
                dirty = true;
            }
        }

        if running && restart_emulator {
            dirty |= self.restart_emulator(now_ms, game, screen_scene, restart_reason.unwrap_or("game_unresponsive"));
        }

        if dirty {
            self.notify();
        }
    }
}
