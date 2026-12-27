//! Ticket-only daily and legend race entries. The result must identify the
//! dispatched entry and independently account for the ticket difference.
mod difficulty;
mod legend;
mod sort;
pub use sort::*;

use std::cmp::Ordering;
use uma_core::{DailyRaceKind, SceneId};

use crate::daily_flow::{DailyChoice, DailyFrame, Step, tap, wait};
use crate::flow::Point;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailyRacePlan {
    /// None selects the highest observed eligible difficulty.
    pub difficulty: Option<u8>,
    /// Maximum number of tickets in one entry. One disables quick entry.
    pub batch: u32,
}

impl Default for DailyRacePlan {
    fn default() -> Self {
        Self {
            difficulty: None,
            batch: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketRace {
    Daily {
        kind: DailyRaceKind,
        difficulty: u8,
        quantity: u32,
    },
    Legend {
        slot: u8,
        limited: bool,
        runner: u64,
    },
}

impl TicketRace {
    fn quantity(self) -> u32 {
        match self {
            Self::Daily { quantity, .. } => quantity,
            Self::Legend { .. } => 1,
        }
    }
}

/// Only enabled controls with verified ownership are actionable. An omitted
/// control (e.g. disabled quick entry) never falls through to a generic tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaceEvidence {
    Difficulty {
        kind: DailyRaceKind,
        level: u8,
    },
    /// A race of the list that this account has not opened yet.
    Locked {
        kind: DailyRaceKind,
        level: u8,
    },
    /// Whether the list of difficulties rests at one of its ends.
    List {
        top: bool,
        bottom: bool,
    },
    /// Opens the runner list of the described race. No ticket is spent here.
    Detail {
        kind: DailyRaceKind,
        level: u8,
    },
    Cancel,
    /// The runner remembered by the game for this race.
    Lineup {
        kind: DailyRaceKind,
        level: u8,
    },
    /// Spends the displayed quantity of the held tickets in one go.
    QuickEntry {
        quantity: u32,
        held: u32,
    },
    Fewer,
    More,
    /// The switch that lets one entry spend several tickets, as displayed.
    MultiEntry(bool),
    ChooseQuantity(TicketRace),
    TicketEntry(TicketRace),
    Reward(TicketRace),
    LegendClosed {
        limited: bool,
    },
    LegendDone {
        slot: u8,
        limited: bool,
    },
    Challengers {
        page: u64,
        limited: bool,
        last: bool,
    },
    /// The hardest race of the opened challenger.
    LegendCard,
    /// The dialog of that race. Its button opens the runner list.
    LegendDetail,
    /// The runner remembered by the game for that race.
    LegendLineup,
    /// The next page of a race that is already entered.
    LegendAdvance(u8),
    /// The visible slots of a list that numbers its own challengers.
    Grid {
        first: u8,
        last: u8,
        at_bottom: bool,
    },
    Runners {
        slot: u8,
        limited: bool,
        eligible_only: bool,
    },
    FilterEligible,
    EmptyRoster,
    /// In displayed order, restricted to verified eligible participants.
    Runner(u64),
}

const UNREADABLE_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, Default)]
enum Stage {
    #[default]
    Start,
    TypeSelected(DailyRaceKind),
    Difficulty(DailyRaceKind, u8),
    /// A changed quantity, waiting for the display to leave its old value.
    Quantity(DailyRaceKind, u8, u32),
    Scrolled(u64),
    /// The challenger opened from the list.
    Challenger(u8),
    /// A page of the entered race and when it was turned.
    Racing(u8, u64),
    Runners {
        slot: u8,
        limited: bool,
        filtering: bool,
    },
    Selected(TicketRace),
    AwaitReward {
        entry: TicketRace,
        remaining: u32,
    },
}

#[derive(Debug, Clone, Default)]
pub struct RacesState {
    stage: Stage,
    proposed: Option<Stage>,
    unread_since: Option<u64>,
    /// Since when the whole list has not shown the wanted difficulty.
    missing_since: Option<u64>,
    /// The top of the list was seen without an open race.
    top_locked: bool,
    /// Finished entries and turned race pages.
    settled: usize,
    sort: LegendRunnerSortController,
}

fn point(ctx: &DailyFrame<'_>, choice: DailyChoice) -> Option<Point> {
    let mut matches = ctx.choices.iter().filter(|(c, _)| *c == choice);
    let (_, target) = matches.next()?;
    matches.next().is_none().then_some(*target)
}

