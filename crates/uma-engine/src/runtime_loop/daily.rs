use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn decide(
    rt: &mut RuntimeController,
    run_st: &SessionRunStatus,
    screen: &ScreenSnapshot,
    downloading: bool,
    daily_obs: Option<&DailyObservation<'_>>,
    controls: &crate::ObservedControls,
    parity: &ParityFrameControls,
    cfg: &AppConfig,
    game: Option<&CommittedSnapshot>,
    now_ms: u64,
    may_restart: bool,
) -> FrameOutcome {
    let daily = rt.daily.as_mut().expect("daily owner");
    if *run_st != SessionRunStatus::Running {
        return FrameOutcome {
            daily_progress: Some(daily.progress()),
            daily_active: true,
            ..FrameOutcome::wait("session paused or idle")
        };
    }
    let mut obs = daily_obs.copied().unwrap_or(DailyObservation {
        scene: screen.scene,
        stable: screen.stable,
        ..Default::default()
    });
    obs.stable &= screen.stable && (screen.scene == SceneId::Unknown || obs.scene == screen.scene);
    obs.downloading |= downloading;
    let mut intent = daily.decide_at(
        now_ms,
        &obs,
        &crate::daily_flow::DailyControls {
            choices: controls.daily_choices.as_deref(),
            next_page: controls.next_daily_page,
        },
        parity,
    );
    if let Some(reason) =
        rt.recovery
            .daily_stall(daily.active_ms(), daily.active_task(), daily.verified_seq())
    {
        intent = ActionIntent::Stop {
            reason: reason.into(),
        };
    }
    let progress = daily.progress();
    if may_restart && daily.restart_helps(&intent) {
        let task = daily.active_task();
        let next = stop_proof::restart_stalled(rt, now_ms);
        if !matches!(next.intent, ActionIntent::Stop { .. }) {
            if next.relaunch_package.is_some() {
                tracing::warn!(?task, "the daily page does not move, restarting the game");
            }
            let restart_reason = match &intent {
                ActionIntent::Stop { reason } => Some(crate::capture_loop::reason_code(reason)),
                _ => None,
            };
            return FrameOutcome { daily_progress: Some(progress), daily_active: true, restart_reason, ..next };
        }
    }
    if screen.scene == SceneId::Home
        && matches!(&intent, ActionIntent::Stop { reason } if reason == "daily suite complete")
        && rt.daily.as_ref().is_some_and(crate::DailyRunner::ready_for_career)
    {
        match rt.save_daily_usage() {
            Err(reason) => intent = ActionIntent::Stop { reason },
            Ok(()) => {
                rt.detach_terminal_daily(&SessionRunStatus::Complete);
                rt.begin_batch(cfg, now_ms);
                rt.invalidate_selections();
                let next = match rt.career_eligibility(cfg) {
                    Ok(()) => FrameOutcome::wait("daily suite complete, reobserve Home for career"),
                    Err(reason) => FrameOutcome::simple(None, ActionIntent::Stop { reason }, None),
                };
                return FrameOutcome { daily_progress: Some(progress), ..next };
            }
        }
    }
    let dec = game.map(|g| FlowDecision {
        identity: g.identity.clone(),
        frame_id: screen.frame_id,
        intent: intent.clone(),
        stall: StallReport {
            level: StallLevel::Healthy,
            elapsed_ms: 0,
            scene: obs.scene,
            reason: "daily_active".into(),
        },
    });
    FrameOutcome {
        daily_progress: Some(progress),
        daily_active: true,
        ..FrameOutcome::simple(dec, intent, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daily_flow::DailyMode;
    use crate::runtime_tests::screen;

    #[test]
    fn combined_mode_requires_verified_home_and_unstable_frames_still_age() {
        let cfg = AppConfig { daily: uma_core::DailyTaskConfig { team_trials: true, ..Default::default() }, ..Default::default() };
        let mut rt = RuntimeController::from_config(&cfg);
        let run = |rt: &mut RuntimeController, scene, stable, now| {
            let mut page = screen(scene);
            page.stable = stable;
            decide(
                rt,
                &SessionRunStatus::Running,
                &page,
                false,
                None,
                &Default::default(),
                &Default::default(),
                &cfg,
                None,
                now,
                false,
            )
        };
        rt.daily = Some(crate::DailyRunner::new(&cfg.daily));
        run(&mut rt, SceneId::TeamTrials, false, 1);
        assert!(
            matches!(run(&mut rt,SceneId::TeamTrials,false,30_001).intent,
            ActionIntent::Stop {reason} if reason=="daily no progress")
        );
        let mut runner = crate::DailyRunner::new(&cfg.daily);
        runner.set_mode(DailyMode::ThenCareer);
        runner.decide(&DailyObservation {
            scene: SceneId::TeamTrials,
            stable: true,
            rp_remaining: Some(0),
            ..Default::default()
        });
        rt.daily = Some(runner);
        assert!(matches!(
            run(&mut rt, SceneId::Home, false, 2).intent,
            ActionIntent::Wait { .. }
        ));
        assert!(rt.daily.is_some());
        let next = run(&mut rt, SceneId::Home, true, 3);
        assert!(!next.daily_active && matches!(next.intent, ActionIntent::Wait { .. }));
        assert!(rt.daily.is_none());
    }

    #[test]
    fn a_career_after_the_daily_tasks_needs_the_race_data_a_direct_start_needs() {
        let mut cfg = AppConfig { daily: uma_core::DailyTaskConfig { team_trials: true, ..Default::default() }, ..Default::default() };
        cfg.races.target_races_by_turn.insert(45, 9999);
        let svc = EngineService::new(cfg.clone());
        let expected = svc.validate_start_run().unwrap_err();
        svc.start_daily_then_career(None).unwrap();
        // The schedule does not hold up the daily tasks themselves.
        svc.try_set_run_status(SessionRunStatus::paused("manual")).unwrap();
        svc.try_set_run_status(SessionRunStatus::Running).unwrap();
        let hand_over = |missing: bool| {
            let mut rt = svc.runtime.lock().unwrap();
            if !missing {
                let mut runner = crate::DailyRunner::new(&cfg.daily);
                runner.set_mode(DailyMode::ThenCareer);
                rt.daily = Some(runner);
                rt.catalog = Some(Arc::new(uma_brain::GameCatalog::default()));
            }
            rt.daily.as_mut().unwrap().decide(&DailyObservation {
                scene: SceneId::TeamTrials, stable: true, rp_remaining: Some(0), ..Default::default()
            });
            let out = decide(&mut rt, &SessionRunStatus::Running, &screen(SceneId::Home), false, None,
                &Default::default(), &Default::default(), &cfg, None, 2, false);
            assert!(rt.daily.is_none() && out.daily_progress.is_some());
            out.intent
        };
        assert!(matches!(hand_over(true), ActionIntent::Stop { reason } if reason == expected));
        // A race that does not exist costs itself, not the careers of the night.
        assert!(matches!(hand_over(false), ActionIntent::Wait { .. }));
        svc.try_set_run_status(SessionRunStatus::paused(expected.clone())).unwrap();
    }
}
