mod reading;
mod revisit;
mod scan;
pub(super) use reading::ScannedCardRecord;
pub(super) use revisit::{Look, fits_one_page};

use std::collections::{BTreeMap, BTreeSet};

use uma_brain::{GameCatalog, PurchaseStep, ScannedSkillOffer};
use uma_core::{
    ActionIntent, ConsumableKind, Frame, SceneId, SkillPrefConfig, SnapshotIdentity,
};
use uma_vision::ObservedSkillShop;

use crate::CommittedSnapshot;

pub(super) const MAX_SCAN_SWIPES: u8 = 120;
pub(super) const MAX_REWIND_DRAGS: u8 = 32;
pub(super) const MAX_RESCAN_ROUNDS: u8 = 6;
pub(super) const MAX_START_OVERS: u8 = 2;
pub(super) const REREAD: &str = "read skill row again";
pub(super) const ASK_PHASE: &str = "leave skill shop to see whether the career is over";
pub(super) const TO_TARGET: &str = "scroll skill shop to target";

pub(super) struct ScanAnchor {
    pub frame: Frame,
    pub thumb: Option<f32>,
    pub returning_from: Option<f32>,
    /// How far the script pulled the list.
    pub travel_px: Option<i32>,
}

pub(super) enum ScanMotion {
    Ready { moved: bool },
    Backtrack,
    Restored,
    Settling,
}

#[derive(Clone, Debug)]
pub(super) struct LocatedSkill {
    pub frame: u64,
    pub id: u32,
    pub point: (i32, i32),
}

#[derive(Clone, Debug)]
pub(super) enum ShopPhase {
    InspectingAptitudes { awaiting_close: bool },
    RewindingToTop { swipes: u8 },
    Scanning,
    /// Single rows, after the whole list was read once.
    Rereading,
    Staging,
    /// A drag can bring back a quote whose original touch may still be answered.
    Locating { prior: Option<LocatedSkill>, retry: Option<PurchaseStep> },
    AwaitingStage(PurchaseStep),
    AwaitingModal,
    AwaitingDebit,
    Exit(ShopExitOutcome),
}

impl ShopPhase {
    pub(super) fn outstanding(&self) -> Option<&PurchaseStep> {
        match self {
            Self::AwaitingStage(step) | Self::Locating { retry: Some(step), .. } => Some(step),
            _ => None,
        }
    }
}

