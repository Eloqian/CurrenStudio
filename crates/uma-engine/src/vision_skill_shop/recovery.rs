//! What a visit does when a page stays unclear or a touch is lost: look at the
//! whole list again, after the career buy skill by skill, then leave.
use super::state::{ASK_PHASE, MAX_START_OVERS, ShopExitOutcome, ShopPhase};
use super::{ActionIntent, ListView, ObservedSkillShop, ScrollbarState, SkillVisitPhase, VisionSkillShopController, tap_act, wait_act};
use crate::runtime_parity::{receipts::{TurnEvidence, Watched}, state::RuntimeController};
use crate::{CommittedSnapshot, ObservedControls};
use uma_brain::{GameCatalog, PurchaseStep};
use uma_core::SceneId;
use uma_vision::ScreenSnapshot;

/// The current visit has exhausted its local ways to read the list or verify a quote.
pub(crate) const LIST_UNREAD: &str = "skill shop scan incomplete or quote unverified";

/// Pictures from this long after a touch still show the old page: it was lost.
/// Recorded pages answer within 0.4 to 1.1 s.
const ANSWER_MS: u64 = 2_000;

/// A payment is a server request and its page stays up until the answer comes.
/// Two recorded payments were answered within 1.4 s.
const PAYMENT_ANSWER_MS: u64 = 20_000;

impl VisionSkillShopController {
    pub(super) fn unanswered(&self) -> bool {
        self.last_sent_frame.is_some() && self.seen_ms.saturating_sub(self.sent_ms) >= ANSWER_MS
    }

    /// The key of a payment the game never received: the checkout page of this
    /// cart has stood still, with both buttons, all this time after the touch.
    /// Any other picture starts the wait again, and so does time without pictures.
    fn unpaid_key(
        &mut self, g: &CommittedSnapshot, screen: &ScreenSnapshot, controls: &ObservedControls,
        catalog: Option<&GameCatalog>, at_ms: u64,
    ) -> Option<String> {
        if !matches!(self.phase, ShopPhase::AwaitingDebit) || self.payment_repeated
            || self.last_sent_frame.is_none_or(|sent| screen.frame_id <= sent)
        {
            return None;
        }
        let open = controls.continue_button.zip(controls.dismiss_notice)
            .filter(|_| screen.stable && screen.scene == SceneId::SkillPurchase && controls.skill_modal.is_some());
        let page = open.map(|(accept, _)| self.confirm_batch(g, controls, catalog, accept));
        let Some(ActionIntent::ConsumableTap { action_key, .. }) = page else {
            self.unpaid = None;
            // The review ended with the payment. A misread page cannot reopen it.
            self.review_overshoot = None;
            return None;
        };
        let watched = Watched::next(self.unpaid, at_ms);
        self.unpaid = Some(watched);
        (watched.ms() >= PAYMENT_ANSWER_MS).then_some(action_key)
    }

    /// The cart is unchanged, so its page is checked again before the one repeat.
    pub(super) fn repeat_payment(&mut self) {
        self.phase = ShopPhase::AwaitingModal;
        self.payment_repeated = true;
        self.unpaid = None;
    }

    pub(super) fn unspent_sp(&self) -> Option<u32> {
        self.batch_opening_sp?.checked_sub(self.staged.values().sum())
    }

    /// None permits the one repeat. Scrolling to find the dispatched row never
    /// renews its touch budget or confirms a selection from the price alone.
    pub(super) fn await_selection(
        &mut self, step: &PurchaseStep, shop: &ObservedSkillShop, view: ListView,
    ) -> Option<(ActionIntent, bool)> {
        let wait = || Some((wait_act("await skill stage confirmation"), false));
        if shop.skill_pt.is_none() || (matches!(self.phase, ShopPhase::AwaitingStage(_)) && !self.unanswered()) {
            return wait();
        }
        if self.unspent_sp() == shop.skill_pt {
            if self.stage_repeated || self.staged.is_empty() != shop.confirm_tap.is_none() {
                return wait();
            }
            return None;
        }
        // The original touch can take effect while its row is still off screen.
        if self.cart_matches_price(shop, step.cost) {
            if shop.scrollbar.effective_state() == ScrollbarState::Unknown {
                return wait();
            }
            self.place_page(shop, view.screen);
            if let Some(intent) = self.seek_outstanding(shop, view, step.skill_id) {
                return Some((intent, false));
            }
        }
        // While the list settles the points can precede the button or title.
        if !self.unanswered() {
            return wait();
        }
        if self.start_overs > 0 {
            self.unprovable.insert(step.skill_id);
        }
        Some(self.exit_shop(ShopExitOutcome::InsufficientEvidence, shop))
    }

    /// A planned skill cannot be put in the cart as planned. Pay for what is
    /// proven to be in it. The scan after the payment offers the rest again.
    pub(super) fn drop_target(&mut self, shop: &ObservedSkillShop) -> (ActionIntent, bool) {
        if self.target_quotes.is_empty() || self.one_by_one {
            return self.exit_shop(ShopExitOutcome::InsufficientEvidence, shop);
        }
        (wait_act("continue without unreadable skill"), true)
    }

