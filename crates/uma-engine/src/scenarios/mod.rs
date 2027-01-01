//! Route one committed turn and its observed controls to a single executor intent.
pub mod alarm_policy;
pub(crate) mod career_actions;
pub use career_actions::AlarmControls;
pub mod crane_and_postrun;
mod nav_roi;
pub(crate) const RETURN_HOME_AFTER_CAREER: &str = "return home after career";
/// The green button of a preparation page, on the last one the start itself.
const CONFIRM_PREPARATION: &str = "confirm preparation";
pub mod official_auto;
pub mod prep;
pub mod prep_legacy_filter;
mod progress;
pub(crate) mod turn_priority;
pub use turn_priority::PreRaceSkillVisits;
pub mod uaf;

pub use crate::flow::FlowDecision;
pub use alarm_policy::*;
pub use crane_and_postrun::*;
pub use nav_roi::ListSwipe;
pub(crate) use nav_roi::ANSWER_MS as NAV_ANSWER_MS;
pub(crate) use nav_roi::{
    LastNavTap, TappedPage, awaits_answer, button, is_recent_nav_tap, local_tap_roi_hash, navigate, spend, stop, tap, wait,
};
pub use official_auto::*;
pub use prep::*;
pub use prep_legacy_filter::*;
pub use uaf::*;

use crate::flow::Point;
use crate::{
    CommittedSnapshot, FlowInput, BatchPolicy, StallLevel, StallReport,
    Watchdog,
};
use uma_brain::{
    EventDecision, RaceTurnContext, RuleTurnInput,
};
use uma_core::{
    ActionIntent, AppConfig, InputLease, ScenarioKind, SceneId, SnapshotIdentity,
};
use uma_vision::{ScreenSnapshot, official_auto::OfficialPage};

mod context;
pub use context::ScenarioContext;




type PendingSelectTap = (String, u16, u64, u64, (i32, i32));

pub struct ScenarioRouter {
    watchdog: Watchdog,
    progress: Option<(String, u16, SceneId, Option<u16>, u32)>,
    paused: Option<String>,
    policy: BatchPolicy,
    results: RunResults,
    pub(crate) uaf: uaf::VisionUafConsultController,
    legacy_filter: LegacyFilterState,
    prep_deck: PrepDeckState,
    natural_tp: prep::NaturalTp,
    /// The last picture was a declared wait.
    declared: bool,
    /// The start was tapped on the last page. The deck behind it shows through until the career opens.
    start_sent: bool,
    official_auto: OfficialAutoController,
    pending_select: Option<PendingSelectTap>,
    last_nav_tap: Option<LastNavTap>,
    tapped_page: Option<TappedPage>,
}

impl ScenarioRouter {
    pub fn new(policy: BatchPolicy, watchdog: Watchdog) -> Self {
        Self {
            watchdog,
            progress: None,
            paused: None,
            policy,
            results: Default::default(), uaf: Default::default(),
            legacy_filter: Default::default(), prep_deck: Default::default(),
            natural_tp: Default::default(), declared: false,
            start_sent: false, official_auto: Default::default(),
            pending_select: None,
            last_nav_tap: None,
            tapped_page: None,
        }
    }

    pub(crate) fn after_restart(&mut self) {
        self.watchdog.await_first_frame();
        self.last_nav_tap = None;
        self.tapped_page = None;
    }

    pub(crate) fn skip_watchdog_time(&mut self, ms: u64) {
        self.watchdog.skip(ms);
    }

    pub(crate) fn note_sweep_progress(&mut self, now_ms: u64) {
        self.watchdog.record_progress(now_ms);
    }


    pub(crate) fn evaluate_watchdog(&mut self, now_ms: u64, scene: SceneId, downloading: bool) -> StallReport {
        self.watchdog.evaluate(now_ms, scene, downloading)
    }

    pub(crate) fn clear_uncommitted(&mut self) {
        self.results.clear_uncommitted();
        self.uaf.clear_uncommitted();
        self.official_auto.clear_uncommitted();
        self.prep_deck.clear_uncommitted();
        self.natural_tp.end_hold();
        self.start_sent = false;
        self.pending_select = None;
    }

