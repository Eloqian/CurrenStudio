use super::*;
use super::scheduler::{NO_PROGRESS, PHASE_DEADLINE};
use crate::SessionRunStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DailyMode {
    DailyOnly,
    ThenCareer,
}

impl DailyRunner {
    pub fn set_mode(&mut self, mode: DailyMode) {
        self.mode = mode
    }
    pub fn mode(&self) -> DailyMode {
        self.mode
    }
    pub fn policy_revision(&self) -> u64 {
        self.revision
    }

    /// A stop detaches the owner even with a pending receipt. The caller retains the
    /// returned runner for reconciliation and leaves the published progress view intact.
    pub fn release(slot: &mut Option<Self>, status: &SessionRunStatus) -> Option<Self> {
        match status {
            SessionRunStatus::Idle | SessionRunStatus::Complete => slot.take(),
            _ => None,
        }
    }

    pub fn resume(&mut self) {
        if let Some(i) = self.schedule.current
            && matches!(
                self.schedule.tasks[i].status,
                DailyTaskStatus::Paused { .. }
            )
        {
            self.schedule.tasks[i].status = DailyTaskStatus::Active;
        }
        self.start = None;
        self.last_active = None;
        self.schedule.watch = Watch::default();
    }

    /// While the operations gate holds the run, no task can move on.
    pub(crate) fn hold(&mut self, now_ms: u64) {
        let idle = now_ms.saturating_sub(self.now);
        self.now = self.now.max(now_ms);
        self.schedule.watch.suspend_for(idle);
        for at in [&mut self.start, &mut self.last_active].into_iter().flatten() {
            *at += idle;
        }
    }

    /// A page that does not move is worth one restart of the game for each task.
    pub(crate) fn restart_helps(&self, intent: &ActionIntent) -> bool {
        matches!(intent, ActionIntent::Stop { reason } if reason == NO_PROGRESS || reason == PHASE_DEADLINE)
            && !self.schedule.restarted.contains(&self.active_task())
    }

    /// The game was opened again. The same task starts over from its first page.
    pub(crate) fn note_relaunched(&mut self) {
        if self.schedule.watch.expire(self.now).is_some() {
            let stuck = self.active_task();
            self.schedule.restarted.push(stuck);
        }
        self.proposal = None;
        self.unproven = None;
        self.parity.revoke();
        self.resume();
    }

    /// Explicit owner callback. Frame-wide completion indicators are not receipts.
    pub fn complete_active_task(&mut self) {
        if !self.awaiting_result()
            && let Some(i) = self.schedule.current
            && self.schedule.tasks[i].status == DailyTaskStatus::Active
        {
            self.proposal = None;
            self.schedule.finish(DailyTaskStatus::Completed, self.now);
        }
    }

    fn awaiting_result(&self) -> bool {
        self.pending.is_some() || self.parity.pending_result()
    }

    pub(super) fn apply_queued_policy(&mut self) {
        if !self.awaiting_result()
            && let Some((cfg, policy)) = self.refresh.take()
        {
            self.refresh_config(&cfg, &policy)
        }
    }

    pub fn reset_daily_progress(&mut self) -> bool {
        if self.awaiting_result() {
            return false;
        }
        self.proposal = None;
        self.unproven = None;
        self.start = None;
        let mut parity = DailyParityState::new(&self.config, &self.policy);
        parity.club.last_request_ms = self.parity.club.last_request_ms;
        self.parity = parity;
        self.schedule = Schedule::new(&self.config, self.parity.presents_missions());
        self.refresh_layouts();
        true
    }

    /// S2 supplies the persisted account-scoped day (05:00 CN), never the host date.
    pub fn rollover(&mut self, server_day: i64, career_active: bool) -> bool {
        if career_active || self.day.is_some_and(|old| server_day <= old) {
            return false;
        }
        if self.day.is_none() {
            self.day = Some(server_day);
            return false;
        }
        if !self.reset_daily_progress() {
            return false;
        }
        self.day = Some(server_day);
        true
    }

    pub fn set_race_plan(&mut self, plan: DailyRacePlan) {
        if self.race_plan != plan {
            self.proposal = None;
            self.unproven = None;
            self.race_plan = plan;
            if !self.parity.races.pending_result() {
                self.parity.races = Default::default()
            }
            self.revision += 1;
        }
    }

