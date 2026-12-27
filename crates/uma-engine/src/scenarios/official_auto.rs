//! The game's own automatic career, 自主训练养成: choose it on the last page, wait, hand over.
//! Preparation, TP, the start tap and everything from the first career page on stay ordinary.
//! The bubble on home is the only state that has to survive a restart, and the game shows it.
use uma_core::{ActionIntent, AppConfig, SceneId};
use uma_vision::official_auto::{CareerTab, OfficialPage, PlanList, StartTabs, StoredPlan};

use super::{CONFIRM_PREPARATION, ListSwipe, ScenarioContext, ScenarioRouter, navigate, stop, tap, wait};

/// The fixed text of the wait for the career. Watchdog and recovery know it by this name.
pub const WAIT_OFFICIAL_AUTO_REASON: &str = "await official auto career";
/// The chosen race plan is not among the stored ones, or it is empty.
pub const RACE_PLAN_MISSING: &str = "race_plan_missing";

const MINUTE: u64 = 60_000;
const CAREER_MS: u64 = 50 * MINUTE;
const GRACE_MS: u64 = 2 * MINUTE;
/// Pictures of the dialog without a readable time before the usual length counts.
const UNREAD_LOOKS: u8 = 3;
/// The game keeps eight plans and shows two. Twice the way through them finds every one.
const PLAN_SWIPES: u8 = 14;
/// An unmoved list has missed the swipe after this time.
const SWIPE_ANSWER_MS: u64 = 1_200;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Waiting {
    since_ms: u64,
    /// Next look into the dialog. None until its time was read once.
    due_ms: Option<u64>,
    unread: u8,
}

impl Waiting {
    /// Returns whether the wait has an end now.
    fn read(&mut self, remaining_secs: Option<u32>, now_ms: u64) -> bool {
        self.due_ms = Some(match remaining_secs {
            Some(secs) => now_ms + u64::from(secs) * 1_000 + GRACE_MS,
            None => {
                self.unread = self.unread.saturating_add(1);
                if self.unread < UNREAD_LOOKS {
                    return false;
                }
                (self.since_ms + CAREER_MS).max(now_ms + GRACE_MS)
            }
        });
        true
    }

    fn over(&self, now_ms: u64) -> bool {
        self.due_ms.is_none_or(|due| now_ms >= due)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Phase {
    #[default]
    Configure,
    Launched { at_ms: u64 },
    Waiting(Waiting),
    /// The game said that it is over. The next career page belongs to the ordinary code.
    Finished,
    Ordinary,
}

/// The way through the list of stored plans, from its opening to 启用.
#[derive(Debug, Default)]
struct PlanSearch {
    seen: Vec<StoredPlan>,
    swiped: Option<(Vec<StoredPlan>, u64)>,
    swipes: u8,
}

fn unmoved(a: &[StoredPlan], b: &[StoredPlan]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.number == b.number && a.y.abs_diff(b.y) <= 3)
}

impl PlanSearch {
    fn step(&mut self, number: u8, plans: &[StoredPlan], list: PlanList, now_ms: u64) -> ActionIntent {
        // A tap into a list that still rolls could hit the plan below.
        let rests = unmoved(&std::mem::replace(&mut self.seen, plans.to_vec()), plans);
        let answered = self.swiped.as_ref().is_none_or(|(before, at)| !unmoved(before, plans) || now_ms >= at + SWIPE_ANSWER_MS);
        if plans.is_empty() || !rests || !answered {
            return wait("await the list of race plans");
        }
        if let Some(load) = plans.iter().find(|plan| plan.number == number).and_then(|plan| plan.load) {
            return tap(load, "load the stored race plan");
        }
        if self.swipes >= PLAN_SWIPES {
            return stop(RACE_PLAN_MISSING);
        }
        self.swipes += 1;
        self.swiped = Some((plans.to_vec(), now_ms));
        let back = plans.iter().all(|plan| plan.number > number);
        let (from, to) = if back { (list.upper, list.lower) } else { (list.lower, list.upper) };
        ListSwipe { from, to, duration_ms: 500 }.intent("look for the stored race plan")
    }
}

#[derive(Debug, Default)]
pub struct OfficialAutoController {
    phase: Phase,
    /// The stored race plan of the settings is in this start.
    plan_loaded: bool,
    search: PlanSearch,
    /// The start button of this picture starts the automatic career.
    armed: bool,
}

fn career_page(scene: SceneId) -> bool {
    use SceneId::*;
    matches!(scene, CultivationLobby | Training | Outing | EventChoice | RaceEntry | RaceResult
        | AlarmPrompt | Inheritance | SkillPurchase | SkillEvolution | FactorResult | FactorConfirm | CraneGame
        | UafConsultation | UafSportOverview)
}

impl OfficialAutoController {
    /// Every settled picture, before anything decides on it.
    pub(crate) fn observe(&mut self, scene: SceneId, page: Option<&OfficialPage>, now_ms: u64) {
        self.armed = false;
        if matches!(scene, SceneId::Home | SceneId::PrepScenario | SceneId::PrepTrainee | SceneId::PrepLegacy | SceneId::PrepDeck) {
            self.plan_loaded = false;
        }
        if !matches!(page, Some(OfficialPage::StoredPlans { .. })) {
            self.search = PlanSearch::default();
        }
        let launched = matches!(self.phase, Phase::Launched { .. });
        // The running career plays animations too, and those are the game's own.
        let plays = launched || matches!(&self.phase, Phase::Waiting(wait) if wait.due_ms.is_none() || !wait.over(now_ms));
        match scene {
            _ if career_page(scene) => self.phase = Phase::Ordinary,
            SceneId::CareerPlayback if !plays => self.phase = Phase::Ordinary,
            SceneId::PrepScenario | SceneId::PrepTrainee | SceneId::PrepLegacy => self.phase = Phase::Configure,
            // The tapped page stays a little longer.
            SceneId::PrepDeck | SceneId::PrepConfirm if !launched => self.phase = Phase::Configure,
            SceneId::Home if self.phase == Phase::Ordinary => self.phase = Phase::Configure,
            _ => {}
        }
    }

