//! Daily task decisions from controls observed on the current frame.
use serde::{Deserialize, Serialize};
use uma_core::{ActionIntent, ConsumableKind, DailyParityConfig, DailyRaceKind, DailyTaskConfig, SceneId};

mod dispatch;
mod status;
mod lifecycle;
mod scheduler;
use crate::flow::Point;
use crate::parity_ops::ScrollGesture;
use crate::{
    ArenaEvidence, ClubEvidence, CollectionEvidence, DailyParityState, DailyRacePlan, ParityFrameControls,
    RaceEvidence, RecruitEvidence, ShopEvidence,
};
pub use lifecycle::DailyMode;
pub(crate) use scheduler::RESEND_MS;
use scheduler::{Schedule, Watch};

/// The wait on Home for a task that was put off. The watchdog knows it by this text.
pub(crate) const WAIT_DAILY_DEFERRED: &str = "daily work deferred";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailyTaskKind {
    TeamTrials,
    DailyRaces,
    LegendRace,
    ClubShoes,
    LimitedShop,
    PresentsAndMissions,
    FreeGacha,
}

pub use status::DailyTaskStatus;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyTaskProgress {
    pub kind: DailyTaskKind,
    pub status: DailyTaskStatus,
    pub attempts: u32,
    pub consumed_count: u32,
}

#[derive(Debug, Clone)]
pub struct ShopOffer {
    pub item_name: String,
    pub price: u32,
    pub purchased: bool,
    pub target: Point,
}

#[derive(Debug, Clone, Copy)]
pub enum DailyLayoutIssue {
    Uncalibrated(DailyTaskKind),
    AmbiguousCharge,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DailyObservation<'a> {
    pub scene: SceneId,
    pub stable: bool,
    pub downloading: bool,
    pub tickets_remaining: Option<u32>,
    pub rp_remaining: Option<u32>,
    pub task_entry: Option<(DailyTaskKind, Point)>,
    pub primary_action: Option<Point>,
    pub confirm_button: Option<Point>,
    pub home_button: Option<Point>,
    pub dismiss_modal: Option<Point>,
    pub shop_offers: &'a [ShopOffer],
    pub layout_issue: Option<DailyLayoutIssue>,
    pub paid_retry_required: bool,
    pub account_takeover_detected: bool,
    pub receipt: Option<&'a str>,
    pub task_completed: bool,
}

/// A labeled control from a selection screen. A missing configured choice must
/// never fall through to a generic confirmation on that screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DailyChoice {
    Opponent(u8),
    Race(DailyRaceKind),
    Legend { slot: u8, limited: bool },
    RequestShoes,
    DonateShoes(u8),
    FreeDraw,
    Recruit(RecruitEvidence),
    Arena(ArenaEvidence),
    RaceEvidence(RaceEvidence),
    Club(ClubEvidence),
    Collection(CollectionEvidence),
    Shop(ShopEvidence),
    Banner { signature: u64, frame: u64, count: Option<u8>, zero_tickets: bool },
    NextBanner,
    SaleNotice(u64),
}

#[derive(Debug, Default)]
pub struct DailyControls<'a> {
    /// Some(empty) means a selection page with no recognized choices.
    pub choices: Option<&'a [(DailyChoice, Point)]>,
    /// Present only when the shop has another page.
    pub next_page: Option<ScrollGesture>,
}

pub(crate) struct DailyFrame<'a> {
    pub obs: &'a DailyObservation<'a>,
    pub choices: &'a [(DailyChoice, Point)],
    pub next_page: Option<ScrollGesture>,
    pub config: &'a DailyTaskConfig,
    pub policy: &'a DailyParityConfig,
    pub parity: &'a ParityFrameControls,
    pub race_plan: DailyRacePlan,
    pub attempt: u32,
    pub now_ms: u64,
}

