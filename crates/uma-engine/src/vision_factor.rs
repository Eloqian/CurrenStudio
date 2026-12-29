//! The factor page from its first roll to the accepted one: turns the cards, reads their
//! lists, and answers the questions that follow.
use crate::scenarios::crane_and_postrun::RerollOffer;
use crate::scenarios::{ScenarioContext, ScenarioRouter, stop, tap, wait};
use crate::{ObservedControls, StallLevel, StallReport};
use std::collections::BTreeMap;
use uma_brain::{GameCatalog, ScoredRoll};
use uma_core::{ActionIntent, ConsumableKind, InputLease, SceneId, SnapshotIdentity};
use uma_vision::{ObservedFactorScreen, UniversalScreenHit as Modal};

mod coverage;
mod scoring;
mod summary;
use coverage::Coverage;
pub use summary::{FactorChoice, FactorChoiceRoll, RolledFactors};

const ADVANCE: &str = "advance to factor comparison";
/// A question took up to 1.6 s to open here. A tap that got none by then was lost.
pub(crate) const ANSWER_MS: u64 = 3_000;
/// The server settles the choice, up to 3.6 s so far, over a list that looks open again.
const SETTLE_MS: u64 = 10_000;

/// The last tap, until the game has answered it. Rerolls carry the count they were offered with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sent {
    Arrow,
    Continue,
    Offer(Option<u32>),
    Rerolled(Option<u32>),
    Choice,
    Accept,
    Cancel,
}

fn offer(fs: &ObservedFactorScreen) -> Option<RerollOffer> {
    let tap = fs.reroll_tap
        .filter(|_| fs.reroll_remaining != Some(0) && fs.reroll_coins.or(fs.reroll_carrots).is_none())?;
    Some(RerollOffer { tap, remaining: fs.reroll_remaining, tp: fs.reroll_tp.or(fs.reroll_free.then_some(0)) })
}

/// Every roll stays available for the comparison, so a free one needs no look at the card.
/// Rerolls for TP end with a hit, and that has to be read.
fn free_at_once(ctx: &ScenarioContext<'_>, offer: Option<RerollOffer>) -> Option<RerollOffer> {
    let allowed = ctx.config.policy.allow_free_factor_reroll && ctx.config.factor_targets.max_tp_per_reroll.is_none();
    offer.filter(|offer| allowed && offer.tp == Some(0))
}

/// The page behind the last reroll offers nothing but the way on.
fn only_continue(fs: &ObservedFactorScreen) -> Option<(i32, i32)> {
    fs.continue_tap.filter(|_| fs.confirm_tap.is_none() && fs.reroll_tap.is_none())
}

/// The card on screen and how many there are. A single roll has no dots.
fn position(fs: &ObservedFactorScreen) -> Option<(u8, u8)> {
    match (fs.carousel_index, fs.carousel_count) {
        (None, None | Some(1)) => Some((0, 1)),
        (Some(i), Some(c)) if i < c => Some((i, c)),
        _ => None,
    }
}

#[derive(Default)]
pub struct VisionFactorCarouselController {
    owner: Option<SnapshotIdentity>,
    count: u8,
    remaining: Option<u32>,
    observed: BTreeMap<u8, ObservedFactorScreen>,
    coverage: Coverage,
    last_idx: Option<u8>,
    /// Rows that were on screen when the last roll was complete.
    last_view: Vec<(String, u8)>,
    last_sent_frame: Option<u64>,
    sent: Option<(Sent, u64)>,
    /// Since when this page has been read without a tap.
    seen: Option<(SceneId, u64)>,
    /// The final question named other factors than the chosen card, so the cards are read once more.
    doubted: bool,
    choice: Option<FactorChoice>,
    unpublished: bool,
}

/// White factors under the name the game data has for them. Names it lacks stay as read.
fn with_printed_names(fs: &ObservedFactorScreen, catalog: Option<&GameCatalog>) -> ObservedFactorScreen {
    let mut named = fs.clone();
    for row in &mut named.white_factors {
        if let Some(name) = catalog.and_then(|c| c.factor_name(&row.name)) {
            row.name = name.to_owned();
        }
    }
    named
}

impl VisionFactorCarouselController {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    fn awaits(&self, now_ms: u64, patience: u64) -> bool {
        self.sent.is_some_and(|(_, at)| now_ms.saturating_sub(at) < patience)
    }

    /// Whether this page had the time to come to rest and be read.
    fn stood(&mut self, scene: SceneId, now_ms: u64) -> bool {
        self.seen.take_if(|(seen, _)| *seen != scene);
        let (_, since) = *self.seen.get_or_insert((scene, now_ms));
        now_ms.saturating_sub(since) >= ANSWER_MS
    }

    /// The card whose final confirmation was sent.
    fn accepted_index(&self) -> Option<u8> {
        self.last_idx.filter(|_| matches!(self.sent, Some((Sent::Accept, _))))
    }

