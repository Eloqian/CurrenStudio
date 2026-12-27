//! Bind each physical confirmation row to a quoted purchase or its bundled prerequisite.
use super::{ActionIntent, GameCatalog, VisionSkillShopController, wait_act};
use crate::vision_skill_shop::navigation::SWIPE_DURATION_MS;
use std::collections::BTreeSet;
use uma_vision::skill_scan::SkillReview;

fn stop(reason: &str) -> ActionIntent {
    ActionIntent::Stop { reason: reason.into() }
}

/// What the confirmation may list. Every skill in the cart must be there. A gold
/// skill can bring its white prerequisite along.
pub(super) struct CartItems {
    required: BTreeSet<u32>,
    allowed: BTreeSet<u32>,
}

impl CartItems {
    /// A title that names no skill is unread. Only a title that names a skill
    /// outside the cart is an objection.
    pub(super) fn find(&self, cat: &GameCatalog, title: &str) -> Result<Option<u32>, ActionIntent> {
        let own = cat.find_skill_by_ocr(title, true).map(|s| s.id).filter(|id| self.allowed.contains(id));
        if own.is_none() && !cat.exact_skill_peers(title).is_empty() {
            return Err(stop("skill review contains an unapproved item"));
        }
        Ok(own)
    }
}

impl VisionSkillShopController {
    pub(super) fn cart_items(&self, cat: &GameCatalog) -> Result<CartItems, ActionIntent> {
        let mut required: BTreeSet<_> = self.staged.keys().copied().collect();
        let mut allowed = required.clone();
        for (&id, &price) in &self.staged {
            let Some(white) = cat.bundled_white_skill(id) else {
                continue;
            };
            let banned = self
                .cached_vision_plan
                .as_ref()
                .is_some_and(|cache| cache.prefs.banned_skill_ids.contains(&white.id));
            if !banned {
                allowed.insert(white.id);
            }
            let gold = cat.skill_by_id(id).expect("catalog gold with prerequisite");
            let row = |id: u32| {
                let mut rows = self
                    .scanned
                    .iter()
                    .map(|r| &r.offer)
                    .filter(|o| o.buyable_now && cat.find_skill_by_ocr(&o.name_ocr, true).is_some_and(|s| s.id == id));
                let first = rows.next()?;
                rows.next().is_none().then_some(first)
            };
            let Some(upper) = row(id) else { continue };
            let Some(lower) = row(white.id) else { continue };
            let base = gold.cost as u32;
            let standalone = match upper.hint_discount_pct {
                Some(pct) => uma_brain::discounted_cost(base, pct).map_err(|_| stop("invalid gold discount"))?,
                None => base,
            };
            if upper.cost == Some(price)
                && lower.cost.and_then(|v| v.checked_add(standalone)) == Some(price)
                && (banned || !required.insert(white.id))
            {
                return Err(stop("skill checkout prerequisite is banned or duplicated"));
            }
        }
        Ok(CartItems { required, allowed })
    }

    pub(super) fn review_page(
        &mut self,
        page: &SkillReview,
        ids: &[Option<u32>],
        cart: &CartItems,
        balance: (u32, u32),
    ) -> Result<(), ActionIntent> {
        if page.balance.is_some_and(|actual| actual != balance) {
            return Err(stop("skill checkout balance conflicts with staged prices"));
        }
        let known: Vec<u32> = ids.iter().copied().flatten().collect();
        if ids.is_empty() || known.iter().collect::<BTreeSet<_>>().len() != known.len() {
            return Err(stop("skill review repeats an item or lists none"));
        }
        let (x, y1, y2) = page.swipe;
        let swipe = |y1, y2, reason: &str| ActionIntent::Swipe {
            x1: x,
            y1,
            x2: x,
            y2,
            duration_ms: SWIPE_DURATION_MS,
            reason: reason.into(),
        };
        let started = self.review_unread || !self.reviewed_ids.is_empty();
        if !started && !page.top {
            return Err(if self.unanswered() {
                swipe(y2, y1, "restore skill checkout overlap")
            } else {
                wait_act("await first skill checkout page")
            });
        }
        if let Some(from) = self.review_overshoot
            && page.thumb.is_none_or(|v| v >= from)
        {
            return Err(wait_act("await checkout backtrack"));
        }
        let fresh: Vec<u32> = known.iter().copied().filter(|id| !self.reviewed_ids.contains(id)).collect();
        // Going back once is enough. A page that still shares no readable title
        // is counted below, where a missing item is noticed.
        if !self.reviewed_ids.is_empty() && fresh.len() == known.len() && self.review_overshoot.is_none() {
            if let Some((before, now)) = self.review_thumb.zip(page.thumb)
                && now > before
            {
                self.review_overshoot = Some(now);
                return Err(swipe(y2, (y1 + y2) / 2, "restore skill checkout overlap"));
            }
            return Err(stop("unverified checkout page order"));
        }
        if fresh.is_empty() && !page.bottom && started
            && self.review_overshoot.is_none() && !self.unanswered()
        {
            return Err(wait_act("await next skill checkout page"));
        }
        self.reviewed_ids.extend(fresh);
        self.review_unread |= known.len() < ids.len();
        self.review_overshoot = None;
        self.review_thumb = page.thumb;
        if !page.bottom {
            return Err(swipe(y1, y2, "review next skill checkout page"));
        }
        // Each item was debited on its own while it went into the cart, so an
        // unread title explains a missing one. Without any, a card was skipped.
        if !self.review_unread && cart.required.iter().any(|id| !self.reviewed_ids.contains(id)) {
            return Err(stop("skill checkout is missing an approved item"));
        }
        Ok(())
    }
}