    /// From the start tap to the first career page.
    pub(crate) fn owns_page(&self) -> bool {
        !matches!(self.phase, Phase::Configure | Phase::Ordinary)
    }

    /// Nothing taps through animations while the game plays by itself. With the setting on, a session
    /// that has seen no page yet may have begun in the middle of such a career.
    pub(crate) fn leaves_playback(&self, enabled: bool) -> bool {
        match self.phase {
            Phase::Launched { .. } | Phase::Waiting(_) => false,
            Phase::Configure => !enabled,
            Phase::Finished | Phase::Ordinary => true,
        }
    }

    pub(crate) fn note_dispatched(&mut self, intent: &ActionIntent, now_ms: u64) {
        let ActionIntent::Tap { reason, .. } = intent else { return };
        if self.armed && reason == CONFIRM_PREPARATION {
            self.phase = Phase::Launched { at_ms: now_ms };
        }
    }

    /// A start without proof is asked for again. A known end stays known through a restart.
    pub(crate) fn clear_uncommitted(&mut self) {
        if matches!(self.phase, Phase::Launched { .. }) {
            self.phase = Phase::Configure;
        }
    }

    /// The player had the game in hand. The bubble tells what is true now.
    pub(crate) fn resume(&mut self) { *self = Self::default(); }

    fn waiting(&mut self, now_ms: u64) -> &mut Waiting {
        if !matches!(self.phase, Phase::Waiting(_)) {
            let since_ms = if let Phase::Launched { at_ms } = self.phase { at_ms } else { now_ms };
            self.phase = Phase::Waiting(Waiting { since_ms, due_ms: None, unread: 0 });
        }
        let Phase::Waiting(waiting) = &mut self.phase else { unreachable!("set above") };
        waiting
    }

