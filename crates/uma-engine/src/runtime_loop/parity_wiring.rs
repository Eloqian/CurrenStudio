//! Runtime decisions for side stories, preparation guards, and post-run alerts.

use uma_core::{
    ActionIntent, AppConfig, SceneId,

};
use uma_vision::{ObservedScrollbar, ScreenSnapshot};

use crate::flow::Point;
use crate::parity_ops::{
    RunSummaryInput, ScrollGesture, SideStoryEntry, SideStoryObs, SideStoryOutcome,
    SideStoryScanner, StoryTerminalState, format_run_summary,
};
use crate::runtime_parity::{
    StandaloneFlow, StandaloneObservation,
    state::RuntimeController,
};
use crate::{
    CommittedSnapshot, FreeGachaScanObs, LegendSortObservation,
};

#[derive(Debug, Clone, Default)]
pub struct OwnedSideStoryObs {
    pub frame_id: u64,
    pub entries: Vec<SideStoryEntry>,
    pub confirm_modal_button: Option<Point>,
    pub scrollbar: ObservedScrollbar,
    pub content_sig: Option<u64>,
    pub scroll_down: Option<ScrollGesture>,
    pub terminal: Option<StoryTerminalState>,
}

impl OwnedSideStoryObs {
    pub fn as_borrowed(&self) -> SideStoryObs<'_> {
        SideStoryObs {
            frame_id: self.frame_id,
            entries: &self.entries,
            confirm_modal_button: self.confirm_modal_button,
            scrollbar: self.scrollbar,
            content_sig: self.content_sig,
            scroll_down: self.scroll_down,
            terminal: self.terminal,
        }
    }
}

/// Optional per-frame observations consumed by the wired parity controllers.
#[derive(Debug, Clone, Default)]
pub struct ParityFrameControls {
    pub account_id: Option<String>,
    /// A page of the game's own automatic career, whatever the settings say.
    pub official_auto: Option<uma_vision::official_auto::OfficialPage>,
    pub legend_sort: Option<LegendSortObservation>,
    pub free_gacha: Option<FreeGachaScanObs>,
    pub presents_claimed: bool,
    pub missions_claimed: bool,
    pub story_navigation: crate::StoryNavigation,
    pub side_story: Option<OwnedSideStoryObs>,
    /// One result frame only. Career HUD carry-forward is ineligible here.
    pub final_five_status: Option<[Option<u16>; 5]>,
    pub run_summary_eval_rank: Option<String>,
    pub run_summary_factors: Option<String>,
    pub run_summary_skills_learned: Option<usize>,
    /// Visible in the item grid after a career race, not the account balance.
    pub race_jewels: Option<u16>,
}

#[path = "return_home.rs"]
mod return_home;
pub(super) use return_home::observe_return;

#[derive(Debug, Default)]
pub(crate) struct RuntimeParityState {
    pub pending_return: Option<return_home::PendingReturn>,
    pub(crate) run_evidence: return_home::RunEvidence,
    pub(crate) archive: crate::career_report::Archive,
    pub side_story: Option<SideStoryScanner>,
    pub last_run_summary: Option<String>,
}

impl RuntimeParityState {
    pub fn clear_standalone(&mut self) {
        self.side_story = None;
    }

    pub fn start_standalone(&mut self, tool: &str) {
        self.side_story = (tool == "story").then(|| SideStoryScanner::new(&Default::default()));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_run_completed(
        &mut self,
        cfg: &AppConfig,
        game: Option<&CommittedSnapshot>,
        alarms_used: Option<u8>,
        extra: &ParityFrameControls,
        succeeded: bool,
        trainee_name: Option<String>,
        final_stats: Option<[u16; 5]>,
    ) -> String {
        let stats = final_stats
            .or_else(|| game.and_then(|g| g.valid_five_status()))
            .map_or([None; 5], |s| s.map(Some));
        let scenario_label = match game.map_or(uma_core::ScenarioKind::Uaf, |g| g.scenario) {
            uma_core::ScenarioKind::Uaf => "U.A.F.".to_owned(),
            other => format!("{other:?}"),
        };
        let summary = format_run_summary(&RunSummaryInput {
            trainee_name: trainee_name.or_else(|| cfg.prep.trainee_id.map(|id| format!("#{id}"))),
            scenario_label,
            stats,
            eval_rank: extra.run_summary_eval_rank.clone(),
            skills_learned: extra.run_summary_skills_learned,
            race_jewels: self.run_evidence.confirmed_jewels(),
            factors_text: extra.run_summary_factors.clone(),
            alarms_used,
            succeeded,
        });
        self.last_run_summary = Some(summary.clone());
        summary
    }
}

fn wait_intent(reason: &str) -> ActionIntent {
    ActionIntent::Wait {
        ms: 0,
        reason: reason.into(),
    }
}

fn stop_intent(reason: impl Into<String>) -> ActionIntent {
    ActionIntent::Stop {
        reason: reason.into(),
    }
}

pub(crate) fn decide_standalone_with_parity(
    tool: &mut StandaloneFlow,
    scene: SceneId,
    obs: &StandaloneObservation,
    advance: Option<Point>,
    parity: &ParityFrameControls,
    state: &mut RuntimeParityState,
    now_ms: u64,
) -> ActionIntent {
    match tool {
        StandaloneFlow::Story(_) if let Some(ss) = parity.side_story.as_ref() => {
            let Some(scanner) = state.side_story.as_mut() else {
                return stop_intent("story scanner is not active");
            };
            return match scanner.step_with_navigation(parity.story_navigation, &ss.as_borrowed()) {
                SideStoryOutcome::Act(intent) => intent,
                SideStoryOutcome::ReachedBottom
                | SideStoryOutcome::Terminal(
                    StoryTerminalState::AllComplete | StoryTerminalState::CategoryComplete,
                ) => stop_intent("story reader stopped"),
                SideStoryOutcome::Terminal(
                    StoryTerminalState::ChapterRead | StoryTerminalState::LockedChapter,
                ) => wait_intent("await next side story chapter"),
                SideStoryOutcome::ConfirmTimeout => stop_intent("side story confirm modal timeout"),
            };
        }
        _ => {}
    }
    tool.decide(scene, obs, advance, parity.account_id.as_deref(), now_ms)
}


#[cfg(test)]
#[path = "parity_wiring_tests.rs"]
mod tests;
