use super::{
    ActionIntent, DailyTaskConfig, DailyTaskKind as K, DailyTaskProgress as Progress,
    DailyTaskStatus as Status, SceneId as S,
};
use crate::PresentsMissionsTracker;

impl K {
    pub(crate) const ALL: [Self; 7] = [
        K::TeamTrials, K::DailyRaces, K::LegendRace, K::ClubShoes, K::LimitedShop,
        K::PresentsAndMissions, K::FreeGacha,
    ];

    pub fn entry_scene(self) -> S {
        match self {
            K::TeamTrials => S::TeamTrials,
            K::DailyRaces => S::DailyRace,
            K::LegendRace => S::LegendRace,
            K::ClubShoes => S::ClubHall,
            K::LimitedShop => S::LimitedShop,
            K::PresentsAndMissions => S::PresentsMissions,
            K::FreeGacha => S::GachaMain,
        }
    }

    pub(super) fn owns(self, scene: S) -> bool {
        self.entry_scene() == scene
            || matches!(
                (self, scene),
                (K::TeamTrials, S::StaminaRecovery) | (K::FreeGacha, S::GachaResult)
            )
    }

    pub(super) fn recheck_ms(self) -> u64 {
        (match self {
            K::ClubShoes => 15,
            K::FreeGacha => 60,
            _ => 20,
        }) * 60_000
    }
}

/// The game drops touches while a page slides in. A control still present on a
/// settled frame this long after its tap was never pressed.
pub(crate) const RESEND_MS: u64 = 2_000;

pub(super) const NO_PROGRESS: &str = "daily no progress";
pub(super) const PHASE_DEADLINE: &str = "daily phase deadline";

#[derive(Default)]
pub(super) struct Watch {
    started: bool,
    progress_at: u64,
    phase_at: u64,
    entered: bool,
    menu_reached: bool,
    dispatched: u32,
    restart: u8,
    pub last_nav: Option<(S, ActionIntent, u64)>,
}

impl Watch {
    /// Arrival at the task menu is one confirmed navigation milestone.
    /// Seeing the same page again or bouncing to Home cannot renew it.
    pub fn observe_menu(&mut self, now: u64) -> bool {
        if self.menu_reached || !matches!(self.last_nav, Some((S::Home, ..))) {
            return false;
        }
        self.menu_reached = true;
        self.progress(now);
        true
    }

    /// The daily reset restarts the game: slow pages that belong to no task. Each one
    /// renews the deadlines once, in order, and Home then starts the task's own afresh.
    pub fn observe_restart(&mut self, scene: S, now: u64) -> bool {
        let step = match scene {
            S::StartupLogo => 1,
            S::TitleStart => 2,
            S::SystemModal if self.restart > 0 => 3,
            S::Home if self.restart > 0 => 4,
            _ => return false,
        };
        if step <= self.restart {
            return false;
        }
        if step == 4 {
            *self = Self { started: true, ..Self::default() };
        }
        self.restart = step;
        self.settle(now);
        true
    }

    pub fn expire(&mut self, now: u64) -> Option<&'static str> {
        if !self.started {
            self.started = true;
            self.phase_at = now;
            self.progress_at = now;
        }
        if now.saturating_sub(self.phase_at) >= 120_000 {
            Some(PHASE_DEADLINE)
        } else if now.saturating_sub(self.progress_at) >= 30_000 && !self.starting() {
            Some(NO_PROGRESS)
        } else {
            None
        }
    }

    /// The start pages wait for the server. A recorded start took 29 s from the title to Home.
    fn starting(&self) -> bool {
        (1..4).contains(&self.restart)
    }

    pub fn action_allowed(&self) -> bool {
        self.dispatched < 20
    }
    pub fn dispatched(&mut self) {
        self.dispatched += 1;
    }

    pub fn enter(&mut self, now: u64) {
        if !self.entered {
            self.entered = true;
            self.phase_at = now;
            self.progress(now);
        }
    }

    /// A finished unit of a longer task, such as one of several race entries.
    pub fn settle(&mut self, now: u64) {
        self.phase_at = now;
        self.dispatched = 0;
        self.progress(now);
    }

    pub fn progress(&mut self, now: u64) {
        self.progress_at = now;
        self.last_nav = None;
    }

    pub fn suspend_for(&mut self, elapsed: u64) {
        self.phase_at = self.phase_at.saturating_add(elapsed);
        self.progress_at = self.progress_at.saturating_add(elapsed);
    }
}