pub(crate) enum Step {
    Act(ActionIntent),
    Navigate(Point, &'static str),
    Complete,
    Exhausted,
    /// The game has closed this for now. That does not hold up a career that follows.
    Closed,
    Unavailable(&'static str),
    Defer(&'static str),
    Pause(&'static str),
}

enum Dispatch {
    Navigate(SceneId),
    Task(DailyTaskKind),
    Visit(u64),
}

/// A sent tap, the task state from before it and its time.
type UnprovenTap = (ActionIntent, DailyParityState, u64);

pub struct DailyRunner {
    schedule: Schedule,
    calibrated: Option<Vec<DailyTaskKind>>,
    config: DailyTaskConfig,
    policy: DailyParityConfig,
    parity: DailyParityState,
    race_plan: DailyRacePlan,
    proposal: Option<(ActionIntent, Dispatch)>,
    unproven: Option<UnprovenTap>,
    pending: Option<(usize, ConsumableKind, String)>,
    verified_seq: u64,
    last_active: Option<u64>,
    active_ms: u64,
    clock: std::time::Instant,
    now: u64,
    start: Option<u64>,
    day: Option<i64>,
    mode: DailyMode,
    revision: u64,
    refresh: Option<(DailyTaskConfig, DailyParityConfig)>,
}

impl DailyRunner {
    pub fn new(cfg: &DailyTaskConfig) -> Self {
        Self::with_parity(cfg, &DailyParityConfig::default())
    }

    pub fn with_parity(cfg: &DailyTaskConfig, policy: &DailyParityConfig) -> Self {
        let parity = DailyParityState::new(cfg, policy);
        Self {
            schedule: Schedule::new(cfg, parity.presents_missions()),
            calibrated: None,
            config: cfg.clone(),
            policy: policy.clone(),
            parity,
            race_plan: DailyRacePlan::from(cfg),
            proposal: None,
            unproven: None,
            pending: None,
            verified_seq: 0,
            last_active: None,
            active_ms: 0,
            clock: std::time::Instant::now(),
            now: 0,
            start: None,
            day: None,
            mode: DailyMode::DailyOnly,
            revision: 0,
            refresh: None,
        }
    }

    pub fn decide(&mut self, obs: &DailyObservation<'_>) -> ActionIntent {
        self.decide_with_controls(obs, &DailyControls::default())
    }
    pub fn decide_with_controls(&mut self, obs: &DailyObservation<'_>, controls: &DailyControls<'_>) -> ActionIntent {
        self.decide_with_parity(obs, controls, &ParityFrameControls::default())
    }
    pub fn decide_with_parity(
        &mut self,
        obs: &DailyObservation<'_>,
        controls: &DailyControls<'_>,
        parity: &ParityFrameControls,
    ) -> ActionIntent {
        self.decide_at(self.clock.elapsed().as_millis() as u64, obs, controls, parity)
    }

    /// One monotonic clock for the whole suite, independent of scene identity.
    pub fn decide_at(
        &mut self,
        now_ms: u64,
        obs: &DailyObservation<'_>,
        controls: &DailyControls<'_>,
        parity: &ParityFrameControls,
    ) -> ActionIntent {
        use DailyTaskKind as K;
        use DailyTaskStatus as Status;
        use SceneId as S;
        self.proposal = None;
        self.apply_queued_policy();
        self.now = self.now.max(now_ms);
        let now = self.now;
        if obs.account_takeover_detected {
            return self.pause("account_login_takeover_detected");
        }
        if let Some(i) = self.schedule.current
            && let Status::Paused { reason } = &self.schedule.tasks[i].status
        {
            return ActionIntent::Stop { reason: reason.clone() };
        }
        // Only Home shows that nothing is in the way of a task that was put off.
        if self.schedule.current.is_none() && !self.schedule.returning && !self.is_complete()
            && obs.stable && !obs.downloading && obs.scene == S::Home
        {
            self.schedule.choose(now);
            self.last_active = None;
            self.start = None;
            self.schedule.watch = Watch::default();
            if self.schedule.current.is_none() {
                return wait(WAIT_DAILY_DEFERRED);
            }
        }
        if let Some(previous) = self.last_active.replace(now) {
            self.active_ms = self.active_ms.saturating_add(now.saturating_sub(previous));
        }
        if now.saturating_sub(*self.start.get_or_insert(now)) >= 30 * 60_000 {
            return self.pause("daily suite deadline");
        }
        if let Some(reason) = self.schedule.watch.expire(now) {
            return self.pause(reason);
        }
        if !obs.stable || obs.downloading {
            return wait("await settled daily observation");
        }
        if self.schedule.watch.observe_restart(obs.scene, now) {
            self.verified_seq += 1;
        }
        if self.pending.is_some() {
            return wait("await daily spend receipt");
        }
        if obs.scene == S::Home {
            self.schedule.on_home(now)
        }
        let Some(kind) = self.active_task() else {
            return match obs.scene {
                S::Home if !self.is_complete() => wait(WAIT_DAILY_DEFERRED),
                S::Home => ActionIntent::Stop { reason: self.schedule.summary().into() },
                S::SystemModal => self.navigate(obs.scene, obs.dismiss_modal, "dismiss notice"),
                S::TitleStart | S::StartupLogo => {
                    self.navigate(obs.scene, obs.primary_action.or(obs.confirm_button), "start")
                }
                _ => self.navigate(obs.scene, obs.home_button, "return home"),
            };
        };
        let choices = controls.choices.unwrap_or_default();
        let back = || {
            choices.iter().find_map(|(choice, p)| (*choice == DailyChoice::Shop(ShopEvidence::ReturnToParent)).then_some(*p))
        };
        if obs.scene == S::SystemModal {
            if self.config.limited_shop
                && self.refresh.is_none()
                && kind != K::LimitedShop
                && !self.schedule.returning
                && let Some((DailyChoice::SaleNotice(sale), point)) =
                    choices.iter().find(|(c, _)| matches!(c, DailyChoice::SaleNotice(_)))
                && Some(*point) != obs.dismiss_modal
                && self.parity.shop.available(*sale)
            {
                return self.offer(tap(*point, "visit limited sale"), Dispatch::Visit(*sale));
            }
            return self.navigate(obs.scene, obs.dismiss_modal, "dismiss notice");
        }
        if matches!(obs.layout_issue,Some(DailyLayoutIssue::Uncalibrated(k)) if k==kind)
        {
            return self.finish(Step::Unavailable("uncalibrated_daily_layout"), obs);
        }
        if self.schedule.returning {
            return self.navigate(obs.scene, obs.home_button, "return home");
        }
        if matches!(obs.layout_issue, Some(DailyLayoutIssue::AmbiguousCharge)) {
            return wait("await unambiguous daily cost");
        }
        match obs.scene {
            S::Home | S::DailyMenu => {
                if obs.scene == S::DailyMenu && obs.tickets_remaining == Some(0)
                    && matches!(kind, K::DailyRaces | K::LegendRace)
                    && obs.task_entry.is_some_and(|(task, _)| task == kind)
                    && !self.parity.pending_result()
                {
                    return self.finish(Step::Exhausted, obs);
                }
                if obs.scene == S::DailyMenu && obs.task_entry.is_some_and(|(task, _)| task == kind)
                    && self.schedule.watch.observe_menu(now)
                {
                    self.verified_seq += 1;
                }
                if obs.scene == S::Home && kind == K::PresentsAndMissions
                    && self.parity.presents_missions().presents_done
                {
                    let mission = choices.iter().find_map(|(c, p)| {
                        matches!(c, DailyChoice::Collection(CollectionEvidence::Open(crate::ClaimTab::Daily)))
                            .then_some(*p)
                    });
                    return self.navigate(obs.scene, mission, "open daily missions");
                }
                let target = match obs.task_entry {
                    Some((k, p)) if k == kind => Some(p),
                    None if obs.scene == S::Home
                        && matches!(kind, K::TeamTrials | K::DailyRaces | K::LegendRace) =>
                    {
                        obs.primary_action
                    }
                    _ => None,
                };
                return self.navigate(obs.scene, target, "open daily task menu or entry");
            }
            S::TitleStart | S::StartupLogo => {
                return self.navigate(obs.scene, obs.primary_action.or(obs.confirm_button), "start");
            }
            S::LimitedShop
                if kind != K::LimitedShop
                    && self.config.limited_shop
                    && self.refresh.is_none()
                    && obs.layout_issue.is_none() =>
            {
                if let Some(sale) = choices.iter().find_map(|(c, _)| match *c {
                    DailyChoice::Shop(ShopEvidence::Page { sale, .. }) => Some(sale),
                    _ => None,
                }) && self.parity.shop.available(sale)
                {
                    self.schedule.interrupt(now);
                    self.parity.shop.visit(sale);
                    return wait("observed limited sale");
                }
                return self.navigate(obs.scene, back(), "return to interrupted daily task");
            }
            scene if !kind.owns(scene) => {
                return self.navigate(scene, obs.home_button, "return home");
            }
            _ => {}
        }
        self.schedule.watch.enter(now);
        let task = &mut self.schedule.tasks[self.schedule.current.unwrap()];
        task.status = Status::Active;
        let ctx = DailyFrame {
            obs,
            choices,
            next_page: controls.next_page,
            config: &self.config,
            policy: &self.policy,
            parity,
            race_plan: self.race_plan,
            attempt: task.attempts + 1,
            now_ms: now,
        };
        let coverage = self.parity.coverage(kind);
        let mut step = self.parity.step(kind, &ctx);
        if matches!(step, Step::Act(ActionIntent::Wait { .. }))
            && let Some(again) = Self::dropped_tap(self.unproven.as_ref(), &mut self.parity, kind, &ctx)
        {
            step = again;
        }
        if self.parity.coverage(kind) > coverage {
            self.schedule.watch.settle(now);
            self.verified_seq += 1;
        }
        if self.schedule.is_detour() && matches!(step, Step::Complete | Step::Defer(_) | Step::Unavailable(_)) {
            self.finish(step, obs);
            return self.navigate(obs.scene, back(), "return to interrupted daily task");
        }
        if self.refresh.is_some() && !self.parity.pending_result() && matches!(step, Step::Act(_) | Step::Navigate(..)) {
            self.apply_queued_policy();
            return wait("reobserve after policy change");
        }
        self.finish(step, obs)
    }

    fn finish(&mut self, step: Step, obs: &DailyObservation<'_>) -> ActionIntent {
        use DailyTaskStatus as Status;
        let kind = self.active_task().unwrap();
        let status = match step {
            Step::Navigate(point, reason) => return self.navigate(obs.scene, Some(point), reason),
            Step::Act(intent) => return self.offer(intent, Dispatch::Task(kind)),
            Step::Pause(reason) => return self.pause(reason),
            Step::Complete => Status::Completed,
            Step::Exhausted => Status::SkippedNoTickets,
            Step::Closed => Status::SkippedClosed,
            Step::Defer(reason) => {
                if kind == DailyTaskKind::FreeGacha {
                    self.parity.gacha.reset()
                }
                Status::Deferred { due_ms: self.now.saturating_add(kind.recheck_ms()), reason: reason.into() }
            }
            Step::Unavailable(reason) => Status::Unavailable { reason: reason.into() },
        };
        let reason = match &status {
            Status::Unavailable { reason } | Status::Deferred { reason, .. } => reason.clone(),
            _ => "await completed daily transition".into(),
        };
        self.verified_seq += 1;
        self.unproven = None;
        self.schedule.finish(status, self.now);
        if self.schedule.returning && obs.scene != SceneId::Home && obs.home_button.is_some() {
            return self.navigate(obs.scene, obs.home_button, "return home");
        }
        wait(&reason)
    }

    fn pause(&mut self, reason: &str) -> ActionIntent {
        if let Some(i) = self.schedule.current {
            self.schedule.tasks[i].status = DailyTaskStatus::Paused { reason: reason.into() };
        }
        ActionIntent::Stop { reason: reason.into() }
    }
}

pub(crate) fn tap((x, y): Point, reason: &str) -> ActionIntent {
    ActionIntent::Tap { x, y, reason: reason.into() }
}
pub(crate) fn button(point: Option<Point>, reason: &str) -> ActionIntent {
    point.map_or_else(|| wait("await observed button"), |p| tap(p, reason))
}
pub(crate) fn wait(reason: &str) -> ActionIntent {
    ActionIntent::Wait { ms: 0, reason: reason.into() }
}

#[cfg(test)]
pub(crate) mod tests;
