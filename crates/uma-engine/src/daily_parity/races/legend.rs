//! Choosing the challenger and the runner of a legend race.
use super::*;
use crate::daily_flow::RESEND_MS;
use crate::parity_ops::ScrollGesture;

impl RacesState {
    /// One tap for each page. A tap the page ignored is sent again.
    fn turn(&mut self, now: u64, page: u8, p: Point) -> Step {
        match self.stage {
            Stage::Racing(seen, at) if seen == page && now.saturating_sub(at) < RESEND_MS => {
                return Step::Act(wait("await next race page"));
            }
            Stage::Racing(seen, _) if seen == page => {}
            _ => self.settled += 1,
        }
        self.stage = Stage::Racing(page, now);
        Step::Act(tap(p, "advance legend race"))
    }

    /// Pages of a challenger belong to whoever opened it. None of them names the
    /// slot, so one opened by somebody else is closed again.
    pub(super) fn opened_challenger(&mut self, ctx: &DailyFrame<'_>) -> Option<Step> {
        use RaceEvidence::{Cancel, LegendAdvance, LegendCard, LegendDetail, LegendLineup};
        if let Some((page, p)) = ctx.choices.iter().find_map(|(c, p)| match *c {
            DailyChoice::RaceEvidence(LegendAdvance(page)) => Some((page, *p)),
            _ => None,
        }) {
            return Some(self.turn(ctx.now_ms, page, p));
        }
        let (p, reason) = [
            (LegendCard, "open legend race"),
            (LegendDetail, "open legend runner list"),
            (LegendLineup, "confirm remembered legend runner"),
        ]
        .into_iter()
        .find_map(|(cue, reason)| Some((evidence(ctx, cue)?, reason)))?;
        let slot = ctx.config.legend_race_slot;
        Some(match (self.stage, evidence(ctx, Cancel)) {
            (Stage::Challenger(opened), _) if opened == slot => self.propose(self.stage, p, reason),
            (_, Some(back)) => self.propose(Stage::Start, back, "leave unselected challenger"),
            _ => Step::Act(wait("await legend race controls")),
        })
    }

    /// The list opens where it was last left, so the slot may lie either way.
    fn grid(&mut self, ctx: &DailyFrame<'_>, slot: u8) -> Option<Step> {
        let (first, last, at_bottom) = ctx.choices.iter().find_map(|(c, _)| match *c {
            DailyChoice::RaceEvidence(RaceEvidence::Grid { first, last, at_bottom }) => {
                Some((first, last, at_bottom))
            }
            _ => None,
        })?;
        if let Some(p) = point(ctx, DailyChoice::Legend { slot, limited: false }) {
            return Some(self.propose(Stage::Challenger(slot), p, "select legend challenger"));
        }
        if slot == 0 || slot > last && at_bottom {
            return Some(Step::Unavailable("legend_challenger_missing"));
        }
        Some(Step::Act(match ctx.next_page {
            Some(down) if slot > last => down.intent("scroll legend challengers"),
            Some(down) if slot < first => {
                let up = ScrollGesture { from: down.to, to: down.from, ..down };
                up.intent("scroll back to legend challenger")
            }
            _ => wait("await readable legend challenger"),
        }))
    }

    pub(super) fn challenger(&mut self, ctx: &DailyFrame<'_>) -> Step {
        let limited = ctx.config.limited_legend_race;
        let slot = ctx.config.legend_race_slot;
        if let Some(step) = self.grid(ctx, slot) {
            return step;
        }
        let mut pages = ctx.choices.iter().filter_map(|(choice, _)| match *choice {
            DailyChoice::RaceEvidence(RaceEvidence::Challengers {
                page,
                limited: event,
                last,
            }) if event == limited => Some((page, last)),
            _ => None,
        });
        let Some((page, last)) = pages.next().filter(|_| pages.next().is_none()) else {
            return Step::Act(wait("await legend challenger list"));
        };
        if matches!(self.stage, Stage::Scrolled(previous) if previous == page) {
            return Step::Act(wait("await legend challenger page change"));
        }
        if (1..=98).contains(&slot)
            && let Some(p) = point(ctx, DailyChoice::Legend { slot, limited })
        {
            self.sort
                .arm_for_opponent_entry(ctx.policy.legend_runner_sort);
            return self.propose(
                Stage::Runners {
                    slot,
                    limited,
                    filtering: false,
                },
                p,
                "select legend challenger",
            );
        }
        if last {
            return Step::Unavailable("legend_challenger_missing");
        }
        if let Some(scroll) = ctx.next_page {
            self.proposed = Some(Stage::Scrolled(page));
            return Step::Act(scroll.intent("scroll legend challengers"));
        }
        Step::Act(wait("await verified legend scroll"))
    }

    pub(super) fn runners(&mut self, ctx: &DailyFrame<'_>, slot: u8, limited: bool, filtering: bool) -> Step {
        use RaceEvidence::*;
        if evidence(
            ctx,
            Runners {
                slot,
                limited,
                eligible_only: true,
            },
        )
        .is_none()
        {
            if !filtering
                && evidence(
                    ctx,
                    Runners {
                        slot,
                        limited,
                        eligible_only: false,
                    },
                )
                .is_some()
                && let Some(p) = evidence(ctx, FilterEligible)
            {
                return self.propose(
                    Stage::Runners {
                        slot,
                        limited,
                        filtering: true,
                    },
                    p,
                    "filter eligible legend runners",
                );
            }
            return Step::Act(wait("await verified legend eligibility filter"));
        }
        if evidence(ctx, EmptyRoster).is_some() {
            return Step::Unavailable("no_eligible_legend_runner");
        }
        if self.sort.phase() != LegendSortPhase::Done {
            let Some(obs) = ctx.parity.legend_sort else {
                return Step::Act(wait("await legend runner sort controls"));
            };
            match self.sort.step_at(ctx.now_ms, &obs) {
                LegendSortDecision::Act(a) => return Step::Act(a),
                LegendSortDecision::Failed(reason) => return Step::Pause(reason),
                LegendSortDecision::ReadyToPickRunner => {}
            }
        }
        let runner = ctx.choices.iter().find_map(|(choice, p)| match *choice {
            DailyChoice::RaceEvidence(Runner(id)) => Some((id, *p)),
            _ => None,
        });
        let Some((runner, target)) = runner else {
            return Step::Act(wait("await eligible legend runner"));
        };
        let entry = TicketRace::Legend {
            slot,
            limited,
            runner,
        };
        self.propose(
            Stage::Selected(entry),
            target,
            "select eligible legend runner",
        )
    }
}
