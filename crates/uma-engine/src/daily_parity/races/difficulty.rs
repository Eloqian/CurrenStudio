//! Finding a difficulty in the race list, which shows the hardest race first and has more
//! rows than fit on the screen.
use super::*;
use crate::parity_ops::ScrollGesture;

const LOCKED: &str = "daily difficulty locked";
const MISSING: &str = "daily difficulty missing";

impl RacesState {
    pub(super) fn difficulty(&mut self, ctx: &DailyFrame<'_>, kind: DailyRaceKind) -> Step {
        use RaceEvidence::{Difficulty, List, Locked};
        let wish = ctx.race_plan.difficulty;
        let rows = || {
            ctx.choices.iter().filter_map(|&(choice, at)| match choice {
                DailyChoice::RaceEvidence(Difficulty { kind: race, level }) if race == kind => Some((level, Some(at))),
                DailyChoice::RaceEvidence(Locked { kind: race, level }) if race == kind => Some((level, None)),
                _ => None,
            })
        };
        let open = rows()
            .filter(|(level, _)| wish.is_none_or(|want| want == *level))
            .filter_map(|(level, at)| Some((level, at?)))
            .max_by_key(|(level, _)| *level);
        let levels = || rows().map(|(level, _)| level);
        let edge = ctx.choices.iter().find_map(|(choice, _)| match *choice {
            DailyChoice::RaceEvidence(List { top, bottom }) => Some((top, bottom)),
            _ => None,
        });
        // Without a wish the hardest open race is wanted, so the list is read from its top.
        if let Some((level, at)) = open
            && (wish.is_some() || self.top_locked || edge.is_none_or(|(top, _)| top))
        {
            self.missing_since = None;
            return self.propose(Stage::Difficulty(kind, level), at, "select eligible daily difficulty");
        }
        let (Some(low), Some(high), Some((top, bottom))) = (levels().min(), levels().max(), edge) else {
            return Step::Act(wait("await eligible difficulty for selected race"));
        };
        let (up, reason) = match wish {
            Some(want) if (low..=high).contains(&want) => return self.absent(ctx, LOCKED),
            Some(want) => (want > high, MISSING),
            None => (!top && !self.top_locked, LOCKED),
        };
        if up && top || !up && bottom {
            return self.absent(ctx, reason);
        }
        if wish.is_none() && !up && !self.top_locked {
            // The rows look locked while the list fades in.
            if self.recheck(ctx) {
                return Step::Act(wait("recheck difficulty list"));
            }
            self.top_locked = true;
        }
        self.missing_since = None;
        Step::Act(match ctx.next_page {
            Some(down) if up => {
                let up = ScrollGesture { from: down.to, to: down.from, ..down };
                up.intent("scroll back to daily difficulty")
            }
            Some(down) => down.intent("scroll daily difficulties"),
            None => wait("await readable difficulty list"),
        })
    }

    /// One picture can miss a row, so nothing is given up on the first.
    fn recheck(&mut self, ctx: &DailyFrame<'_>) -> bool {
        ctx.now_ms.saturating_sub(*self.missing_since.get_or_insert(ctx.now_ms)) < UNREADABLE_MS
    }

    fn absent(&mut self, ctx: &DailyFrame<'_>, reason: &'static str) -> Step {
        if self.recheck(ctx) {
            Step::Act(wait("recheck difficulty list"))
        } else {
            Step::Unavailable(reason)
        }
    }
}
