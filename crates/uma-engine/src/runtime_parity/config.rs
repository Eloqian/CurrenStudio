use crate::{EngineService, SessionRunStatus, save_config_file};
use super::state::RuntimeController;
use tracing::info;
use uma_core::{AppConfig, InputLease};

/// Without the race data no date of the schedule can be planned.
pub const RACE_SCHEDULE_INVALID: &str = "race_schedule_invalid";

/// A turn counted from zero as the date the game shows.
fn turn_date(day: u16) -> String {
    let Some(year) = ["第一年", "第二年", "第三年"].get(usize::from(day / 24)) else {
        return "决赛".into();
    };
    let half = if day.is_multiple_of(2) { "前半" } else { "后半" };
    format!("{year} {} 月{half}", day % 24 / 2 + 1)
}

impl EngineService {
    // Dispatch holds frame_step during contact. Signal first, then disarm
    // cancellation while the lock prevents any new input from starting.
    fn interrupt_input(&self) -> std::sync::MutexGuard<'_, ()> {
        self.cancel_input(true);
        let step = self.frame_step.lock().expect("frame step poisoned");
        self.cancel_input(false);
        step
    }

    pub fn validate_start_run(&self) -> Result<(), String> {
        self.check_automation(|_| true)?;
        let cfg = self.config_snapshot();
        crate::validate_ops_config(&cfg.ops)?;
        cfg.veteran_retain.validate()?;
        let rt = self.runtime.lock().expect("runtime mutex poisoned");
        rt.check_text_recognition()?;
        rt.career_eligibility(&cfg)
    }
}

impl RuntimeController {
    /// A new batch of careers, by a direct start or after the daily tasks.
    pub(crate) fn begin_batch(&mut self, cfg: &AppConfig, now_ms: u64) {
        self.vision_tracker.trace_event("start");
        self.vision_tracker.revalidate_checkpoint_on_start();
        self.on_untrusted_handoff(true);
        self.apply_career_profile(cfg);
        self.post_run = Default::default();
        self.skill_stop = Default::default();
        self.boundary_seq = 0;
        self.router.reset_batch(now_ms);
        self.vision_sweeper.reset();
        self.name_impossible_dates(cfg);
    }

    /// A race that is not held on its date is passed over by the calendar and by the race list alike,
    /// so it only costs itself. The schedule page marks it, and the log names it.
    fn name_impossible_dates(&self, cfg: &AppConfig) {
        let Some(db) = self.catalog.as_deref().filter(|_| !cfg.parity.official_auto) else { return };
        // A repeat already won in an earlier career is still a valid date.
        let mut races = cfg.races.clone();
        races.completed_repeats.clear();
        let dates = uma_brain::resolve_planned_race_turns(&races, uma_core::ScenarioKind::Uaf, Some(db));
        for (&day, &id) in cfg.races.target_races_by_turn.iter().filter(|(day, _)| dates.binary_search(day).is_err()) {
            let (date, race) = (turn_date(day), db.race_by_id(id).map(|race| &race.name));
            tracing::warn!(%date, id, ?race, public_event = "scheduled race is not held on its date, starting without it", "race schedule");
        }
    }

    /// Every kind of run reads the picture.
    pub(crate) fn check_text_recognition(&self) -> Result<(), String> {
        match &self.text_recognition_missing {
            Some(reason) => Err(format!("{}: {reason}", crate::TEXT_RECOGNITION_MISSING)),
            None => Ok(()),
        }
    }

    /// Checked whenever a career takes over, by a direct start or after the daily tasks.
    pub(crate) fn career_eligibility(&self, cfg: &AppConfig) -> Result<(), String> {
        // The game itself chooses the trainings and the races of its automatic career.
        if cfg.parity.official_auto {
            return Ok(());
        }
        if let Some(reason) = &self.uaf_model_missing {
            return Err(format!("{}: {reason}", crate::UAF_MODEL_MISSING));
        }
        if !cfg.races.target_races_by_turn.is_empty() && self.catalog.is_none() {
            return Err(format!("{RACE_SCHEDULE_INVALID}: 缺少赛事数据，无法按日期安排比赛"));
        }
        Ok(())
    }
}