    /// None leaves the page to the ordinary code.
    fn decide(
        &mut self, page: Option<&OfficialPage>, scene: SceneId, cfg: &AppConfig, now_ms: u64,
    ) -> Option<ActionIntent> {
        use OfficialPage::*;
        let enabled = cfg.parity.official_auto;
        let Some(page) = page else {
            return match scene {
                // The start button would begin whatever career the page shows.
                SceneId::PrepConfirm if enabled => Some(wait("await the career tabs")),
                // The way back into the game.
                SceneId::StartupLogo | SceneId::TitleStart | SceneId::ConnectionError | SceneId::DownloadPrompt => None,
                // The player may look at any other page meanwhile.
                _ => self.home(now_ms),
            };
        };
        let launched = matches!(self.phase, Phase::Launched { .. });
        Some(match page {
            Start(tabs) => return self.start(tabs, cfg),
            // Without our own start tap the choice on the page behind is not verified.
            StartQuestion { accept, cancel } =>
                navigate(if enabled && launched { *accept } else { *cancel }, "answer the automatic career question"),
            RacePlanQuestion { number, accept, cancel } => {
                let official = &cfg.parity.official;
                // Another plan than the chosen one is declined. The chosen one is then loaded from the list.
                let wanted = official.race_plan.map_or(official.load_race_plan, |plan| *number == Some(plan));
                navigate(if enabled && wanted { *accept } else { *cancel }, "answer the race plan question")
            }
            RacePlan { stored, .. } if self.wants_plan(cfg).is_some() => navigate(*stored, "open the stored race plans"),
            RacePlan { close, .. } => navigate(*close, "close the race plan"),
            StoredPlans { plans, list, close } => match self.wants_plan(cfg) {
                Some(number) => self.search.step(number, plans, *list, now_ms),
                None => navigate(*close, "close the stored race plans"),
            },
            PlanOverwrite { number, accept, cancel } => {
                let wanted = number.is_some() && *number == self.wants_plan(cfg);
                navigate(if wanted { *accept } else { *cancel }, "answer whether the plan replaces the races")
            }
            PlanLoaded { close } => {
                self.plan_loaded = true;
                navigate(*close, "close the loaded race plan")
            }
            Finished { confirm } => {
                self.phase = Phase::Finished;
                navigate(*confirm, "close the automatic career result")
            }
            HomeFinished => {
                self.phase = Phase::Finished;
                return None;
            }
            HomeRunning => {
                self.waiting(now_ms).unread = 0;
                return self.home(now_ms);
            }
            Dialog { remaining_secs: Some(0), open, .. } => {
                self.phase = Phase::Finished;
                navigate(*open, "open the finished automatic career")
            }
            Dialog { remaining_secs, cancel, .. } => {
                if self.waiting(now_ms).read(*remaining_secs, now_ms) {
                    navigate(*cancel, "leave the running automatic career")
                } else {
                    wait("await the remaining time")
                }
            }
            Running { remaining_secs } => {
                let waiting = self.waiting(now_ms);
                if waiting.due_ms.is_none() {
                    waiting.read(Some(*remaining_secs), now_ms);
                }
                // Past its time this page is a stall like any other. After the restart home tells what is true.
                wait(if waiting.over(now_ms) { "await the end of the automatic career" } else { WAIT_OFFICIAL_AUTO_REASON })
            }
        })
    }

    fn wants_plan(&self, cfg: &AppConfig) -> Option<u8> {
        cfg.parity.official.race_plan.filter(|_| cfg.parity.official_auto && !self.plan_loaded)
    }

    fn home(&self, now_ms: u64) -> Option<ActionIntent> {
        let Phase::Waiting(waiting) = &self.phase else { return None };
        // Without an end, or after it, the ordinary tap on 养成 opens the dialog.
        (!waiting.over(now_ms)).then(|| wait(WAIT_OFFICIAL_AUTO_REASON))
    }

    fn start(&mut self, tabs: &StartTabs, cfg: &AppConfig) -> Option<ActionIntent> {
        let (enabled, wanted) = (cfg.parity.official_auto, cfg.parity.official.policy);
        match tabs.active {
            None => Some(wait("await the career tabs")),
            Some(CareerTab::Manual) if !enabled => None,
            Some(CareerTab::Automatic) if !enabled => Some(tap(tabs.manual, "choose the ordinary career")),
            Some(CareerTab::Manual) => Some(tap(tabs.automatic, "choose the automatic career")),
            Some(CareerTab::Automatic) if tabs.policy == Some(wanted) && self.wants_plan(cfg).is_some() =>
                Some(navigate(tabs.edit_plan, "open the race plan")),
            Some(CareerTab::Automatic) if tabs.policy == Some(wanted) => {
                self.armed = true;
                None
            }
            Some(CareerTab::Automatic) => {
                let circle = tabs.policies.iter().find(|(policy, _)| *policy == wanted).map(|&(_, at)| at);
                Some(navigate(circle.filter(|_| tabs.policy.is_some()), "choose the automatic career policy"))
            }
        }
    }
}

impl ScenarioRouter {
    pub(super) fn official_auto_step(&mut self, ctx: &ScenarioContext<'_>, scene: SceneId) -> Option<ActionIntent> {
        if scene == SceneId::PrepConfirm && self.prep_deck.leaves_confirmation(&ctx.config.prep, &ctx.prep) {
            return None;
        }
        let ours = ctx.game.fresh && !ctx.downloading && ctx.game.input_lease == uma_core::InputLease::Auto
            && self.paused.is_none();
        ours.then(|| self.official_auto.decide(
            ctx.official_page, scene, ctx.config, ctx.now_ms,
        )).flatten()
    }
}