    pub(crate) fn batch_complete(&self) -> bool {
        self.results.completed >= self.policy.max_runs
    }

    /// Only between two careers. One that is running is played to its end, even if the player
    /// has lowered the number meanwhile.
    fn ends_batch(&self, scene: SceneId) -> bool {
        self.batch_complete() && !self.official_auto.owns_page()
            && (scene == SceneId::Home || uma_vision::scene::is_prep_page(scene))
    }

    pub(crate) fn target_kept(&self) -> bool {
        self.results.target_kept()
    }

    pub fn resume(&mut self, now_ms: u64) {
        self.paused = None;
        self.official_auto.resume();
        self.watchdog.record_progress(now_ms);
    }

    pub fn set_policy(&mut self, policy: BatchPolicy) {
        self.policy = policy;
        if self.paused.as_deref() == Some("batch complete") {
            self.paused = None;
        }
    }

    pub(crate) fn official_auto(&self) -> &OfficialAutoController { &self.official_auto }
    pub(crate) fn official_auto_mut(&mut self) -> &mut OfficialAutoController { &mut self.official_auto }

    pub fn reset_batch(&mut self, now_ms: u64) {
        self.results = Default::default();
        self.uaf.reset();
        self.legacy_filter = Default::default();
        self.prep_deck.clear_uncommitted();
        self.natural_tp = Default::default();
        self.official_auto.resume();
        self.start_sent = false;
        self.last_nav_tap = None;
        self.paused = None;
        self.watchdog.record_progress(now_ms);
    }

    pub(crate) fn is_recent_nav_tap_with_frame(
        &self, scene: SceneId, subpage: Option<u16>, x: i32, y: i32, now_ms: u64,
        frame: Option<&uma_core::Frame>,
    ) -> bool {
        is_recent_nav_tap(self.last_nav_tap, scene, subpage, x, y, now_ms, frame)
            || awaits_answer(self.last_nav_tap, self.tapped_page.as_ref(), scene, now_ms, frame)
    }

    #[cfg(test)]
    pub(crate) fn note_nav_dispatched(
        &mut self,
        scene: SceneId,
        subpage: Option<u16>,
        now_ms: u64,
        intent: &ActionIntent,
    ) {
        self.note_nav_dispatched_with_roi(scene, subpage, now_ms, intent, None);
    }

    pub(crate) fn note_nav_dispatched_with_roi(
        &mut self,
        scene: SceneId,
        subpage: Option<u16>,
        now_ms: u64,
        intent: &ActionIntent,
        frame: Option<&uma_core::Frame>,
    ) {
        match intent {
            ActionIntent::Tap { x, y, reason } => {
                self.start_sent |= scene == SceneId::PrepConfirm && reason == CONFIRM_PREPARATION;
                let stamp = frame.and_then(|f| local_tap_roi_hash(f, *x, *y));
                self.last_nav_tap = Some((scene, subpage, *x, *y, now_ms, stamp));
                self.tapped_page = frame.and_then(|f| TappedPage::new(f, (*x, *y)));
            }
            _ => self.last_nav_tap = None,
        }
    }



    #[cfg(test)]
    pub(crate) fn mark_skills_finished(&mut self, identity: &SnapshotIdentity, turn: u16) {
        // Standalone legacy post-run callers have no shop controller. Live
        // exits always bind their actual scope before the dispatch callback.
        let (post, sig) = self.results.skill_visit.take().unwrap_or_else(|| {
            (true, crate::vision_skill_shop::skill_policy_signature(&AppConfig::default()))
        });
        self.mark_skills_finished_for(identity, turn, post, sig);
    }

    pub(crate) fn mark_skills_finished_for(
        &mut self, identity: &SnapshotIdentity, turn: u16, post_career: bool, policy_sig: u64,
    ) {
        self.results.mark_skills_finished_for(identity, turn, post_career, policy_sig);
    }

    pub(crate) fn invalidate_skill_completion(&mut self) {
        self.results.skill_visit = None;
        self.results.skills_finished = None;
    }