    pub fn refresh_config(&mut self, cfg: &DailyTaskConfig, policy: &DailyParityConfig) {
        self.refresh = None;
        if self.config == *cfg && self.policy == *policy {
            return;
        }
        self.proposal = None;
        if self.awaiting_result() {
            if self.schedule.is_detour() && self.pending.is_none() {
                self.schedule.finish(
                    DailyTaskStatus::Unavailable {
                        reason: "sale policy changed".into(),
                    },
                    self.now,
                );
            }
            self.refresh = Some((cfg.clone(), policy.clone()));
            return;
        }
        self.revision += 1;
        self.set_race_plan(DailyRacePlan::from(cfg));
        self.config = cfg.clone();
        self.policy = policy.clone();
        self.unproven = None;
        let mut parity = DailyParityState::new(cfg, policy);
        self.parity.arena.revoke();
        parity.arena = std::mem::take(&mut self.parity.arena);
        parity.shop = std::mem::take(&mut self.parity.shop);
        parity.club = std::mem::take(&mut self.parity.club);
        self.parity = parity;
        let mut schedule = Schedule::new(cfg, self.parity.presents_missions());
        for new in &mut schedule.tasks {
            if let Some(old) = self.schedule.tasks.iter().find(|t| t.kind == new.kind) {
                new.attempts = old.attempts;
                new.consumed_count = old.consumed_count;
                if matches!(
                    old.status,
                    DailyTaskStatus::Completed | DailyTaskStatus::SkippedNoTickets
                ) {
                    new.status = old.status.clone();
                }
            }
        }
        self.schedule = schedule;
        self.refresh_layouts();
    }
}

impl From<&DailyTaskConfig> for DailyRacePlan {
    fn from(cfg: &DailyTaskConfig) -> Self {
        Self {
            difficulty: cfg.difficulty,
            batch: u32::from(cfg.batch.max(1)),
        }
    }
}

impl DailyRunner {
    pub(crate) fn verified_seq(&self) -> u64 {
        self.verified_seq
    }
    pub(crate) fn active_ms(&self) -> u64 {
        self.active_ms
    }

    pub(crate) fn ready_for_career(&self) -> bool {
        self.mode == DailyMode::ThenCareer && !self.awaiting_result()
    }

    /// A restarted session never inherits a live selection. Restore only
    /// verified usage and finished tasks. Starting again is the user's own
    /// request to retry whatever was deferred.
    pub(crate) fn restore_usage(
        &mut self,
        usage: &crate::runtime_parity::daily_persistence::DailyUsage,
    ) {
        self.parity.arena.restore_spent(usage.rp_spent);
        self.parity.shop.spent = usage.shop_spent;
        for current in &mut self.schedule.tasks {
            if let Some(saved) = usage.progress.iter().find(|t| t.kind == current.kind) {
                current.attempts = saved.attempts;
                current.consumed_count = saved.consumed_count;
                if matches!(
                    saved.status,
                    DailyTaskStatus::Completed | DailyTaskStatus::SkippedNoTickets
                ) {
                    current.status = saved.status.clone();
                }
            }
        }
        self.schedule.choose(self.now);
    }

    pub(crate) fn apply_layouts(&mut self, available: &[DailyTaskKind]) {
        self.calibrated = Some(available.to_vec());
        self.refresh_layouts();
    }

    fn refresh_layouts(&mut self) {
        for task in &mut self.schedule.tasks {
            if task.status == DailyTaskStatus::Pending
                && self.calibrated.as_ref().is_some_and(|a| !a.contains(&task.kind))
            {
                task.status = DailyTaskStatus::Unavailable {
                    reason: "uncalibrated_daily_layout".into(),
                };
            }
        }
        self.schedule.choose(self.now);
    }

    pub fn policy(&self) -> &DailyParityConfig {
        &self.policy
    }

    pub fn parity_state(&self) -> &DailyParityState {
        &self.parity
    }
    pub fn progress(&self) -> Vec<DailyTaskProgress> {
        self.schedule.tasks.clone()
    }
    pub fn is_complete(&self) -> bool {
        self.schedule.current.is_none()
            && !self
                .schedule
                .tasks
                .iter()
                .any(|t| matches!(t.status, DailyTaskStatus::Deferred { .. }))
    }
    pub fn active_task(&self) -> Option<DailyTaskKind> {
        Some(self.schedule.tasks[self.schedule.current?].kind)
    }
    pub(crate) fn entry_scene(&self) -> Option<SceneId> {
        self.active_task().map(DailyTaskKind::entry_scene)
    }
    pub fn rp_spent(&self) -> u16 {
        self.parity.arena.rp_spent()
    }
}
