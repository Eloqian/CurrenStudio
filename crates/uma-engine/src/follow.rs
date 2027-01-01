//! Read-only advice for the career the player is controlling.
mod advice;
mod board;
mod pages;
mod played;
mod training;

pub use advice::{FollowAdvice, FollowKind, FollowOption, FollowReason, FollowStep, FollowSwap};
pub use board::{FollowPartner, FollowTile};

use crate::runtime_parity::state::RuntimeController;
use crate::{CommittedSnapshot, DecisionAdvice, ObservedControls};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uma_core::{AppConfig, Frame, SceneId, ViewportMapper};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowPhase {
    #[default]
    Waiting,
    Collecting,
    /// Everything has been read and the search works on it.
    Searching,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowMissing {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    pub blocking: bool,
}

impl FollowMissing {
    pub(super) fn new(code: &str, slot: Option<usize>, blocking: bool) -> Self {
        Self {
            code: code.to_owned(),
            slot,
            blocking,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowEventOption {
    /// The text on screen.
    pub label: String,
    /// Its place among the answers of the event in the game data, which names the effects.
    pub answer: Option<usize>,
}

/// The event on screen. The player chooses, so nothing is advised.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowEvent {
    /// None for an event without game data.
    pub id: Option<u32>,
    pub name: String,
    pub options: Vec<FollowEventOption>,
}

/// Finish `rank` or better `count` times in races of `grade` or higher, up to turn `deadline`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowGoal {
    pub grade: uma_core::RaceGrade,
    pub rank: u8,
    pub count: u8,
    /// None while a turn that can have counted was not seen.
    pub done: Option<u8>,
    pub deadline: u16,
}

/// A goal that few days are left for. Whether to race for it is the player's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalDue {
    FirstWin,
    Fans,
    Places,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowStatus {
    pub phase: FollowPhase,
    /// The turn all of this belongs to.
    pub turn: Option<u16>,
    pub advice: Option<FollowAdvice>,
    /// Conditional advice only. In order: never trained with Ryoka, trained together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encounter_choices: Option<[FollowAdvice; 2]>,
    pub next: Option<FollowStep>,
    pub missing: Vec<FollowMissing>,
    pub event: Option<FollowEvent>,
    /// The goal that counts finishes, while it runs.
    pub goal: Option<FollowGoal>,
    pub goal_due: Option<GoalDue>,
    /// She has a bad condition and the infirmary takes her. Whether to go is the player's decision.
    pub infirmary: bool,
    /// The trainings in stat order, while the turn is still to be played.
    pub board: Option<[FollowTile; 5]>,
}

pub(crate) struct FollowPicture {
    pub frame: Frame,
    pub mapper: ViewportMapper,
    pub hint: Option<(SceneId, Option<u16>)>,
    pub generation: u64,
    pub scene: SceneId,
    pub tag: Option<u16>,
    pub controls: Arc<ObservedControls>,
}

impl FollowPicture {
    pub(crate) fn matches(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        hint: Option<(SceneId, Option<u16>)>,
        generation: u64,
    ) -> bool {
        self.generation == generation
            && self.hint == hint
            && self.mapper == *mapper
            && self.frame.width == frame.width
            && self.frame.height == frame.height
            && self.frame.format == frame.format
            && self.frame.bytes == frame.bytes
    }
}

#[derive(Default)]
pub(crate) struct FollowSession {
    pub(crate) picture: Option<FollowPicture>,
    /// The picture before this one, settled or not.
    pub(crate) previous: Option<Frame>,
    /// The training on screen and when it was selected.
    pub(crate) selected_since: Option<(usize, u64)>,
    /// When the page of the last reading was last on screen.
    pub(crate) seen_ms: Option<u64>,
    training: training::FollowTraining,
    played: played::Played,
}

pub(crate) struct FollowReading {
    pub status: FollowStatus,
    pub advice: Option<DecisionAdvice>,
    pub missing_fields: Vec<String>,
    pub missing_cards: Vec<uma_brain::uaf_input::MissingCard>,
}

/// Races are left to the player, as on the UmaAi board, also those a goal would need. Only the days
/// on which the game itself allows nothing but a race or the tournament are named. Whom the
/// automatic career would train is not read here: the player may have picked anybody.
fn without_plans(cfg: &AppConfig) -> AppConfig {
    let mut cfg = cfg.clone();
    cfg.prep.trainee_id = None;
    let races = &mut cfg.races;
    races.target_races_by_turn.clear();
    (races.enable_optional_g1, races.enable_fan_farming, races.smart_optional_race) = (false, false, false);
    races.follow_reservations = false;
    cfg
}

impl FollowSession {
    #[cfg(test)]
    pub(crate) fn played_training(&self) -> Option<u8> {
        self.played.training()
    }

    pub(crate) fn note_selected(&mut self, slot: usize) {
        self.played.note_selected(slot);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn observe(
        &mut self,
        rt: &mut RuntimeController,
        game: &CommittedSnapshot,
        scene: SceneId,
        controls: &ObservedControls,
        cfg: &AppConfig,
        solver: Option<&Arc<uma_brain::UafSolver>>,
    ) -> FollowReading {
        let cfg = &without_plans(cfg);
        let turn = pages::read_turn(rt, game, scene, controls, cfg);
        let (mut status, advice) = self.training.observe(rt, game, scene, controls, cfg, solver, turn.owner);
        if advice.is_some() {
            self.training.record_forecast(&mut rt.vision_tracker);
        }
        if let Some(read) = self.training.friend.take() {
            let history = &mut rt.vision_tracker.uaf.history;
            history.keep_friend_stage(&read);
            // An unconfirmed first training cannot be resolved by opening an
            // outing when she is not on the list. Keep the solver requirement.
            if history.friend_stage.is_none() && history.friend_outings_used == Some(0)
                && (history.friend_unlisted || history.friend_badge == Some(false))
                && let Some(missing) = status.missing.iter_mut().find(|m| m.code == "friend_stage")
            {
                missing.code = "friend_encounter".into();
            }
        }
        status.board = self.training.portraits.board(rt, game, scene, self.picture.as_ref());
        status.goal = rt.vision_race.place_goal(game).map(|open| FollowGoal {
            grade: open.goal.grade, rank: open.goal.rank, count: open.goal.count,
            done: open.done(), deadline: open.goal.deadline,
        });
        status.goal_due = self.training.goal_due(scene, turn.goal_due);
        status.infirmary = turn.infirmary;
        pages::observe(game, scene, controls, cfg, rt, &mut status, self.training.race_day(), self.training.outing());
        if status.next.is_none() {
            status.next = advice::next_step(scene, controls, &status, self.training.views.0, &rt.vision_tracker);
        }
        FollowReading {
            status,
            advice,
            missing_fields: self.training.raw.clone(),
            missing_cards: self.training.missing_cards.clone(),
        }
    }
}

#[cfg(test)]
mod deck_tests;
#[cfg(test)]
mod goal_tests;

/// Merge passive board observations before assigning the committed input revision.
pub(crate) fn collect_training(
    rt: &mut RuntimeController,
    scene: SceneId,
    controls: &ObservedControls,
) {
    let refs = crate::PartnerReferences {
        cards: rt.card_db.as_ref(),
        portraits: rt.partner_index.as_deref(),
        deck_seen: rt.vision_tracker.uaf.deck_seen,
    };
    rt.vision_tracker.rename_partners(refs);
    let Some(follow) = rt.follow.as_mut() else { return };
    follow
        .training
        .collect(&mut rt.vision_tracker, scene, controls, refs);
    follow.played.begin_turn(&mut rt.vision_tracker);
    follow.played.note(&mut rt.vision_tracker, scene, controls);
}

/// The first page of a new turn also shows what the last one was used for.
pub(crate) fn end_turn(rt: &mut RuntimeController, controls: &ObservedControls) {
    if let Some(follow) = rt.follow.as_mut() {
        follow.played.end_turn(&mut rt.vision_tracker, controls);
    }
}