    pub(crate) fn is_skills_finished_for(
        &self, identity: &SnapshotIdentity, turn: u16, post_career: bool, policy_sig: u64,
    ) -> bool {
        self.results.is_skills_finished_for(identity, turn, post_career, policy_sig)
    }

    /// Legacy callers may inspect completion across purposes. Hub decisions use the scoped API.
    pub fn is_skills_finished(&self, identity: &SnapshotIdentity, turn: u16) -> bool {
        self.results.finished_visit(identity, turn).is_some()
    }

    pub(crate) fn completed_runs(&self) -> u32 {
        self.results.completed
    }

    pub fn mark_vision_run_completed(&mut self, identity: &SnapshotIdentity) -> bool {
        self.results.mark_vision_run_completed(identity)
    }

    pub(crate) fn note_spend_dispatched(&mut self, kind: uma_core::ConsumableKind, key: &str) {
        if kind == uma_core::ConsumableKind::UseScenarioItem {
            self.uaf.note_dispatched(key);
        }
    }

    pub(crate) fn revert_unsent(&mut self, identity: &SnapshotIdentity, intent: &ActionIntent) {
        if matches!(
            intent,
            ActionIntent::Tap { x, y, reason }
                if reason == "select turn option"
                    && self
                        .pending_select
                        .as_ref()
                        .is_some_and(|(run_id, _, _, _, pt)| run_id == &identity.run_id && pt == &(*x, *y))
        ) {
            self.pending_select = None;
        }
        self.results.revert_unsent(identity, intent);
        self.legacy_filter.revert_unsent(intent);
        if let ActionIntent::ConsumableTap { action_key, .. } = intent { self.uaf.revert_unsent(action_key); }
    }

    /// Synchronous callers accept the returned action. The runtime proposes first
    /// and records the selection only after the executor accepts the tap.
    pub fn decide(&mut self, ctx: &ScenarioContext<'_>) -> FlowDecision {
        let decision = self.propose(ctx);
        if let ActionIntent::ConsumableTap { consumable, action_key, .. } = &decision.intent {
            self.note_spend_dispatched(*consumable, action_key);
        }
        self.note_evolution_dispatched(&decision.identity, &decision.intent);
        decision
    }

    pub(crate) fn propose(&mut self, ctx: &ScenarioContext<'_>) -> FlowDecision {
        let game = ctx.game;
        let scene = if ctx.screen.stable {
            ctx.screen.scene
        } else {
            SceneId::Unknown
        };
        if !matches!(scene, SceneId::Training | SceneId::Unknown) {
            self.pending_select = None;
        }
        // The questions the game asks after that tap still belong to the start.
        if !matches!(scene, SceneId::PrepDeck | SceneId::PrepConfirm | SceneId::Unknown)
            && !matches!(ctx.official_page, Some(OfficialPage::StartQuestion { .. } | OfficialPage::RacePlanQuestion { .. }))
        {
            self.start_sent = false;
        }
        if game.fresh {
            self.legacy_filter.sync_run(&game.identity.run_id, scene);
            if scene == SceneId::Home {
                self.prep_deck.note_home(&game.identity.run_id);
            }
        }
        self.observe_progress(ctx, scene);
        let held = self.natural_tp.reason(scene, &ctx.config.prep, &ctx.prep, ctx.now_ms)
            .map(wait)
            .or_else(|| self.official_auto_step(ctx, scene));
        let declared = held.as_ref().is_some_and(|intent| declared_wait(intent).is_some());
        // The picture after a declared wait can come late. What follows gets its full time from there.
        if std::mem::replace(&mut self.declared, declared) && !declared {
            self.watchdog.record_progress(ctx.now_ms);
        }
        let stall = match &held {
            Some(intent) => self.watchdog.evaluate_held(ctx.now_ms, scene, ctx.downloading, intent),
            None => self.evaluate_watchdog(ctx.now_ms, scene, ctx.downloading),
        };
        let mut intent = match game.scenario {
            ScenarioKind::Unsupported => stop("unsupported scenario"),
            _ if self.ends_batch(scene) => stop("batch complete"),
            _ if let Some(reason) = &self.paused => stop(reason),
            _ if ctx.flow_input.account_takeover_detected => stop("account_login_takeover_detected"),
            _ if stall.level == StallLevel::Critical => stall.critical_intent(ctx.config.ops.auto_relaunch_game),
            _ if !game.fresh || ctx.downloading || scene == SceneId::Unknown && held.is_none() => {
                wait("await fresh observation")
            }
            _ if game.input_lease != InputLease::Auto => wait("HUD owns input"),
            _ if scene == SceneId::CareerPlayback => match (ctx.scene_subpage, ctx.awaiting_receipt) {
                (Some(0xF502), false) => navigate(ctx.flow_input.continue_button, "skip race playback"),
                _ => wait("await race playback"),
            },
            _ if let Some(intent) = held => intent,
            _ if scene == SceneId::SystemModal && let Some(modal) = ctx.prep.modal.as_ref() => {
                self.decide_prep_modal(ctx, modal)
            }
            _ if scene == SceneId::EventChoice
                && let Some(event) = ctx.event_decision.filter(|d| d.requires_observation()) =>
            {
                wait(&event.reason)
            }
            _ => self.route(ctx, scene),
        };
        self.track_training_preview(ctx, scene, &mut intent);
        if let ActionIntent::Tap { x, y, .. } = &intent
            && self.is_recent_nav_tap_with_frame(scene, ctx.scene_subpage, *x, *y, ctx.now_ms, ctx.current_frame)
        {
            intent = wait("await navigation transition");
        }
        if let ActionIntent::Stop { reason } = &intent { self.paused = Some(reason.clone()); }
        FlowDecision { identity: game.identity.clone(), frame_id: ctx.screen.frame_id, intent, stall }
    }