pub(super) struct Schedule {
    pub tasks: Vec<Progress>,
    pub current: Option<usize>,
    pub watch: Watch,
    parent: Option<(usize, Watch, u64)>,
    pub returning: bool,
    /// Tasks that had the game restarted for a page that did not move. None is the way Home.
    pub restarted: Vec<Option<K>>,
}

impl Schedule {
    pub fn new(cfg: &DailyTaskConfig, claims: PresentsMissionsTracker) -> Self {
        let tasks = [
            (K::TeamTrials, cfg.team_trials),
            (K::DailyRaces, cfg.daily_races),
            (K::LegendRace, cfg.legend_race),
            (K::ClubShoes, cfg.club_shoes),
            (K::LimitedShop, cfg.limited_shop),
            (K::FreeGacha, cfg.free_gacha),
            // Last: the other tasks complete missions of their own.
            (
                K::PresentsAndMissions,
                claims.want_presents || claims.want_missions,
            ),
        ]
        .into_iter()
        .filter(|(_, enabled)| *enabled)
        .map(|(kind, _)| {
            let status = if kind == K::ClubShoes
                && !cfg.club_request_shoes
                && cfg.club_donate_shoe_types.is_empty()
            {
                Status::SkippedNoWork
            } else {
                Status::Pending
            };
            Progress {
                kind,
                status,
                attempts: 0,
                consumed_count: 0,
            }
        })
        .collect();
        let mut schedule = Self {
            tasks,
            current: None,
            watch: Watch::default(),
            parent: None,
            returning: false,
            restarted: Vec::new(),
        };
        schedule.choose(0);
        schedule
    }

    pub fn choose(&mut self, now: u64) {
        self.current = self
            .tasks
            .iter()
            .position(|p| matches!(p.status, Status::Deferred { due_ms, .. } if due_ms <= now))
            .or_else(|| self.tasks.iter().position(|p| p.status == Status::Pending));
        if let Some(i) = self.current {
            self.tasks[i].status = Status::Pending;
        }
    }

    pub fn on_home(&mut self, now: u64) {
        if self.returning {
            self.returning = false;
            self.watch = Watch::default();
        }
        if self.parent.is_none()
            && self
                .current
                .is_none_or(|i| self.tasks[i].status == Status::Pending)
        {
            self.choose(now);
        }
    }

    pub fn is_detour(&self) -> bool {
        self.parent.is_some()
    }

    pub fn interrupt(&mut self, now: u64) {
        let Some(shop) = self.tasks.iter().position(|p| p.kind == K::LimitedShop) else {
            return;
        };
        if let Some(i) = self.current
            && i != shop
        {
            self.parent = Some((i, std::mem::take(&mut self.watch), now));
        }
        self.current = Some(shop);
        self.tasks[shop].status = Status::Active;
    }

    pub fn finish(&mut self, status: Status, now: u64) {
        let Some(i) = self.current else { return };
        self.tasks[i].status = status;
        if let Some((parent, mut watch, since)) = self.parent.take() {
            watch.suspend_for(now.saturating_sub(since));
            self.watch = watch;
            self.current = Some(parent);
        } else {
            self.watch = Watch::default();
            self.returning = true;
            self.choose(now);
        }
    }

    pub fn summary(&self) -> &'static str {
        if self
            .tasks
            .iter()
            .any(|p| matches!(p.status, Status::Deferred { .. }))
        {
            super::WAIT_DAILY_DEFERRED
        } else if self
            .tasks
            .iter()
            .any(|p| matches!(p.status, Status::Completed | Status::SkippedNoTickets | Status::SkippedClosed))
        {
            if self.tasks.iter().any(|p| matches!(p.status, Status::Unavailable { .. })) {
                "daily suite partially complete"
            } else {
                "daily suite complete"
            }
        } else {
            "daily suite unavailable"
        }
    }
}
