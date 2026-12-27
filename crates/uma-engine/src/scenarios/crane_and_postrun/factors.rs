//! Whether another roll is asked for, and what it may take.
use super::{RunKey, RunResults, run_key};
use crate::flow::Point;
use crate::scenarios::{ScenarioContext, ScenarioRouter, spend, tap, wait};
use uma_brain::ScoredRoll;
use uma_core::{ActionIntent, ConsumableKind};
use uma_vision::RerollCost;

/// The button for another roll. Offers for jewels or coins never get this far.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RerollOffer {
    pub tap: Point,
    pub remaining: Option<u32>,
    /// None while the page shows no legible price. The question then decides.
    pub tp: Option<u32>,
}

/// The question that was opened last, and the card that was on the page.
pub(super) struct Asked {
    run: RunKey,
    card: u32,
    offer: RerollOffer,
}

impl ScenarioRouter {
    /// Another roll if the offer may be taken, otherwise the card on screen.
    pub(crate) fn review_vision_roll(
        &mut self, ctx: &ScenarioContext<'_>, offer: Option<RerollOffer>, confirm: Option<Point>,
        card: u32, score: Option<&ScoredRoll>,
    ) -> ActionIntent {
        self.results.review(ctx, offer, confirm, card, score)
    }

    pub(crate) fn takes_reroll(&self, ctx: &ScenarioContext<'_>, offer: &RerollOffer) -> bool {
        self.results.takes(ctx, offer.remaining, offer.tp)
    }

    /// `stood`: the question has been on screen long enough to be read.
    pub(crate) fn answer_reroll(
        &mut self, ctx: &ScenarioContext<'_>, accept: Point, cancel: Point, cost: RerollCost, stood: bool,
    ) -> ActionIntent {
        self.results.answer(ctx, accept, cancel, cost, stood)
    }
}

impl RunResults {
    fn takes(&self, ctx: &ScenarioContext<'_>, remaining: Option<u32>, tp: Option<u32>) -> bool {
        let run = run_key(&ctx.game.identity);
        let free = ctx.config.policy.allow_free_factor_reroll;
        // A paid roll is proven by the count that goes down.
        let limit = ctx.config.factor_targets.max_tp_per_reroll
            .filter(|_| remaining.is_some() && self.hit_run.as_ref() != Some(&run));
        self.rerolls_over.as_ref() != Some(&run) && match tp {
            Some(0) => free,
            Some(tp) => limit.is_some_and(|limit| tp <= limit),
            None => free || limit.is_some(),
        }
    }

    fn review(
        &mut self, ctx: &ScenarioContext<'_>, offer: Option<RerollOffer>, confirm: Option<Point>,
        card: u32, score: Option<&ScoredRoll>,
    ) -> ActionIntent {
        let run = run_key(&ctx.game.identity);
        let cfg = &ctx.config.factor_targets;
        let target = score.is_some_and(|s| s.target_three_star);
        // The page of a reroll shows the newest roll alone, but the game keeps all of them.
        if target || (!cfg.groups.is_empty() && score.is_some_and(|s| s.qualified)) {
            self.hit_run = Some(run.clone());
        }
        if let Some(offer) = offer.filter(|o| self.takes(ctx, o.remaining, o.tp)) {
            self.asked = Some(Asked { run, card, offer });
            return tap(offer.tap, if offer.tp > Some(0) { "review TP reroll quote" } else { "review free reroll quote" });
        }
        let Some(confirm) = confirm else { return wait("await factor page") };
        self.target_run = (cfg.stop_on_target_3star && target).then_some(run);
        tap(confirm, "confirm vision factors")
    }

    fn answer(
        &mut self, ctx: &ScenarioContext<'_>, accept: Point, cancel: Point, cost: RerollCost, stood: bool,
    ) -> ActionIntent {
        let run = run_key(&ctx.game.identity);
        let Some(Asked { card, offer, .. }) = self.asked.as_ref().filter(|asked| asked.run == run) else {
            // Left open by an earlier session, with a price nobody has read.
            return tap(cancel, "leave unowned reroll review");
        };
        let tp = match cost {
            RerollCost::Tp(tp) => Some(tp),
            RerollCost::Unread => offer.tp,
            RerollCost::NotTp => None,
        };
        match (tp, offer.remaining) {
            (None, _) if cost == RerollCost::Unread && !stood => wait("await the price of the reroll"),
            (Some(0), _) if self.takes(ctx, offer.remaining, tp) => tap(accept, "confirm free reroll"),
            (Some(tp), Some(left)) if self.takes(ctx, Some(left), Some(tp)) =>
                spend(accept, ConsumableKind::RerollFactor, format!("tp-reroll-{card}-{left}-{tp}")),
            _ => {
                self.rerolls_over = Some(run);
                tap(cancel, "leave the reroll question")
            }
        }
    }
}