fn evidence(ctx: &DailyFrame<'_>, cue: RaceEvidence) -> Option<Point> {
    point(ctx, DailyChoice::RaceEvidence(cue))
}

impl RacesState {
    pub fn pending_result(&self) -> bool {
        matches!(self.stage, Stage::AwaitReward { .. } | Stage::Racing(..))
    }

    pub(crate) fn revoke(&mut self) {
        if !self.pending_result() {
            self.stage = Stage::Start;
        }
        self.proposed = None;
        self.unread_since = None;
        self.missing_since = None;
        self.sort = Default::default();
    }

    pub(crate) fn settled(&self) -> usize {
        self.settled
    }

    pub(crate) fn dispatched(&mut self) {
        if let Some(stage) = self.proposed.take() {
            self.stage = stage;
        } else {
            self.sort.note_dispatched();
        }
    }

    fn propose(&mut self, stage: Stage, target: Point, reason: &str) -> Step {
        self.proposed = Some(stage);
        Step::Act(tap(target, reason))
    }

    pub(crate) fn step(&mut self, ctx: &DailyFrame<'_>) -> Step {
        self.proposed = None;
        let step = self.decide(ctx);
        if matches!(
            step,
            Step::Complete | Step::Exhausted | Step::Defer(_) | Step::Unavailable(_)
        ) {
            *self = Self::default();
        }
        step
    }

    fn decide(&mut self, ctx: &DailyFrame<'_>) -> Step {
        use RaceEvidence::*;
        if let Stage::AwaitReward { entry, remaining } = self.stage {
            let spent = ctx.obs.tickets_remaining == Some(remaining);
            match entry {
                // The race list shows its counter again once the results are closed.
                TicketRace::Daily { .. } if spent && remaining > 0 => {
                    self.settled += 1;
                    self.stage = Stage::Start;
                }
                TicketRace::Daily { .. } if spent => return Step::Complete,
                TicketRace::Legend { .. } if spent && evidence(ctx, Reward(entry)).is_some() => {
                    return Step::Complete;
                }
                _ => return Step::Act(wait("await race results and ticket delta")),
            }
        }
        if ctx.obs.paid_retry_required {
            return Step::Unavailable("paid_daily_race_entry");
        }
        let legend = ctx.obs.scene == SceneId::LegendRace;
        if legend {
            let limited = ctx.config.limited_legend_race;
            if evidence(ctx, LegendClosed { limited }).is_some() {
                return Step::Defer("legend_event_closed");
            }
            if evidence(
                ctx,
                LegendDone {
                    slot: ctx.config.legend_race_slot,
                    limited,
                },
            )
            .is_some()
            {
                return Step::Complete;
            }
        }
        if legend && let Some(step) = self.opened_challenger(ctx) {
            return step;
        }
        if let Some(step) = self.detail(ctx).or_else(|| self.quick_entry(ctx)) {
            return step;
        }
        if let Stage::Difficulty(kind, level) = self.stage
            && let Some(p) = evidence(ctx, Lineup { kind, level })
        {
            return self.propose(self.stage, p, "confirm remembered daily runner");
        }
        if matches!(self.stage, Stage::Start)
            && ctx.choices.iter().any(|(c, _)| matches!(c, DailyChoice::RaceEvidence(Lineup { .. })))
            && let Some(home) = ctx.obs.home_button
        {
            // Someone else's selection. Pick the race again from the menu.
            return Step::Navigate(home, "leave unselected daily race");
        }
        let tickets = match ctx.obs.tickets_remaining {
            // The counter fades in with its page.
            None if ctx.now_ms.saturating_sub(*self.unread_since.get_or_insert(ctx.now_ms))
                < UNREADABLE_MS =>
            {
                return Step::Act(wait("await race ticket counter"));
            }
            None => return Step::Defer("unreadable_race_tickets"),
            Some(0) if self.settled > 0 => return Step::Complete,
            Some(0) => return Step::Exhausted,
            Some(n) => n,
        };
        self.unread_since = None;
        match self.stage {
            Stage::TypeSelected(kind) => self.difficulty(ctx, kind),
            Stage::Difficulty(kind, difficulty) => {
                let quantity = ctx.race_plan.batch.min(tickets);
                if quantity == 0 {
                    return Step::Unavailable("invalid_ticket_quantity");
                }
                let entry = TicketRace::Daily {
                    kind,
                    difficulty,
                    quantity,
                };
                if let Some(p) = evidence(ctx, ChooseQuantity(entry)) {
                    return self.propose(Stage::Selected(entry), p, "select daily ticket quantity");
                }
                self.enter(ctx, entry, tickets)
            }
            Stage::Selected(entry) => self.enter(ctx, entry, tickets),
            Stage::Runners {
                slot,
                limited,
                filtering,
            } => self.runners(ctx, slot, limited, filtering),
            Stage::Start | Stage::Scrolled(_) | Stage::Challenger(_) | Stage::Racing(..) if legend => self.challenger(ctx),
            Stage::Start => {
                let kind = ctx.config.daily_race_kind;
                match point(ctx, DailyChoice::Race(kind)) {
                    Some(p) => self.propose(Stage::TypeSelected(kind), p, "select daily race"),
                    // Also reached by a suite that starts on the grade list.
                    None => self.difficulty(ctx, kind),
                }
            }
            _ => Step::Act(wait("await matching race page")),
        }
    }