    /// Drop the scan and the plan. A cart left on the page is then nobody's, and
    /// the next picture empties it before the list is read from the top.
    pub(super) fn start_over(&mut self, reason: &str) -> bool {
        if self.start_overs >= MAX_START_OVERS {
            return false;
        }
        tracing::warn!(reason, attempt = self.start_overs + 1, "Reading the skill list again");
        self.start_overs += 1;
        self.reset_scan();
        self.phase = ShopPhase::default();
        true
    }

    /// The points are gone with a finished career. What cannot be proven as one cart is
    /// bought one skill per payment, without the skills that fail on their own, and from
    /// the part of the list that could be read. False when nothing is left to try.
    pub(super) fn go_on_alone(&mut self) -> bool {
        if self.visit_phase != SkillVisitPhase::PostCareer {
            return false;
        }
        if !self.one_by_one {
            tracing::warn!("Buying one skill per payment");
            self.one_by_one = true;
            self.reset_scan();
            self.phase = ShopPhase::default();
            return true;
        }
        if let Some(&id) = self.target_quotes.keys().next() {
            tracing::warn!(id, "A skill cannot be proven on its own and is left out");
            self.unprovable.insert(id);
        } else if !matches!(self.phase, ShopPhase::Scanning) || self.scanned.is_empty() {
            return false;
        } else {
            // The rest of the list was never seen, so what is learned stays unknown.
            self.incomplete_inventory = true;
        }
        self.clear_cart();
        self.pending_scroll = None;
        self.list_end_px = self.list_end_px.max(self.scan_offset_px);
        self.begin_looks(Vec::new());
        true
    }

    /// The program started on this page. Whether the career is over decides what may be
    /// bought, and only the page behind the shop tells.
    pub(super) fn ask_phase(&mut self, shop: &ObservedSkillShop, frame_id: u64) -> ActionIntent {
        if self.last_sent_frame.is_some_and(|sent| frame_id <= sent) {
            return wait_act("await skill shop settlement");
        }
        // A plan made without the phase does not outlive this page.
        self.drop_cart();
        if shop.confirm_tap.is_some() {
            return shop.reset_tap.map_or_else(|| wait_act("await skill cart reset button"), |pt| tap_act(pt, "reset unowned skill cart"));
        }
        shop.back_tap.map_or_else(|| wait_act("await skill shop back button"), |pt| tap_act(pt, ASK_PHASE))
    }

    fn report_unspent(&mut self, points: Option<u32>) {
        tracing::warn!(?points, left_out = ?self.unprovable, "Leaving the skill shop with unspent points");
        self.set_plan_summary(crate::SkillPlanSummary {
            note: "Left the skill shop with unspent points".into(),
            degradation_reason: Some("skill_points_unspent".into()),
            degradation_detail: points.map(|points| points.to_string()), ..Default::default()
        });
    }

    pub(super) fn exit_shop(&mut self, outcome: ShopExitOutcome, shop: &ObservedSkillShop) -> (ActionIntent, bool) {
        use ShopExitOutcome::*;
        let progress = !matches!(self.phase, ShopPhase::Exit(_));
        if outcome == InsufficientEvidence && progress {
            if self.start_over("incomplete scan or quote") {
                return (wait_act("rescan skill shop from top"), true);
            }
            if self.go_on_alone() {
                return (wait_act("buy the skills one by one"), true);
            }
        }
        if progress && self.one_by_one && shop.skill_pt != Some(0) {
            self.report_unspent(shop.skill_pt);
        }
        self.phase = ShopPhase::Exit(outcome);
        // Skills can still be bought on a later turn, or everything was tried.
        let leave = matches!(outcome, Completed | PermittedEmpty)
            || outcome == InsufficientEvidence && (self.one_by_one || self.visit_phase == SkillVisitPhase::MidCareer);
        let reason = match outcome {
            _ if leave && shop.confirm_tap.is_none() => {
                let action = shop.back_tap.map_or_else(
                    || wait_act("await skill shop back button"),
                    |pt| tap_act(pt, "finish vision skill shop"),
                );
                return (action, progress);
            }
            InsufficientEvidence if leave && let Some(pt) = shop.reset_tap => {
                return (tap_act(pt, "reset unowned skill cart"), progress);
            }
            Completed | PermittedEmpty => "skill shop has incomplete staged plan",
            InsufficientEvidence => LIST_UNREAD,
            InvalidConfig => "invalid skill shop configuration or plan",
        };
        (ActionIntent::Stop { reason: reason.into() }, false)
    }
}

impl RuntimeController {
    pub(crate) fn unpaid_skills(
        &mut self, g: Option<&CommittedSnapshot>, screen: &ScreenSnapshot, controls: &ObservedControls, at_ms: u64,
    ) -> Option<TurnEvidence> {
        self.vision_skill_shop.unpaid_key(g?, screen, controls, self.catalog.as_deref(), at_ms)
            .map(TurnEvidence::UnpaidSkills)
    }
}
