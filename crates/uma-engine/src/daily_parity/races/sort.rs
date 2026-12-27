use std::time::Instant;

use uma_core::{ActionIntent, DEFAULT_LEGEND_SORT_MAX_RETRIES, LegendRunnerSort};

use crate::daily_flow::{tap, wait};
use crate::flow::Point;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    Ascending,
    Descending,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegendSortPhase {
    #[default]
    Idle,
    OpeningModal {
        retries: u8,
    },
    SelectingEvaluation,
    ConfirmingModal,
    VerifyingDescending,
    Done,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LegendSortObservation {
    pub frame_id: u64,
    pub on_runner_select: bool,
    pub sort_button: Option<Point>,
    pub modal_open: bool,
    pub modal_confirm_button: Option<Point>,
    pub evaluation_option: Option<Point>,
    pub evaluation_selected: bool,
    pub current_order: SortOrder,
    pub order_toggle_button: Option<Point>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegendSortDecision {
    ReadyToPickRunner,
    Act(ActionIntent),
    Failed(&'static str),
}

/// A bounded sort session per challenger. An unchanged order after a toggle is
/// transitional until the deadline. A second toggle would undo the first.
#[derive(Debug, Clone)]
pub struct LegendRunnerSortController {
    phase: LegendSortPhase,
    max_retries: u8,
    attempts: u8,
    proposed_frame: Option<u64>,
    sent_frame: Option<u64>,
    started_ms: Option<u64>,
    clock: Instant,
}

impl Default for LegendRunnerSortController {
    fn default() -> Self {
        Self::new(DEFAULT_LEGEND_SORT_MAX_RETRIES)
    }
}

impl LegendRunnerSortController {
    pub fn new(max_retries: u8) -> Self {
        Self {
            phase: LegendSortPhase::Idle,
            max_retries: max_retries.max(1),
            attempts: 0,
            proposed_frame: None,
            sent_frame: None,
            started_ms: None,
            clock: Instant::now(),
        }
    }

    pub const fn phase(&self) -> LegendSortPhase {
        self.phase
    }

    pub fn arm_for_opponent_entry(&mut self, sort: LegendRunnerSort) {
        *self = Self::new(self.max_retries);
        self.phase = match sort {
            LegendRunnerSort::KeepCurrent => LegendSortPhase::Done,
            LegendRunnerSort::EvaluationDesc => LegendSortPhase::OpeningModal { retries: 0 },
        };
    }

    pub fn note_dispatched(&mut self) {
        if let Some(frame) = self.proposed_frame.take() {
            self.sent_frame = Some(frame);
            self.attempts += 1;
            if let LegendSortPhase::OpeningModal { retries } = &mut self.phase {
                *retries = self.attempts;
            }
        }
    }

    pub fn step(&mut self, obs: &LegendSortObservation) -> LegendSortDecision {
        self.step_at(self.clock.elapsed().as_millis() as u64, obs)
    }

    pub fn step_at(&mut self, now_ms: u64, obs: &LegendSortObservation) -> LegendSortDecision {
        use LegendSortDecision::{Act, Failed, ReadyToPickRunner};
        use LegendSortPhase::*;

        const SORT_DEADLINE_MS: u64 = 10_000;
        self.proposed_frame = None;
        if now_ms.saturating_sub(*self.started_ms.get_or_insert(now_ms)) >= SORT_DEADLINE_MS {
            return Failed("legend runner sort timeout");
        }
        if !obs.on_runner_select || self.sent_frame.is_some_and(|f| obs.frame_id <= f) {
            return Act(wait("await legend runner list"));
        }
        if matches!(self.phase, OpeningModal { .. }) && obs.modal_open {
            self.phase = SelectingEvaluation;
            self.attempts = 0;
        }
        if self.phase == SelectingEvaluation && obs.modal_open && obs.evaluation_selected {
            self.phase = ConfirmingModal;
            self.attempts = 0;
        }
        if self.phase == ConfirmingModal
            && !obs.modal_open
            && (self.attempts > 0 || obs.evaluation_selected)
        {
            self.phase = VerifyingDescending;
            self.attempts = 0;
        }
        let (point, reason) = match self.phase {
            Idle => return Act(wait("await legend runner sort policy")),
            Done => return ReadyToPickRunner,
            OpeningModal { .. } => (obs.sort_button, "open legend runner sort modal"),
            SelectingEvaluation if obs.modal_open => {
                (obs.evaluation_option, "select evaluation sort option")
            }
            ConfirmingModal if obs.modal_open && obs.evaluation_selected => {
                (obs.modal_confirm_button, "confirm legend runner sort modal")
            }
            VerifyingDescending if !obs.modal_open => match obs.current_order {
                SortOrder::Descending => {
                    self.phase = Done;
                    return ReadyToPickRunner;
                }
                SortOrder::Ascending if self.attempts == 0 => (
                    obs.order_toggle_button,
                    "flip legend runner sort to descending",
                ),
                _ => return Act(wait("await descending legend order")),
            },
            _ => return Act(wait("await legend sort readback")),
        };
        if self.attempts >= self.max_retries {
            return Failed("legend runner sort modal timeout");
        }
        let Some(point) = point else {
            return Act(wait("await legend sort control"));
        };
        self.proposed_frame = Some(obs.frame_id);
        Act(tap(point, reason))
    }
}