impl EngineService {
    pub fn handoff_generation(&self) -> u64 {
        self.runtime
            .lock()
            .expect("runtime mutex poisoned")
            .handoff
            .generation()
    }

    pub fn update_config(&self, next: AppConfig) -> Result<AppConfig, crate::ControlError> {
        let _save_guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        self.apply_config_locked(next)
    }

    /// Refuses settings that were read before the last change. Two pages can be open at a time.
    pub fn update_config_since(&self, next: AppConfig, rev: u64) -> Result<AppConfig, crate::ControlError> {
        let _save_guard = self.config_write_lock.lock().expect("config write lock poisoned");
        self.check_config_revision(rev)?;
        self.apply_config_locked(next)
    }

    pub(super) fn check_config_revision(&self, rev: u64) -> Result<(), crate::ControlError> {
        if self.config_rev.load(std::sync::atomic::Ordering::Acquire) != rev {
            return Err(crate::ControlError::ConfigOutdated);
        }
        Ok(())
    }

    pub(crate) fn apply_config_locked(&self, mut next: AppConfig) -> Result<AppConfig, crate::ControlError> {
        let _step = self.interrupt_input();
        crate::validate_ops_config(&next.ops).map_err(|e| crate::ControlError::InvalidConfig(e.into()))?;
        next.veteran_retain.normalize().map_err(|e| crate::ControlError::InvalidConfig(e.into()))?;
        next.validate_values().map_err(crate::ControlError::InvalidConfig)?;
        let prev_cfg = self.config.read().expect("config rwlock poisoned").clone();
        let persist_path = self
            .runtime
            .lock()
            .expect("runtime mutex poisoned")
            .config_path
            .clone();
        if let Some(path) = persist_path {
            save_config_file(&path, &next)?;
        }
        if prev_cfg.scenario_extras.uaf_search() != next.scenario_extras.uaf_search()
            && let Some(solver) = self.uaf_solver.read().expect("uaf solver poisoned").as_ref()
        {
            solver.set_search(next.scenario_extras.uaf_search());
        }
        let new_instance = next.device.instance_index;
        {
            self.edit_config(|config| config.clone_from(&next));
            let mut cap = self.capture_state.write().expect("capture state poisoned");
            if !cap.connected {
                cap.instance_index = new_instance;
            }
            drop(cap);
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            {
                let mut status = self.run_status.write().expect("run_status poisoned");
                if let Err(reason) = rt.career_eligibility(&next)
                    && *status == SessionRunStatus::Running && rt.daily.is_none() && rt.standalone.is_none()
                {
                    *status = SessionRunStatus::paused(reason);
                }
                rt.pause_edited_daily(&prev_cfg, &next, &mut status);
                if let Some(daily) = &mut rt.daily {
                    daily.refresh_config(&next.daily, &next.parity.daily);
                }
            }
            // Saving settings hands no input to the player.
            let action = rt.vision_tracker.uaf.history.pending_action.take();
            rt.invalidate_selections();
            rt.vision_tracker.uaf.history.pending_action = action;
            rt.apply_career_profile(&next);
            if prev_cfg.skill_prefs != next.skill_prefs {
                rt.router.invalidate_skill_completion();
                rt.pre_race_visits = Default::default();
                rt.vision_tracker.reopen_skill_visit();
            }
            if prev_cfg.ops != next.ops {
                rt.ops.update_config(&next.ops);
                rt.notices.config.clone_from(&next.ops.notifications);
            }
        }
        if prev_cfg.ops.download_pictures != next.ops.download_pictures {
            self.fetch_art_pack();
        }
        self.notify_state_change();
        info!("updated and applied configuration");
        Ok(next)
    }