    /// The session did not stop after all, so the next picture must be read again.
    pub(crate) fn retract_stop(&mut self) {
        self.paused = None;
    }

    fn route(&mut self, ctx: &ScenarioContext<'_>, scene: SceneId) -> ActionIntent {
        let input = &ctx.flow_input;
        if let Some(intent) = self.results.decide(ctx) {
            return intent;
        }
        if let Some(intent) = self.results.turn_priority(ctx) {
            return intent;
        }
        if ctx.game.scenario == ScenarioKind::Uaf
            && matches!(
                scene,
                SceneId::UafConsultation | SceneId::UafSportOverview
                    | SceneId::SystemModal | SceneId::RaceResult | SceneId::Outing
            )
            && (matches!(scene, SceneId::UafConsultation | SceneId::UafSportOverview | SceneId::Outing)
                || matches!(ctx.scene_subpage, Some(0xF724..=0xF728)))
        {
            return self.uaf.decide(ctx, ctx.uaf_state);
        }
        match scene {
            SceneId::SystemModal => navigate(input.dismiss_notice, "dismiss notice"),
            SceneId::PrepConfirm if self.prep_deck.leaves_confirmation(&ctx.config.prep, &ctx.prep) =>
                navigate(ctx.prep.cancel_button, "go home to begin the start anew"),
            SceneId::PrepDeck if self.start_sent => wait("await the career page"),
            scene if PrepFlow::handles(scene) => PrepFlow::decide_at(
                scene, &ctx.config.prep, &ctx.prep, ctx.game.turn, ctx.screen.frame_id,
                &mut self.legacy_filter, &mut self.prep_deck,
            ),
            SceneId::AlarmPrompt => career_actions::alarm(ctx),
            SceneId::EventChoice => career_actions::event_choice(ctx),
            SceneId::RaceEntry => career_actions::race_entry(ctx),
            SceneId::RaceResult => career_actions::race_result(ctx),
            SceneId::Inheritance | SceneId::Home | SceneId::TitleStart | SceneId::StartupLogo =>
                navigate(input.continue_button, "continue"),
            SceneId::DailyMenu => navigate(input.continue_button, "leave the races menu"),
            _ => self.uaf.decide(ctx, ctx.uaf_state),
        }
    }
}
