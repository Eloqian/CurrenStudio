//! Read-only observations. A follow session never confirms a purchase or completes
//! a batch on behalf of the player.
use super::*;
use crate::{ObservedControls, vision_factor::VisionFactorCarouselController as Factors, vision_skill_shop::SkillModal};
use uma_vision::{ObservedFactorScreen, UniversalScreenHit};

#[derive(Debug)]
struct Quote {
    after: u32,
    spent: u32,
    ids: Vec<u32>,
}

impl Quote {
    /// Consecutive receipts can replace the empty list between purchases.
    /// The final balance must still settle the whole chain.
    fn following(mut self, earlier: Option<Self>) -> Option<Self> {
        if let Some(mut paid) = earlier {
            if self.after.checked_add(self.spent) != Some(paid.after) { return None; }
            self.spent = self.spent.checked_add(paid.spent)?;
            paid.ids.append(&mut self.ids);
            self.ids = paid.ids;
        }
        Some(self)
    }

    fn read(modal: &SkillModal, catalog: Option<&uma_brain::GameCatalog>) -> Option<Self> {
        let ((before, after), names) = match modal {
            SkillModal::Checkout { before, after, labels } => ((*before, *after), labels.as_slice()),
            SkillModal::Review(review) => (review.balance?, review.titles.as_slice()),
        };
        let spent = before.checked_sub(after).filter(|&pt| pt > 0)?;
        let mut ids = Vec::new();
        if let Some(db) = catalog {
            for name in names {
                if let [skill] = db.exact_skill_peers(name).as_slice()
                    && !ids.contains(&skill.id)
                {
                    ids.push(skill.id);
                }
            }
        }
        Some(Self { after, spent, ids })
    }
}

#[derive(Default, Debug)]
pub(crate) struct Passive {
    shop: ShopVisit,
    card: Option<ObservedFactorScreen>,
    pub(super) accepted: Option<FactorChoice>,
    saw_results: bool,
    kept: bool,
    stats: Option<[u16; 5]>,
}

#[derive(Default, Debug)]
struct ShopVisit {
    turn: Option<u16>,
    empty: Option<u32>,
    staged: Option<u32>,
    quote: Option<Quote>,
    acquired: Option<Quote>,
}

impl Passive {
    pub(crate) fn leave_shop(&mut self) {
        self.shop = ShopVisit::default();
    }
}

impl ShopVisit {
    fn observe(&mut self, c: &ObservedControls, db: Option<&uma_brain::GameCatalog>) -> Option<Quote> {
        if let Some(modal) = &c.skill_modal {
            if let Some(mut next) = Quote::read(modal, db) {
                if let Some(old) = &self.quote && (next.after, next.spent) == (old.after, old.spent) {
                    for &id in &old.ids {
                        if !next.ids.contains(&id) { next.ids.push(id); }
                    }
                }
                self.quote = Some(next);
            }
        } else if c.skill_acquired_close.is_some() {
            if c.continue_button.is_some() || c.dismiss_notice.is_some() { return None; }
            let staged = self.staged.take();
            let purchase = self.quote.take().or_else(|| {
                self.turn?;
                let before = self.acquired.as_ref().map(|q| q.after).or(self.empty)?;
                let after = staged?;
                (before > after).then(|| Quote { after, spent: before - after, ids: Vec::new() })
            })?;
            self.acquired = purchase.following(self.acquired.take());
        } else if let Some(shop) = &c.skill_shop {
            if c.skill_cart_empty {
                let balance = shop.skill_pt?;
                let before = self.empty.replace(balance);
                self.staged = None;
                let paid = self.acquired.take();
                let settled = match self.quote.take() {
                    Some(q) if q.after == balance => q.following(paid),
                    _ => paid,
                };
                return settled.filter(|q| {
                    balance == q.after && before.is_none_or(|pt| pt.checked_sub(balance) == Some(q.spent))
                });
            }
            if shop.confirm_tap.is_some() {
                self.quote = None;
                self.staged = shop.skill_pt;
            }
        }
        None
    }
}

impl RuntimeController {
    pub(crate) fn follow_result(
        &mut self, identity: &SnapshotIdentity, scene: SceneId, c: &ObservedControls, cfg: &uma_core::AppConfig,
        kept: bool, stats: Option<[u16; 5]>,
    ) {
        let tracker = &mut self.vision_tracker;
        if !tracker.owns_run(&identity.run_id) { return; }
        let watch = &mut tracker.passive;
        let db = self.catalog.as_deref();
        if scene == SceneId::SkillPurchase {
            let turn = tracker.bundle.as_ref().map(|b| b.turn);
            if watch.shop.turn != turn {
                watch.shop = ShopVisit { turn, ..Default::default() };
            }
            if let Some(q) = watch.shop.observe(c, db) {
                // The receipt states one total. Never split it into invented prices.
                tracker.log.manual_spent = tracker.log.manual_spent.saturating_add(q.spent);
                tracker.log.skills.extend(q.ids.into_iter().map(|id| LearnedSkill { id, cost: None }));
            }
        } else {
            watch.leave_shop();
        }
        match scene {
            SceneId::FactorResult if !watch.kept => {
                watch.saw_results = true;
                if let Some(shown) = &c.factor_screen
                    && !Factors::follow_view(&mut watch.card, shown, db)
                {
                    watch.accepted = None;
                }
            }
            SceneId::FactorConfirm if !watch.kept => {
                watch.saw_results = true;
                if matches!(c.factor_modal, Some(UniversalScreenHit::FactorConfirmAccept { .. })) {
                    watch.accepted = watch.card.as_ref().zip(c.factor_screen.as_ref()).and_then(|(card, confirm)| {
                        Factors::follow_card(card, confirm, &cfg.factor_targets)
                    });
                } else {
                    watch.card = None;
                    watch.accepted = None;
                }
            }
            SceneId::SystemModal if kept && watch.saw_results => {
                watch.kept = true;
                watch.stats = stats.or(watch.stats);
            }
            SceneId::Home if watch.kept => {
                let kept = std::mem::take(watch);
                let id = tracker.uma_id.and_then(|id| u32::try_from(id).ok());
                tracker.note_run_completed();
                self.finish_report(identity, None, id, kept.stats, kept.accepted);
            }
            _ => {}
        }
    }
}