    /// The career whose accepted factors the game has not answered yet.
    pub(crate) fn accepted_career(&self) -> Option<&SnapshotIdentity> {
        self.owner.as_ref().filter(|_| matches!(self.sent, Some((Sent::Accept, _))))
    }

    /// Every row of the card that was accepted. The page that confirms it shows a part.
    pub(crate) fn accepted_roll(&self) -> Option<&ObservedFactorScreen> {
        self.observed.get(&self.accepted_index()?)
    }

    fn new_set(&mut self, count: u8, remaining: Option<u32>) {
        (self.count, self.remaining, self.last_idx) = (count, remaining, None);
        self.observed.clear();
        self.choice = None;
        self.unpublished = false;
        self.last_view.clear();
        self.coverage = Coverage::default();
    }

    pub(crate) fn drive(
        &mut self,
        router: &mut ScenarioRouter,
        ctx: &ScenarioContext<'_>,
        controls: &ObservedControls,
        catalog: Option<&GameCatalog>,
        now_ms: u64,
    ) -> Option<(ActionIntent, StallReport)> {
        if !(ctx.screen.stable && ctx.game.fresh && ctx.game.input_lease == InputLease::Auto) || ctx.downloading {
            return None;
        }
        let id = &ctx.game.identity;
        if self.owner.as_ref().is_none_or(|old| {
            old.instance_id != id.instance_id || old.run_id != id.run_id || old.source_epoch != id.source_epoch
        }) {
            self.reset();
            self.owner = Some(id.clone());
        }
        let scene = ctx.screen.scene;
        if !matches!(scene, SceneId::FactorResult | SceneId::FactorConfirm) {
            self.seen = None;
            // One passing page does not end a choice the server is still settling.
            let settling = matches!(self.sent, Some((Sent::Accept, _))) && self.awaits(now_ms, SETTLE_MS);
            if scene != SceneId::Unknown && !settling {
                self.reset();
            }
            return None;
        }
        if ctx.awaiting_receipt {
            return None;
        }
        router.observe_progress(ctx, scene);
        let factors = controls.factor_screen.as_ref().map(|fs| with_printed_names(fs, catalog));
        let mut intent = if scene == SceneId::FactorResult {
            self.inspect(router, ctx, &factors?)
        } else {
            self.answer(router, ctx, controls.factor_modal?, factors.as_ref())?
        };
        let stall = router.evaluate_watchdog(now_ms, scene, ctx.downloading);
        if stall.level == StallLevel::Critical {
            intent = stop(&stall.reason);
        }
        Some((intent, stall))
    }

    /// The question before a reroll, and the one that ends the career with a card.
    fn answer(
        &mut self, router: &mut ScenarioRouter, ctx: &ScenarioContext<'_>, question: Modal,
        shown: Option<&ObservedFactorScreen>,
    ) -> Option<ActionIntent> {
        // The dialog closes on the tap, before the server has answered.
        if matches!(self.sent, Some((Sent::Rerolled(_) | Sent::Accept | Sent::Cancel, _))) && self.awaits(ctx.now_ms, ANSWER_MS) {
            return Some(wait("await the answer to the factor question"));
        }
        Some(match question {
            Modal::FactorConfirmReroll { tap: accept, cancel, cost, .. } => {
                let stood = self.stood(ctx.screen.scene, ctx.now_ms);
                router.answer_reroll(ctx, accept, cancel, cost, stood)
            }
            Modal::FactorConfirmAccept { cancel, .. } if !matches!(self.sent, Some((Sent::Choice | Sent::Accept, _))) =>
                // Left open by an earlier session. Compare the rolls again first.
                tap(cancel, "leave unowned factor confirmation"),
            Modal::FactorConfirmAccept { tap: accept, cancel, .. } => {
                let chosen = self.last_idx.and_then(|index| self.observed.get(&index));
                let other = chosen.zip(shown)
                    .is_some_and(|(card, shown)| !shown.unreadable_row && coverage::contradict(card, shown));
                if other && !self.doubted {
                    tap(cancel, "leave the confirmation of another card")
                } else {
                    if other {
                        // Proceed as before, but this question cannot prove which card was kept.
                        self.last_idx = None;
                    }
                    tap(accept, "confirm selected factors")
                }
            }
            _ => return None,
        })
    }

