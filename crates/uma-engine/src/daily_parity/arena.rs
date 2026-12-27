//! A Team Trials choice carries affirmative, calibrated evidence for its own button.
//! Missing stock, amount or identity can never produce a debit.

use super::{ParfaitObs, should_use_parfait};
use crate::daily_flow::{DailyChoice, DailyFrame, RESEND_MS, Step, tap, wait};
use crate::flow::Point;
use uma_core::{ActionIntent, ConsumableKind, SceneId, RpRecoveryPolicy};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RpQuote {
    pub item: u32,
    pub quantity: u16,
    pub balance: u32,
    pub restored: u16,
}

impl RpQuote {
    fn allowed(self, remaining: u16) -> bool {
        self.item > 0 && (1..=self.balance).contains(&u32::from(self.quantity))
            && (1..=remaining).contains(&self.restored)
    }

    fn key(self, attempt: u32) -> String {
        format!("daily-recovery-{attempt}-drink-{}-{}-rp{}", self.item, self.quantity, self.restored)
    }
}

/// The receipt owner supplies the numeric suffix of an RP or parfait receipt.
/// Legacy recovery keys lack an amount and require separate review.
pub fn arena_receipt_matches(key: &str, value: &str) -> bool {
    if key.starts_with("daily-parfait-") {
        return value == "1";
    }
    let Some((_, units)) = key
        .strip_prefix("daily-recovery-")
        .and_then(|k| k.rsplit_once("-rp"))
    else {
        return false;
    };
    units.parse::<u16>().is_ok_and(|v| v > 0) && units == value
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArenaEvidence {
    /// Leaves the arena lobby for the opponent list.
    Enter,
    /// The lobby while the week is being counted. No match can be started.
    Closed,
    /// Both teams of the chosen match, before anything is spent.
    Versus,
    /// The item dialog with nothing picked. The point starts the match.
    Items,
    Opponent {
        slot: u8,
        gift: Option<bool>,
    },
    /// The associated point starts the match. The optional toggle is reversible.
    Lineup {
        slot: u8,
        boost: Option<bool>,
        stock: Option<u32>,
        selected: bool,
        toggle: Option<Point>,
    },
    Result {
        slot: u8,
    },
    Reward,
    /// The next page of a match that is already under way, or of the week's result.
    Advance(u8),
    /// Skips the film of a race. It proves a match only to a run that has started one.
    Skip,
    OpenRecovery,
    Select {
        quote: RpQuote,
        frame_id: u64,
    },
    Confirm {
        quote: RpQuote,
        frame_id: u64,
    },
}

#[derive(Debug, Clone, Copy, Default)]
enum Phase {
    #[default]
    Opponents,
    Lineup {
        slot: u8,
        gift: bool,
        selecting: bool,
    },
    Playing(u8),
    Confirm(RpQuote, u64),
    Recovering(u16),
}

#[derive(Debug, Clone, Default)]
pub struct ArenaState {
    phase: Phase,
    proposed: Option<Phase>,
    looking_since: Option<u64>,
    advanced: Option<(u8, u64)>,
    skipped: Option<u64>,
    /// Pages turned and matches left behind.
    turned: usize,
    spent: u16,
}

impl ArenaState {
    pub(crate) fn restore_spent(&mut self, spent: u16) {
        self.spent = spent;
    }

    pub(crate) fn turned(&self) -> usize {
        self.turned
    }

    pub fn rp_spent(&self) -> u16 {
        self.spent
    }

    pub(crate) fn pending_result(&self) -> bool {
        matches!(self.phase, Phase::Playing(_) | Phase::Recovering(_))
    }

    pub(crate) fn revoke(&mut self) {
        self.proposed = None;
        self.looking_since = None;
        if !matches!(self.phase, Phase::Recovering(_) | Phase::Playing(_)) {
            self.phase = Phase::Opponents;
        }
    }

    pub(crate) fn dispatched(&mut self) {
        if let Some(phase) = self.proposed.take() {
            self.phase = phase;
            self.looking_since = None;
        }
    }

    pub(crate) fn reconciled(&mut self) {
        if let Phase::Recovering(units) = self.phase {
            self.spent += units;
            self.phase = Phase::Opponents;
        }
    }

    fn propose(&mut self, phase: Phase, intent: ActionIntent) -> Step {
        self.proposed = Some(phase);
        Step::Act(intent)
    }

    /// One tap for each page. A tap the page ignored is sent again.
    fn advance(&mut self, now: u64, page: u8, pt: Point) -> Step {
        match self.advanced {
            Some((seen, at)) if seen == page && now.saturating_sub(at) < RESEND_MS => {
                return Step::Act(wait("await next arena page"));
            }
            Some((seen, _)) if seen == page => {}
            _ => self.turned += 1,
        }
        self.advanced = Some((page, now));
        Step::Act(tap(pt, "advance arena match"))
    }

    pub(crate) fn step(&mut self, ctx: &DailyFrame<'_>) -> Step {
        use ArenaEvidence as A;
        self.proposed = None;
        let evidence = ctx.choices.iter().filter_map(|&(choice, pt)| match choice {
            DailyChoice::Arena(e) => Some((e, pt)),
            DailyChoice::Opponent(slot) => Some((A::Opponent { slot, gift: None }, pt)),
            _ => None,
        });
        if ctx.obs.scene == SceneId::TeamTrials {
            if matches!(self.phase, Phase::Confirm(..)) {
                self.phase = Phase::Opponents;
            }
            for (e, pt) in evidence.clone() {
                match (e, self.phase) {
                    (A::Advance(page), _) => return self.advance(ctx.now_ms, page, pt),
                    (A::Skip, Phase::Playing(_)) => {
                        if self.skipped.is_some_and(|at| ctx.now_ms.saturating_sub(at) < RESEND_MS) {
                            return Step::Act(wait("await skipped arena film"));
                        }
                        self.skipped = Some(ctx.now_ms);
                        return Step::Act(tap(pt, "skip arena film"));
                    }
                    (A::Reward, _) => return Step::Act(tap(pt, "collect arena class reward")),
                    (A::Result { slot }, Phase::Playing(expected)) if slot == expected => {
                        return self.propose(Phase::Opponents, tap(pt, "close arena result"));
                    }
                    _ => {}
                }
            }
        }
        if matches!(self.phase, Phase::Playing(_))
            && evidence.clone().any(|(e, _)| matches!(e, A::Enter | A::Closed | A::Opponent { .. }))
        {
            // Back where opponents are chosen, so the match has been played out.
            self.phase = Phase::Opponents;
            self.advanced = None;
            self.turned += 1;
        }
        if matches!(self.phase, Phase::Playing(_) | Phase::Recovering(_)) {
            return Step::Act(wait("await arena outcome"));
        }
        if evidence.clone().any(|(e, _)| e == A::Closed) {
            return Step::Closed;
        }
        // An interrupted run may have left its own choice on these two pages.
        let (slot, gift) = match self.phase {
            Phase::Lineup { slot, gift, .. } => (slot, gift),
            _ => (ctx.config.team_trials_opponent, false),
        };
        for (e, pt) in evidence.clone() {
            let (next, reason) = match e {
                A::Versus => {
                    let lineup = Phase::Lineup { slot, gift, selecting: false };
                    (lineup, "open arena match")
                }
                A::Items => (Phase::Playing(slot), "start arena match without items"),
                _ => continue,
            };
            return self.propose(next, tap(pt, reason));
        }
        match ctx.obs.rp_remaining {
            // The pages of a chosen match cover the balance.
            None if matches!(self.phase, Phase::Lineup { .. }) => {}
            None => return Step::Act(wait("await arena RP balance")),
            Some(0) => return self.recover(ctx, evidence),
            Some(_) if ctx.obs.scene != SceneId::TeamTrials => {
                return Step::Act(wait("await arena after RP recovery"));
            }
            _ => {}
        }
        if let Phase::Lineup {
            slot,
            gift,
            selecting,
        } = self.phase
        {
            let mut lineups = evidence.filter(|(e, _)| matches!(e, A::Lineup { .. }));
            let Some((
                A::Lineup {
                    slot: observed,
                    boost,
                    stock,
                    selected,
                    toggle,
                },
                (x, y),
            )) = lineups.next()
            else {
                return Step::Act(wait("await arena lineup"));
            };
            if slot != observed || lineups.next().is_some() || selected != selecting {
                return Step::Act(wait("await selected arena lineup"));
            }
            let use_item = should_use_parfait(
                ctx.policy.team_trials_parfait,
                ParfaitObs {
                    boost_chance_active: boost == Some(true),
                    opponent_has_gift: gift,
                    has_parfait_stock: stock.is_some_and(|n| n > 0),
                },
            );
            let next = Phase::Playing(slot);
            return match (use_item, selected, toggle) {
                (true, false, Some(pt)) => self.propose(
                    Phase::Lineup {
                        slot,
                        gift,
                        selecting: true,
                    },
                    tap(pt, "select arena parfait"),
                ),
                (true, true, _) => self.propose(
                    next,
                    ActionIntent::ConsumableTap {
                        x,
                        y,
                        consumable: ConsumableKind::UseScenarioItem,
                        action_key: format!("daily-parfait-{}-{slot}", ctx.attempt),
                        reason: "start arena match with parfait".into(),
                    },
                ),
                (false, false, _) => self.propose(next, tap((x, y), "start arena match")),
                _ => Step::Act(wait("await verified arena item selection")),
            };
        }
        if let Some((_, pt)) = evidence.clone().find(|(e, _)| *e == A::Enter) {
            return Step::Act(tap(pt, "open arena opponents"));
        }
        let mut rows = [None; 3];
        for (e, pt) in evidence {
            if let A::Opponent {
                slot: slot @ 1..=3,
                gift,
            } = e
                && rows[usize::from(slot - 1)]
                    .replace((slot, gift, pt))
                    .is_some()
            {
                return Step::Act(wait("ambiguous arena opponent"));
            }
        }
        let gift = rows
            .iter()
            .flatten()
            .find(|(_, flag, _)| *flag == Some(true));
        if rows.iter().all(Option::is_none) {
            return Step::Act(wait("await arena opponents"));
        }
        let since = self.looking_since.get_or_insert(ctx.now_ms);
        if gift.is_none()
            && !rows.iter().all(|r| matches!(r, Some((_, Some(false), _))))
            && ctx.now_ms.saturating_sub(*since) < 2000
        {
            return Step::Act(wait("check arena gift opponents"));
        }
        let preferred = rows
            .iter()
            .flatten()
            .find(|(n, _, _)| *n == ctx.config.team_trials_opponent);
        match gift.or(preferred) {
            Some(&(slot, flag, pt)) => self.propose(
                Phase::Lineup {
                    slot,
                    gift: flag == Some(true),
                    selecting: false,
                },
                tap(pt, "select arena opponent"),
            ),
            None => Step::Act(wait("await eligible arena opponent")),
        }
    }

    fn recover(
        &mut self,
        ctx: &DailyFrame<'_>,
        mut evidence: impl Iterator<Item = (ArenaEvidence, Point)> + Clone,
    ) -> Step {
        use ArenaEvidence as A;
        let remaining = ctx.config.team_trials_rp_budget.saturating_sub(self.spent);
        let policy = ctx.config.rp_recovery;
        if remaining == 0 || policy == RpRecoveryPolicy::Wait {
            return Step::Exhausted;
        }
        if ctx.obs.scene == SceneId::TeamTrials {
            return evidence.find(|(e, _)| *e == A::OpenRecovery).map_or_else(
                || Step::Act(wait("await RP recovery entry")),
                |(_, pt)| Step::Act(tap(pt, "open RP recovery")),
            );
        }
        if let Some((A::Confirm { quote: q, frame_id }, (x, y))) = evidence
            .clone()
            .find(|(e, _)| matches!(e, A::Confirm { .. }))
        {
            if evidence.count() != 1
                || !matches!(self.phase, Phase::Confirm(owned, sent) if owned == q && frame_id > sent)
                || !q.allowed(remaining)
            {
                return Step::Act(wait("unowned RP confirmation"));
            }
            return self.propose(
                Phase::Recovering(q.restored),
                ActionIntent::ConsumableTap {
                    x,
                    y,
                    consumable: ConsumableKind::UseStaminaItem,
                    action_key: q.key(ctx.attempt),
                    reason: "confirm RP recovery".into(),
                },
            );
        }
        if matches!(self.phase, Phase::Confirm(..)) {
            return Step::Act(wait("await RP confirmation"));
        }
        let offer = evidence
            .filter_map(|(e, pt)| match e {
                A::Select { quote, frame_id } if quote.allowed(remaining) => {
                    Some((quote, frame_id, pt))
                }
                _ => None,
            })
            .next();
        match offer {
            Some((q, frame_id, pt)) => self.propose(
                Phase::Confirm(q, frame_id),
                tap(pt, "select RP recovery method"),
            ),
            None => Step::Act(wait("await permitted RP recovery quote")),
        }
    }
}