    fn quick_entry(&mut self, ctx: &DailyFrame<'_>) -> Option<Step> {
        use RaceEvidence::{Cancel, Fewer, More, QuickEntry};
        let (quantity, held) = ctx.choices.iter().find_map(|(c, _)| match *c {
            DailyChoice::RaceEvidence(QuickEntry { quantity, held }) => Some((quantity, held)),
            _ => None,
        })?;
        // This dialog does not name its race. Only the runner list before it does.
        let (kind, difficulty) = match self.stage {
            Stage::Difficulty(kind, level) => (kind, level),
            Stage::Quantity(_, _, from) if from == quantity => {
                return Some(Step::Act(wait("await changed ticket quantity")));
            }
            Stage::Quantity(kind, level, _) => (kind, level),
            _ => {
                return Some(match evidence(ctx, Cancel) {
                    Some(p) => self.propose(Stage::Start, p, "close unselected daily entry"),
                    None => Step::Act(wait("await daily entry controls")),
                });
            }
        };
        let want = ctx.race_plan.batch.min(held);
        if want == 0 {
            return Some(Step::Exhausted);
        }
        let (cue, next, reason) = match quantity.cmp(&want) {
            Ordering::Greater => (Fewer, Stage::Quantity(kind, difficulty, quantity), "use fewer tickets"),
            Ordering::Less => (More, Stage::Quantity(kind, difficulty, quantity), "use more tickets"),
            Ordering::Equal => (
                QuickEntry { quantity, held },
                Stage::AwaitReward {
                    entry: TicketRace::Daily { kind, difficulty, quantity },
                    remaining: held - quantity,
                },
                "enter daily race with tickets",
            ),
        };
        Some(match evidence(ctx, cue) {
            Some(p) => self.propose(next, p, reason),
            None => Step::Act(wait("await daily entry controls")),
        })
    }

    /// The race dialog names its own race, so it can be judged from any stage.
    fn detail(&mut self, ctx: &DailyFrame<'_>) -> Option<Step> {
        use RaceEvidence::{Cancel, Detail};
        let (kind, level) = ctx.choices.iter().find_map(|(c, _)| match *c {
            DailyChoice::RaceEvidence(Detail { kind, level }) => Some((kind, level)),
            _ => None,
        })?;
        let chosen = matches!(self.stage, Stage::Difficulty(k, l) if (k, l) == (kind, level));
        let configured = kind == ctx.config.daily_race_kind && ctx.race_plan.difficulty == Some(level);
        Some(if chosen || configured {
            match evidence(ctx, Detail { kind, level }) {
                Some(p) => self.propose(Stage::Difficulty(kind, level), p, "open daily runner list"),
                None => Step::Act(wait("await unambiguous race dialog")),
            }
        } else {
            match evidence(ctx, Cancel) {
                Some(p) => self.propose(Stage::Start, p, "close unselected daily race"),
                None => Step::Act(wait("await race dialog controls")),
            }
        })
    }

    fn enter(&mut self, ctx: &DailyFrame<'_>, entry: TicketRace, tickets: u32) -> Step {
        let Some(remaining) = tickets.checked_sub(entry.quantity()) else {
            return Step::Defer("race_ticket_quantity_changed");
        };
        let Some(target) = evidence(ctx, RaceEvidence::TicketEntry(entry)) else {
            return Step::Act(wait("await verified ticket entry"));
        };
        self.propose(
            Stage::AwaitReward { entry, remaining },
            target,
            "enter verified ticket race",
        )
    }
}
