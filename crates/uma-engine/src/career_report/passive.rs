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
    quote: Option<Quote>,
    card: Option<ObservedFactorScreen>,
    pub(super) accepted: Option<FactorChoice>,
    saw_results: bool,
    kept: bool,
    stats: Option<[u16; 5]>,
}

impl Passive {
    fn skill(&mut self, log: &mut CareerLog, c: &ObservedControls, db: Option<&uma_brain::GameCatalog>) {
        if let Some(modal) = &c.skill_modal {
            if let Some(mut next) = Quote::read(modal, db) {
                if let Some(old) = &self.quote && (next.after, next.spent) == (old.after, old.spent) {
                    for &id in &old.ids {
                        if !next.ids.contains(&id) { next.ids.push(id); }
                    }
                }
                self.quote = Some(next);
            }
        } else if c.skill_cart_empty && let Some(balance) = c.skill_shop.as_ref().and_then(|s| s.skill_pt)
            && let Some(q) = self.quote.take() && balance == q.after
        {
            // The receipt states one total. Never split it into invented prices.
            log.manual_spent = log.manual_spent.saturating_add(q.spent);
            log.skills.extend(q.ids.into_iter().map(|id| LearnedSkill { id, cost: None }));
        }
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
            watch.skill(&mut tracker.log, c, db);
        } else {
            watch.quote = None;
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