    pub fn set_input_lease(&self, lease: InputLease) {
        let _step = self.interrupt_input();
        self.committer
            .write()
            .expect("committer rwlock poisoned")
            .switch_input_lease(lease);
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        rt.invalidate_selections();
        rt.on_untrusted_handoff(true);
        if lease == InputLease::Auto {
            rt.vision_tracker.invalidate_current_turn_sweep();
            rt.vision_sweeper.reset();
        }
        drop(rt);
        self.notify_state_change();
        info!(?lease, "updated active input lease");
    }

    pub fn set_run_status(&self, next: SessionRunStatus) {
        if let Err(reason) = self.try_set_run_status(next) {
            tracing::warn!(%reason, "refused to start cultivation");
        }
    }

    pub fn try_set_run_status(&self, next: SessionRunStatus) -> Result<(), String> {
        let _step = if next == SessionRunStatus::Running {
            self.frame_step.lock().expect("frame step poisoned")
        } else {
            self.interrupt_input()
        };
        let _device = (next == SessionRunStatus::Running).then(|| self.reserve_device()).transpose()?;
        let label = next.label();
        let cfg = self.config_snapshot();
        if next == SessionRunStatus::Running {
            crate::validate_ops_config(&cfg.ops)?;
            cfg.veteran_retain.validate()?;
        }
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            if next == SessionRunStatus::Running {
                rt.check_text_recognition()?;
            }
            // Daily tasks and tools do not use the race schedule.
            if next == SessionRunStatus::Running && rt.daily.is_none() && rt.standalone.is_none() {
                rt.career_eligibility(&cfg)?;
            }
            let mut status = self.run_status.write().expect("run_status poisoned");
            if *status == next || (matches!(next, SessionRunStatus::Paused { .. }) && status.requires_relaunch()) {
                return Ok(());
            }
            let now = crate::runtime_loop::unix_now_ms();
            if next == SessionRunStatus::Running {
                match &*status {
                    SessionRunStatus::Paused { reason, .. } => {
                        self.check_automation(|_| true)?;
                        if status.requires_relaunch() {
                            return Err(reason.clone());
                        }
                        if reason == crate::vision_race::CONSECUTIVE_UNDECIDED {
                            rt.vision_race.consecutive_answered();
                        }
                        if reason == crate::scenarios::STOP_BEFORE_SKILLS {
                            rt.skill_stop.answer();
                        }
                        rt.router.resume(now);
                        rt.vision_tracker.trace_event("resume");
                        rt.on_untrusted_handoff(false);
                        rt.vision_sweeper.reset();
                        if let Some(daily) = &mut rt.daily { daily.resume(); }
                    }
                    SessionRunStatus::Idle | SessionRunStatus::Complete => {
                        self.check_new_mode(&status, &cfg.ops, true)?;
                        rt.begin_batch(&cfg, now);
                    }
                    SessionRunStatus::Running => unreachable!(),
                }
                if let Some(ex) = self.executor.lock().expect("executor mutex poisoned").as_mut() {
                    ex.note_start();
                }
                rt.ops.start_work();
                rt.recovery.start_work();
            } else if matches!(next, SessionRunStatus::Idle | SessionRunStatus::Complete) {
                rt.apply_career_profile(&cfg);
                rt.detach_standalone(&self.runtime_views);
                rt.detach_terminal_daily(&next);
            }
            rt.end_follow(&self.runtime_views);
            if next != SessionRunStatus::Running {
                rt.vision_tracker.trace_event(next.label());
            }
            rt.invalidate_selections();
            rt.on_return_status(&next);
            *status = next;
            rt.notify_lifecycle(&status, now);
        }
        self.notify_state_change();
        info!(status = label, "updated session run status");
        Ok(())
    }
}

#[cfg(test)]
mod tests;