    fn inspect(
        &mut self, router: &mut ScenarioRouter, ctx: &ScenarioContext<'_>, fs: &ObservedFactorScreen,
    ) -> ActionIntent {
        if self.last_sent_frame.is_some_and(|frame| ctx.screen.frame_id <= frame) {
            return wait("await carousel transition");
        }
        let count = fs.carousel_count.unwrap_or(1);
        let next = only_continue(fs);
        // Once its time is over the page is still, or again, the one that was tapped: the tap
        // got lost, or a restart came between.
        let patience = if matches!(self.sent, Some((Sent::Accept, _))) { SETTLE_MS } else { ANSWER_MS };
        match self.sent.filter(|_| self.awaits(ctx.now_ms, patience)).map(|(sent, _)| sent) {
            // The list still shows for a moment. Moving it now would lose the question.
            Some(Sent::Offer(left) | Sent::Rerolled(left))
                if next.is_none() && count == 1 && fs.reroll_remaining.is_none_or(|now| Some(now) == left) =>
                return wait("await factor reroll quote"),
            Some(Sent::Continue | Sent::Choice | Sent::Accept) if next.is_some() => return wait("await factor comparison"),
            // The list goes dark under the question that is fading in. After rerolls the accepted
            // page leads to the comparison of every roll instead, and the choice starts over there.
            Some(Sent::Choice | Sent::Accept) if !(self.count == 1 && count > 1) => return wait("await factor settlement"),
            // The title and dots change before the old list has moved away.
            Some(Sent::Arrow) if self.last_idx == fs.carousel_index || self.last_view == coverage::rows(fs) =>
                return wait("await carousel transition"),
            _ => self.sent = None,
        }
        if let Some(pt) = next {
            return tap(pt, ADVANCE);
        }
        let offer = offer(fs);
        if let Some(free) = free_at_once(ctx, offer).filter(|free| router.takes_reroll(ctx, free)) {
            self.new_set(0, free.remaining);
            return router.review_vision_roll(ctx, Some(free), None, 0, None);
        }
        let stood = self.stood(ctx.screen.scene, ctx.now_ms);
        let Some((index, count)) = position(fs).filter(|&(_, count)| count > 1 || self.count < 2) else {
            // Without its dots the card on screen cannot be told from the others, so it is kept.
            return if stood {
                self.last_idx = None;
                router.review_vision_roll(ctx, None, fs.confirm_tap, 0, None)
            } else {
                wait("await carousel index")
            };
        };
        let remaining = fs.reroll_remaining.or(self.remaining);
        if (self.count, self.remaining) != (count, remaining) {
            self.new_set(count, remaining);
        }
        if !self.observed.contains_key(&index) {
            let card = match self.coverage.read(index, fs, stood) {
                Ok(card) => card,
                Err(action) => return action,
            };
            if card.unreadable_row {
                tracing::warn!(index, read = ?coverage::rows(&card), "a factor row stayed unread");
            }
            self.observed.insert(index, card);
        }
        if self.last_idx.replace(index) != Some(index) {
            router.note_sweep_progress(ctx.now_ms);
        }
        self.last_view = coverage::rows(fs);
        let ranked = scoring::rank(&self.observed, &ctx.config.factor_targets);
        let missing = (0..count)
            .filter(|i| !self.observed.contains_key(i))
            .min_by_key(|&i| i.abs_diff(index));
        if missing.is_none() && !ranked.is_empty() {
            self.note_choice(&ranked);
        }
        // Where no card can be compared, the one on screen is as good as any.
        let goal = missing.or_else(|| u8::try_from(ranked.first()?.lottery_id).ok()).unwrap_or(index);
        if goal != index {
            let arrow = if goal > index { fs.carousel_next_tap } else { fs.carousel_prev_tap };
            match arrow {
                Some(pt) => return tap(pt, match missing {
                    None => "navigate to best factor roll",
                    Some(_) if goal > index => "scan next factor roll",
                    Some(_) => "scan prev factor roll",
                }),
                None if !stood => return wait("await carousel arrow button"),
                // The page cannot be turned, so the card on screen is kept.
                None => {}
            }
        }
        let score = ranked.iter().find(|roll| roll.lottery_id == u32::from(index));
        router.review_vision_roll(ctx, offer, fs.confirm_tap, index.into(), score)
    }

    pub(crate) fn note_dispatched(&mut self, frame_id: u64, now_ms: u64, intent: &ActionIntent) {
        let reason = match intent {
            ActionIntent::Tap { reason, .. } | ActionIntent::Swipe { reason, .. } => reason.as_str(),
            ActionIntent::ConsumableTap { consumable: ConsumableKind::RerollFactor, .. } => "confirm free reroll",
            _ => return,
        };
        let sent = match reason {
            "scan next factor roll" | "scan prev factor roll" | "navigate to best factor roll" => Some(Sent::Arrow),
            coverage::EXPAND | coverage::SCROLL | coverage::REWIND => None,
            ADVANCE => Some(Sent::Continue),
            "review free reroll quote" | "review TP reroll quote" => Some(Sent::Offer(self.remaining)),
            "confirm free reroll" => {
                let left = self.remaining;
                self.new_set(0, None);
                Some(Sent::Rerolled(left))
            }
            "confirm vision factors" => Some(Sent::Choice),
            "confirm selected factors" => Some(Sent::Accept),
            "leave the confirmation of another card" => {
                self.doubted = true;
                self.new_set(0, None);
                Some(Sent::Cancel)
            }
            "leave unowned reroll review" | "leave the reroll question" | "leave unowned factor confirmation" => Some(Sent::Cancel),
            _ => return,
        };
        self.sent = sent.map(|sent| (sent, now_ms));
        self.seen = None;
        self.last_sent_frame = Some(frame_id);
    }
}

#[cfg(test)]
#[path = "vision_factor_tests.rs"]
mod tests;