impl Default for ShopPhase {
    fn default() -> Self {
        Self::RewindingToTop { swipes: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShopExitOutcome {
    Completed,
    PermittedEmpty,
    InsufficientEvidence,
    InvalidConfig,
}

pub(super) enum PlanOutcome {
    StagedTargets,
    Rescan,
    Exit(ShopExitOutcome),
}

type ShopSession = (String, String, uma_core::SourceEpoch, u16);

fn session(id: &SnapshotIdentity, turn: u16) -> ShopSession {
    (id.instance_id.clone(), id.run_id.clone(), id.source_epoch, turn)
}

#[derive(Default)]
pub(crate) struct VisionSkillShopController {
    pub(super) session_key: Option<ShopSession>,
    pub(super) visit_seq: u64,
    pub(super) visit_active: bool,
    pub(super) visit_phase: super::SkillVisitPhase,
    pub(super) phase: ShopPhase,
    pub(super) last_sent_frame: Option<u64>,
    /// Capture times of the picture being decided on and of the last touch.
    pub(super) seen_ms: u64,
    pub(super) sent_ms: u64,
    /// How long every picture has shown the checkout page of a sent payment.
    pub(super) unpaid: Option<crate::runtime_parity::receipts::Watched>,
    pub(super) payment_repeated: bool,
    pub(super) start_overs: u8,
    /// Skills whose touch twice led to a cart nobody could prove. The rest is bought without them.
    pub(super) unprovable: std::collections::BTreeSet<u32>,
    /// The last way to spend the points of a finished career: one skill per payment.
    pub(super) one_by_one: bool,
    /// Rows of planned skills that did not get into the cart. They are read again after the payment.
    pub(super) left_out: Vec<f64>,
    pub(super) scanned: Vec<ScannedCardRecord>,
    pub(super) scan_offset_px: i32,
    /// Offset of the last page.
    pub(super) list_end_px: i32,
    /// Finger travel and expected list movement of a drag to a known row.
    pub(super) jump: Option<(i32, i32)>,
    pub(super) looks: Vec<Look>,
    pub(super) looked_again: bool,
    /// The rows of the planned skills.
    pub(super) targets: BTreeMap<u32, Look>,
    pub(super) incomplete_inventory: bool,
    pub(super) learned: Option<Vec<u32>>,
    pub(super) scan_swipes: u8,
    pub(super) pending_scroll: Option<ScanAnchor>,
    pub(super) target_quotes: BTreeMap<u32, u32>,
    pub(super) pending_tap: Option<PurchaseStep>,
    pub(super) stage_y: i32,
    pub(super) stage_repeated: bool,
    pub(super) staged: BTreeMap<u32, u32>,
    pub(super) reviewed_ids: Vec<u32>,
    pub(super) review_thumb: Option<f32>,
    pub(super) review_overshoot: Option<f32>,
    pub(super) review_unread: bool,
    pub(super) batch_opening_sp: Option<u32>,
    pub(super) spent_this_visit: u32,
    pub(super) rescan_rounds: u8,
    pub(super) missing_quotes: Vec<String>,
    pub(super) cached_vision_plan: Option<super::vision_plan::VisionPlanCache>,
    pub(super) last_plan_summary: Option<crate::SkillPlanSummary>,
    pub(super) plan_dirty: bool,
}

use super::navigation::{ListView, wait_act};

/// An event only opens from the lobby. Seen straight after the shop it is a
/// dialog of the shop that is still opening.
pub(crate) fn is_non_shop_career_scene(scene: SceneId) -> bool {
    use SceneId as S;
    matches!(
        scene,
        S::CultivationLobby | S::Training | S::Home | S::FactorResult | S::FactorConfirm
            | S::Inheritance | S::Outing | S::RaceEntry | S::RaceResult
            | S::CraneGame | S::PrepScenario
            | S::UafSportOverview | S::UafConsultation
            | S::SkillEvolution | S::TitleStart | S::PrepTrainee | S::PrepLegacy | S::PrepDeck | S::PrepConfirm
    )
}

pub(super) fn remaining_usable_sp(
    shop_sp: u32,
    prefs: &SkillPrefConfig,
    turn: Option<u16>,
) -> u32 {
    if shop_sp == 0 || shop_sp < prefs.min_pt_to_buy {
        return 0;
    }
    if let Some(t) = turn
        && let Some(stage) = prefs.staged_budgets.iter().find(|s| (s.min_turn..=s.max_turn).contains(&t))
    {
        let cap = stage.max_spend_pt.unwrap_or(u32::MAX);
        shop_sp.saturating_sub(stage.reserve_pt).min(cap)
    } else {
        shop_sp
    }
}

impl VisionSkillShopController {
    pub(super) fn budget_for_round(&self, prefs: &SkillPrefConfig, turn: Option<u16>) -> SkillPrefConfig {
        let mut out = prefs.clone();
        // The entry threshold was met by the approved multi-step plan.
        // Rescans must still respect the remaining stage cap and reserve.
        if self.spent_this_visit > 0 && self.visit_phase == super::SkillVisitPhase::PostCareer {
            out.min_pt_to_buy = 0;
        }
        if let Some(t) = turn
            && let Some(stage) = out.staged_budgets.iter_mut().find(|s| (s.min_turn..=s.max_turn).contains(&t))
        {
            stage.max_spend_pt = stage.max_spend_pt.map(|cap| cap.saturating_sub(self.spent_this_visit));
        }
        out
    }

    /// A handoff revokes the cart. A dispatched payment still owns its exact debit
    /// evidence and the visit's already-spent budget is never replenished here.
    pub(crate) fn clear_uncommitted(&mut self) {
        self.visit_phase = super::SkillVisitPhase::Unknown;
        self.drop_cart();
    }

    /// The list is gone. Starting the game and crossing Home are not new visits:
    /// keep the spent points until the next list on this turn, or a new session.
    pub(crate) fn restart_scan(&mut self) {
        if self.visit_active && !matches!(self.phase, ShopPhase::AwaitingDebit) {
            self.clear_uncommitted();
            self.visit_active = false;
        }
    }

    /// The same within a visit, which keeps its phase.
    pub(super) fn drop_cart(&mut self) {
        self.cached_vision_plan = None;
        if !matches!(self.phase, ShopPhase::AwaitingDebit) {
            *self = Self {
                session_key: self.session_key.take(),
                visit_seq: self.visit_seq,
                visit_active: self.visit_active,
                visit_phase: self.visit_phase,
                spent_this_visit: self.spent_this_visit,
                rescan_rounds: self.rescan_rounds,
                // A person taking over after a stop gets fresh attempts.
                start_overs: if matches!(self.phase, ShopPhase::Exit(_)) { 0 } else { self.start_overs },
                one_by_one: self.one_by_one && !matches!(self.phase, ShopPhase::Exit(_)),
                unprovable: std::mem::take(&mut self.unprovable),
                learned: self.learned.take(),
                ..Default::default()
            };
        }
    }

    pub(crate) fn restore_post_career(&mut self, run: &str) {
        if self.session_key.as_ref().is_some_and(|key| key.1 == run) {
            self.visit_phase = super::SkillVisitPhase::PostCareer;
        }
    }

    pub(super) fn record_purchase(&mut self, catalog: Option<&GameCatalog>) {
        self.spent_this_visit += self.staged.values().sum::<u32>();
        self.learned = catalog.and_then(|cat| self.learned_after_purchase(cat));
    }

    pub(crate) fn review_purchase(&mut self, key: &str, completed: bool, catalog: Option<&GameCatalog>) {
        if matches!(self.phase, ShopPhase::AwaitingDebit)
            && let Some((_, run, _, turn)) = &self.session_key
            && let Some(opening) = self.batch_opening_sp
            && key == self.purchase_key(run, *turn, opening)
        {
            if completed {
                self.record_purchase(catalog);
            }
            // The shared handoff discards the reviewed cart and starts a fresh scan.
            self.phase = ShopPhase::default();
        }
    }

    pub(crate) fn completed_learned(&self, id: &SnapshotIdentity) -> Option<&[u32]> {
        let (instance, run, epoch, _) = self.session_key.as_ref()?;
        if instance == &id.instance_id && run == &id.run_id && *epoch == id.source_epoch {
            self.learned.as_deref()
        } else {
            None
        }
    }

    /// Apply just the purchased steps to a complete scan. The planner allows
    /// one state per positive group, while ungrouped skills remain independent.
    pub(super) fn learned_after_purchase(&self, cat: &GameCatalog) -> Option<Vec<u32>> {
        let prior = self.learned.as_ref()?;
        let mut replaced = BTreeSet::new();
        let mut learned = Vec::with_capacity(prior.len() + self.staged.len());
        for &id in self.staged.keys() {
            let skill = cat.skill_by_id(id)?;
            if skill.group_id > 0 {
                replaced.insert(skill.group_id);
            }
            // Paying to cure a debuff does not grant a skill.
            if skill.rate >= 0 && skill.grade >= 0 {
                learned.push(id);
            }
        }
        for &id in prior {
            if !self.staged.contains_key(&id) && !replaced.contains(&cat.skill_by_id(id)?.group_id) {
                learned.push(id);
            }
        }
        Some(learned)
    }

    #[cfg(test)]
    pub(crate) fn sync_scene(&mut self, scene: SceneId, id: &SnapshotIdentity, turn: u16) {
        self.sync_visit(scene, id, turn, super::SkillVisitPhase::Unknown);
    }

    pub(super) fn sync_visit(
        &mut self, scene: SceneId, id: &SnapshotIdentity, turn: u16, evidence: super::SkillVisitPhase,
    ) {
        use super::SkillVisitPhase::{PostCareer, Unknown};
        let key = session(id, turn);
        // Reacquiring a hub after a handoff must not refill the visit budget
        // or issue a second status peek. A prior exit cannot finish a new hub.
        let final_hub = evidence == PostCareer && (self.visit_phase == super::SkillVisitPhase::MidCareer
            || (self.visit_phase == Unknown && matches!(self.phase, ShopPhase::Exit(_))));
        if self.session_key.as_ref() != Some(&key)
            || (self.visit_active && (is_non_shop_career_scene(scene) || final_hub))
        {
            let learned = if self.completed_learned(id).is_some() { self.learned.take() } else { None };
            *self = Self { session_key: Some(key), visit_seq: self.visit_seq, learned, ..Default::default() };
        }
        if evidence != Unknown {
            self.visit_phase = evidence;
        }
        if scene == SceneId::SkillPurchase && !self.visit_active {
            self.visit_active = true;
            self.visit_seq += 1;
        }
    }

    pub(crate) fn note_dispatched(
        &mut self,
        frame_id: u64,
        game: &CommittedSnapshot,
        intent: &ActionIntent,
    ) {
        let key = session(&game.identity, game.turn);
        if self.session_key.as_ref() != Some(&key) {
            return;
        }
        let ours = match intent {
            ActionIntent::Swipe { reason, .. } if reason == TO_TARGET => {
                self.phase = ShopPhase::Locating { prior: None, retry: self.phase.outstanding().cloned() };
                true
            }
            ActionIntent::Swipe { reason, .. } => {
                reason == "scan skill shop page"
                    || reason == "scan from restored overlap"
                    || reason == "restore skill shop page overlap"
                    || reason == "review next skill checkout page"
                    || reason == "restore skill checkout overlap"
                    || reason == REREAD
                    || reason == "scroll skill shop to top"
            }
            ActionIntent::Tap { y, reason, .. } if reason.starts_with("stage skill:") => {
                if let Some(step) = self.pending_tap.take() {
                    self.stage_y = *y;
                    self.stage_repeated = self.phase.outstanding().is_some();
                    if !self.stage_repeated && let Some(look) = self.targets.get_mut(&step.skill_id) {
                        look.tries = 0;
                    }
                    self.phase = ShopPhase::AwaitingStage(step);
                }
                true
            }
            ActionIntent::Tap { reason, .. } if reason == "confirm vision skill purchase" => {
                self.phase = ShopPhase::AwaitingModal;
                true
            }
            ActionIntent::Tap { reason, .. } => {
                reason == "cancel unowned skill confirm modal"
                    || reason == "close acquired skills modal"
                    || reason == "finish vision skill shop"
                    || reason == ASK_PHASE
                    || reason == "open trainee status for aptitudes"
                    || reason == "close trainee status modal"
            }
            ActionIntent::ConsumableTap { consumable: ConsumableKind::PurchaseSkill, action_key, .. }
                if action_key.starts_with("vision-skill-buy-") =>
            {
                self.phase = ShopPhase::AwaitingDebit;
                true
            }
            _ => false,
        };
        if ours {
            self.last_sent_frame = Some(frame_id);
            self.sent_ms = self.seen_ms;
        }
    }

    pub(super) fn set_plan_summary(&mut self, summary: crate::SkillPlanSummary) {
        self.last_plan_summary = Some(summary);
        self.plan_dirty = true;
    }

    pub(crate) fn take_latest_plan_summary(&mut self) -> Option<crate::SkillPlanSummary> {
        self.last_plan_summary.take()
    }

    pub(crate) fn take_plan_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.plan_dirty, false)
    }

    pub(super) fn target_id_for_card(
        &self,
        card: &uma_vision::SkillShopCard,
        catalog: Option<&GameCatalog>,
    ) -> Option<u32> {
        if !super::visit::card_title_trusted(card, catalog) {
            return None;
        }
        let id = catalog?.find_skill_by_ocr(&card.name_ocr, true)?.id;
        (self.target_quotes.contains_key(&id) && !self.staged.contains_key(&id)).then_some(id)
    }

    pub(super) fn start_rescan(&mut self, shop: &ObservedSkillShop, height: u32) -> ActionIntent {
        self.reset_scan();
        match ListView::new(shop, height) {
            Some(view) if !shop.scrollbar.at_top => {
                self.phase = ShopPhase::RewindingToTop { swipes: 1 };
                view.to_top().intent
            }
            _ => {
                self.phase = ShopPhase::default();
                wait_act("rescan skill shop from top")
            }
        }
    }

    pub(super) fn reset_scan(&mut self) {
        self.scanned.clear();
        self.scan_offset_px = 0;
        self.list_end_px = 0;
        self.incomplete_inventory = false;
        self.pending_scroll = None;
        self.scan_swipes = 0;
        self.looked_again = false;
        self.looks.clear();
        self.left_out.clear();
        self.clear_cart();
    }

    pub(super) fn clear_cart(&mut self) {
        self.jump = None;
        self.targets.clear();
        self.target_quotes.clear();
        self.pending_tap = None;
        self.staged.clear();
        self.reviewed_ids.clear();
        self.review_thumb = None;
        self.review_overshoot = None;
        self.review_unread = false;
        self.batch_opening_sp = None;
        self.payment_repeated = false;
        self.cached_vision_plan = None;
    }
}

impl crate::runtime_parity::state::RuntimeController {
    /// A settled HUD return can bypass the shop page's follow-up decision.
    pub(crate) fn on_shop_receipt(&mut self, receipt: &crate::runtime_parity::receipts::ReconciledTx, scene: SceneId) {
        if receipt.kind != ConsumableKind::PurchaseSkill {
            return;
        }
        if receipt.sighted == Some(crate::runtime_parity::receipts::Sighted::NotApplied) {
            self.vision_skill_shop.repeat_payment();
        } else if matches!(scene, SceneId::CultivationLobby | SceneId::Training) {
            self.vision_skill_shop.review_purchase(&receipt.action_key, true, self.catalog.as_deref());
        }
    }
}
