//! Stateful OCR Skill Shop (`"技能获取"`) scanner, Breeder DP planner, and buyer.

use uma_brain::{GameCatalog, PurchaseStep};
use uma_core::{ActionIntent, Frame, SceneId, SkillPrefConfig, ViewportMapper};
use uma_vision::{ObservedSkillShop, SkillPlusState};

use crate::CommittedSnapshot;
use crate::vision_aptitudes::{AptitudePeekGate, AptitudeTracker};
use uma_vision::aptitude_status::TraineeStatus;

mod aptitudes;
mod batch;
pub(crate) mod evo_bind;
mod navigation;
mod recovery;
pub(crate) use recovery::LIST_UNREAD;
pub(crate) use navigation::{settle_title, settle_titles};
mod state;
mod visit;
pub(crate) use visit::{
    SkillVisitPhase,
    skill_policy_signature,
};
mod vision_plan;
pub(crate) use batch::{SkillModal, expected_skill_sp, observe_skill_modal, skill_payment};
pub(crate) use state::{VisionSkillShopController, is_non_shop_career_scene};
pub(crate) use vision_plan::{ShopContext, nothing_configured};
pub(crate) use evo_bind::{bind_skill_evolution, resolve_evolved_skill_ids};
use state::{
    MAX_RESCAN_ROUNDS, MAX_REWIND_DRAGS, MAX_SCAN_SWIPES, PlanOutcome, ScanAnchor, ScanMotion,
    ShopPhase, ShopExitOutcome, fits_one_page, remaining_usable_sp,
};
use uma_vision::skill_scan::ScrollbarState;
use navigation::{ListView, tap_act, wait_act};

/// Staged budgets are keyed by turn, so no stage can be chosen without one.
fn lacks_budget_turn(game: &CommittedSnapshot, prefs: &SkillPrefConfig) -> bool {
    game.valid_turn().is_none() && !prefs.staged_budgets.is_empty()
}

impl VisionSkillShopController {
    #[allow(clippy::too_many_arguments)]
    fn decide_with_track(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        game: &CommittedSnapshot,
        frame_id: u64,
        shop: &ObservedSkillShop,
        catalog: Option<&GameCatalog>,
        prefs: &SkillPrefConfig,
        awaiting_receipt: bool,
        track_ctx: ShopContext,
    ) -> (ActionIntent, bool) {
        if self.last_sent_frame.is_some_and(|sent| frame_id <= sent) {
            return (wait_act("await skill shop settlement"), false);
        }
        self.seen_ms = frame.captured_at_ms;

        if let ShopPhase::Exit(outcome) = self.phase {
            return self.exit_shop(outcome, shop);
        }
        if awaiting_receipt {
            return (wait_act("await skill purchase receipt"), false);
        }
        if shop.confirm_tap.is_some() && self.staged.is_empty()
            && !matches!(self.phase, ShopPhase::AwaitingStage(_))
        {
            // Clearing a cart is free. Buying one nobody here planned is not.
            return (shop.reset_tap.map_or_else(
                || ActionIntent::Stop { reason: "skill shop has unowned pre-staged cart".into() },
                |pt| tap_act(pt, "reset unowned skill cart"),
            ), false);
        }
        if lacks_budget_turn(game, prefs) {
            return (wait_act("await observed turn for staged skill budget"), false);
        }
        let mut progress = false;
        let shop = &navigation::cleaned(shop, frame.height);
        let Some(view) = ListView::new(shop, frame.height) else {
            return (wait_act("await skill shop viewport"), false);
        };
        let scrollbar = shop.scrollbar.effective_state();
        if let ShopPhase::RewindingToTop { swipes } = self.phase {
            // The thumb covers its top pixel up to 55 px of list before the end.
            let cut = shop.list_rect_px.zip(shop.cards.first())
                .is_some_and(|(list, first)| first.title_clipped(list, frame.height));
            if shop.scrollbar.at_top && !cut {
                self.phase = ShopPhase::Scanning;
                progress = true;
            } else if scrollbar == ScrollbarState::Unknown {
                return (wait_act("await skill list scrollbar"), false);
            } else if swipes >= MAX_REWIND_DRAGS {
                return self.exit_shop(ShopExitOutcome::InsufficientEvidence, shop);
            } else {
                self.phase = ShopPhase::RewindingToTop { swipes: swipes + 1 };
                return (view.to_top().intent, false);
            }
        }

        // The scan has just read this page.
        let mut counted = false;
        if matches!(self.phase, ShopPhase::Scanning) {
            if shop.skill_pt.is_none() {
                return (wait_act("await opening skill points"), false);
            }
            if scrollbar == ScrollbarState::Unknown {
                return (wait_act("await skill list scrollbar"), false);
            }
            let mut restored = false;
            let page = self.eval_scroll(frame, mapper, shop).and_then(|motion| {
                if let ScanMotion::Ready { .. } = motion {
                    self.upsert_visible(shop, frame.height, catalog)?;
                }
                Ok(motion)
            });
            match page {
                Ok(ScanMotion::Ready { moved }) => progress |= moved,
                Ok(ScanMotion::Restored) => restored = true,
                Ok(ScanMotion::Settling) => return (wait_act("await skill list motion"), false),
                Ok(ScanMotion::Backtrack) => {
                    tracing::info!(frame_id, page = self.scan_swipes, "Recovering skill shop overlap");
                    return (view.step_back().intent, false);
                }
                Err(reason) => {
                    tracing::warn!(frame_id, page = self.scan_swipes, offset = self.scan_offset_px,
                        prior = ?self.scanned.iter().rev().take(3).collect::<Vec<_>>(),
                        cards = ?shop.cards, reason, "Invalid skill shop overlap");
                    return self.exit_shop(ShopExitOutcome::InsufficientEvidence, shop);
                }
            }
            if !shop.scrollbar.at_bottom {
                if self.scan_swipes >= MAX_SCAN_SWIPES {
                    return self.exit_shop(ShopExitOutcome::InsufficientEvidence, shop);
                }
                self.scan_swipes += 1;
                let rows = shop.cards.iter().map(|c| {
                    (c.card_y_norm * f64::from(frame.height), visit::card_title_trusted(c, catalog))
                });
                let next = if restored { view.resume() } else { view.next_page(rows) };
                self.pending_scroll = Some(ScanAnchor {
                    frame: frame.clone(), thumb: shop.scrollbar.thumb_y_norm, returning_from: None,
                    travel_px: Some(next.travel),
                });
                return (next.intent, progress);
            }
            let Some(cat) = catalog else {
                return (wait_act("await catalog for vision skill shop"), false);
            };
            self.list_end_px = self.scan_offset_px;
            // A list of one page has no other place to read a row at.
            let unread = if fits_one_page(shop) { Vec::new() } else {
                self.unread_rows(cat, prefs, track_ctx.visit(game.valid_turn()))
            };
            self.begin_looks(unread);
            counted = true;
        }

        if matches!(self.phase, ShopPhase::Rereading) {
            let (Some(cat), Some(_)) = (catalog, shop.skill_pt) else {
                return (wait_act("await skill points for changed rows"), false);
            };
            if !counted {
                // A list that ignores every drag has to reach the watchdog.
                let at = self.scan_offset_px;
                self.read_looks(shop, frame.height, cat);
                progress |= self.scan_offset_px != at;
            }
            if let Some(intent) = self.next_look(shop, frame.height) {
                return (intent, progress);
            }
            if let Some(end) = self.plan_or_leave(game, shop, frame.height, cat, prefs, &track_ctx) {
                return end;
            }
            progress = true;
        }

        let mut retry = None;
        if let ShopPhase::AwaitingStage(step) = &self.phase {
            if self.stage_observed(step, shop, catalog, frame.height) {
                self.staged.insert(step.skill_id, step.cost);
                self.phase = ShopPhase::Staging;
                progress = true;
            } else if !self.unanswered() || shop.skill_pt.is_none() {
                return (wait_act("await skill stage confirmation"), false);
            } else if self.unspent_sp() != shop.skill_pt {
                if self.start_overs > 0 {
                    self.unprovable.insert(step.skill_id);
                }
                return self.exit_shop(ShopExitOutcome::InsufficientEvidence, shop);
            } else if self.stage_repeated || self.staged.is_empty() != shop.confirm_tap.is_none() {
                return (wait_act("await skill stage confirmation"), false);
            } else {
                // An unchanged cart permits one more try at the same quote. Only a
                // confirmed selection counts as progress, even if the button moved.
                retry = Some(step.clone());
            }
        }
        if retry.is_some() || matches!(self.phase, ShopPhase::Staging | ShopPhase::Locating(_)) {
            if self.staged.len() == self.target_quotes.len() {
                let intent = shop.confirm_tap.map_or_else(
                    || wait_act("await confirm button activation"),
                    |pt| tap_act(pt, "confirm vision skill purchase"),
                );
                return (intent, progress);
            }
            self.place_page(shop, frame.height);
            if let Some((id, cost, label, pt)) = shop.cards.iter().find_map(|c| {
                let id = self.target_id_for_card(c, catalog)?;
                if retry.as_ref().is_some_and(|step| step.skill_id != id || c.cost != Some(step.cost)) {
                    return None;
                }
                (c.state == SkillPlusState::Available).then_some((id, c.cost?, &c.name_ocr, c.plus_tap?))
            }) {
                if self.target_quotes[&id] != cost {
                    tracing::warn!(id, cost, expected = self.target_quotes[&id], "Skill quote changed on selection");
                    self.leave_out(id);
                    return self.drop_target(shop);
                }
                // The scene can be stable while a list is still coasting.
                // A moving plus must settle on the same quoted row in a new frame.
                if let ShopPhase::Locating(prior) = &mut self.phase {
                    if prior.as_ref().is_none_or(|p| p.id != id || p.point != pt) {
                        *prior = Some(state::LocatedSkill { frame: frame_id, id, point: pt });
                        return (wait_act("verify skill button after scroll"), progress);
                    }
                    if prior.as_ref().is_some_and(|p| frame_id <= p.frame) {
                        return (wait_act("await fresh skill button observation"), progress);
                    }
                }
                self.pending_tap = Some(PurchaseStep { skill_id: id, cost });
                return (tap_act(pt, format!("stage skill: {label}")), progress);
            }
            if retry.is_some() {
                return (wait_act("await skill stage confirmation"), false);
            }
            if scrollbar == ScrollbarState::Unknown {
                return (wait_act("await skill list scrollbar"), progress);
            }
            return match self.seek_target(shop, frame.height, view) {
                Ok(intent) => (intent, progress),
                Err(id) => {
                    tracing::warn!(id, staged = self.staged.len(), planned = self.target_quotes.len(),
                        "A planned skill was not recognised in its row");
                    self.leave_out(id);
                    self.drop_target(shop)
                }
            };
        }

        if matches!(self.phase, ShopPhase::AwaitingModal) {
            if self.unanswered() {
                self.phase = ShopPhase::Staging;
            }
            return (wait_act("await skill confirm modal"), false);
        }
        if matches!(self.phase, ShopPhase::AwaitingDebit) {
            let Some(after) = shop.skill_pt else {
                return (wait_act("await post-purchase skill points"), false);
            };
            let turn = game.valid_turn();
            // The journal has closed the payment. Other points or a new cart mean that somebody
            // went on by hand since that picture, so the list is read afresh.
            if shop.confirm_tap.is_some() || self.unspent_sp() != Some(after) {
                self.record_purchase(None);
                return (self.start_rescan(shop, frame.height), true);
            }
            self.record_purchase(catalog);
            let Some(cat) = catalog.filter(|_| self.one_by_one || self.rescan_rounds < MAX_RESCAN_ROUNDS) else {
                return self.exit_shop(ShopExitOutcome::Completed, shop);
            };
            self.rescan_rounds = self.rescan_rounds.saturating_add(1);
            let round_prefs = self.budget_for_round(prefs, turn);
            let usable = remaining_usable_sp(after, &round_prefs, turn);
            let looks = self.settle_bought_rows(cat, &round_prefs, track_ctx.visit(turn), usable);
            self.clear_cart();
            if looks.is_empty() {
                // Some purchases wait for the payment of a preferred one. What was
                // learned is known from the payment, the rows also show what it replaced.
                let learned = self.learned.clone();
                let end = self.plan_or_leave(game, shop, frame.height, cat, prefs, &track_ctx);
                self.learned = learned;
                return end.unwrap_or_else(|| (wait_act("buy with the remaining points"), true));
            }
            if fits_one_page(shop) {
                return (self.start_rescan(shop, frame.height), true);
            }
            self.begin_looks(looks);
            return (wait_act("read changed skill rows again"), true);
        }
        unreachable!("all shop phases handled")
    }

    /// None when there is something to put in the cart.
    fn plan_or_leave(
        &mut self, game: &CommittedSnapshot, shop: &ObservedSkillShop, height: u32,
        cat: &GameCatalog, prefs: &SkillPrefConfig, ctx: &ShopContext,
    ) -> Option<(ActionIntent, bool)> {
        match self.plan_from_scanned(game, shop, cat, prefs, ctx) {
            PlanOutcome::StagedTargets => None,
            PlanOutcome::Rescan => Some((self.start_rescan(shop, height), true)),
            PlanOutcome::Exit(outcome) => Some(self.exit_shop(outcome, shop)),
        }
    }

    /// The trainee page is open for this shop, not for the turn reading.
    pub(crate) fn inspecting_aptitudes(&self) -> bool {
        matches!(self.phase, ShopPhase::InspectingAptitudes { .. })
    }

    /// Pass the same tracker and gate on every frame, including status overlays.
    /// The original entry point supplies neither and keeps its supplied projection.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drive_with_aptitudes<'a>(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        g: &CommittedSnapshot,
        router: &mut crate::ScenarioRouter,
        ctx: &crate::ScenarioContext<'_>,
        controls: &crate::ObservedControls,
        catalog: Option<&GameCatalog>,
        mut track_ctx: ShopContext,
        now_ms: u64,
        tracker: impl Into<Option<&'a mut AptitudeTracker>>,
        peek_gate: impl Into<Option<&'a mut AptitudePeekGate>>,
        trainee_status: Option<&TraineeStatus>,
    ) -> Option<(ActionIntent, crate::StallReport)> {
        if !(g.source == uma_core::StateSource::Vision
            && g.fresh
            && g.input_lease == uma_core::InputLease::Auto
            && !ctx.config.prep.stop_before_skills)
        {
            return None;
        }
        if ctx.screen.stable && !matches!(self.phase, ShopPhase::AwaitingDebit) {
            let post = track_ctx.visit_phase == SkillVisitPhase::PostCareer
                || controls.skill_open.is_some() || controls.career_completion.is_some();
            self.observe_visit_phase(g, ctx.screen.scene, post, false);
        }
        let phase = match track_ctx.visit_phase {
            SkillVisitPhase::Unknown => self.visit_phase(),
            phase => phase,
        };
        track_ctx.visit_phase = phase;
        let live = tracker.into().zip(peek_gate.into());
        let inspecting = self.inspecting_aptitudes();
        if g.scenario == uma_core::ScenarioKind::Unsupported
            || (ctx.screen.scene != SceneId::SkillPurchase && !inspecting)
        {
            return None;
        }
        // A payment is settled first.
        if phase == SkillVisitPhase::Unknown && !ctx.awaiting_receipt
            && !matches!(self.phase, ShopPhase::AwaitingDebit)
            && let Some(shop) = &controls.skill_shop
        {
            let intent = self.ask_phase(shop, ctx.screen.frame_id);
            return Some(watch_shop(router, ctx, now_ms, intent));
        }
        if let Some((tracker, gate)) = live {
            // Reproject on every shop frame, including checkout and the return from a peek.
            // sync_aptitudes owns identity invalidation and scene boundaries.
            // Project its binding without invalidating it again from a hidden panel.
            track_ctx.observed_trainee_id = controls.observed_uma_id
                .and_then(|id| u32::try_from(id).ok())
                .or(track_ctx.observed_trainee_id)
                .or(ctx.prep.observed_trainee_id);
            track_ctx.project_aptitudes(tracker, ctx.config.skill_prefs.surface);
            if let Some(intent) = self.inspect_aptitudes(
                g, ctx, controls, &mut track_ctx, tracker, gate, trainee_status,
            ) {
                return Some(watch_shop(router, ctx, now_ms, intent));
            }
        } else if inspecting {
            return Some(watch_shop(router, ctx, now_ms, wait_act("await trainee status observer")));
        }
        let Some(shop) = controls.skill_shop.as_ref() else {
            if controls.career_completion.is_some() && controls.skill_modal.is_none()
                && !ctx.awaiting_receipt
                && router.is_skills_finished_for(&g.identity, g.turn, true, skill_policy_signature(ctx.config))
                && !matches!(self.phase, ShopPhase::AwaitingModal | ShopPhase::AwaitingDebit)
            {
                return None;
            }
            if controls.dismiss_notice.is_some() || controls.skill_modal.is_some()
                || controls.skill_acquired_close.is_some()
                || (controls.skill_open.is_none() && controls.continue_button.is_some())
                || matches!(self.phase, ShopPhase::AwaitingModal | ShopPhase::AwaitingDebit)
            {
                let intent = if self.last_sent_frame.is_some_and(|sent| ctx.screen.frame_id <= sent) {
                    wait_act("await skill modal settlement")
                } else if controls.continue_button.is_none() && controls.dismiss_notice.is_none()
                    && let Some(close_pt) = controls.skill_acquired_close
                {
                    // Dismissing the acquired notice reveals the post-purchase SP balance.
                    if !matches!(self.phase, ShopPhase::AwaitingDebit) {
                        self.drop_cart();
                    }
                    tap_act(close_pt, "close acquired skills modal")
                } else if ctx.awaiting_receipt || matches!(self.phase, ShopPhase::AwaitingDebit) {
                    wait_act("await skill purchase receipt")
                } else if let Some(accept_pt) = controls.continue_button
                    && let Some(dismiss_pt) = controls.dismiss_notice
                {
                    if matches!(self.phase, ShopPhase::AwaitingModal)
                        && self.approved_for(&ctx.config.skill_prefs, &track_ctx, g.valid_turn())
                    {
                        self.seen_ms = frame.captured_at_ms;
                        match self.confirm_batch(g, controls, catalog, accept_pt) {
                            ActionIntent::Stop { reason } if self.start_over(&reason) || self.go_on_alone() => {
                                tap_act(dismiss_pt, "cancel unowned skill confirm modal")
                            }
                            intent => intent,
                        }
                    } else {
                        // Without a cart only the closing page of a dropped one is left.
                        if !self.staged.is_empty() {
                            self.drop_cart();
                        }
                        tap_act(dismiss_pt, "cancel unowned skill confirm modal")
                    }
                } else {
                    wait_act("await unambiguous skill modal")
                };
                return Some(watch_shop(router, ctx, now_ms, intent));
            }
            return None;
        };
        let (intent, progress) = self.decide_with_track(
            frame,
            mapper,
            g,
            ctx.screen.frame_id,
            shop,
            catalog,
            &ctx.config.skill_prefs,
            ctx.awaiting_receipt,
            track_ctx,
        );
        if progress {
            router.note_sweep_progress(now_ms);
        }
        Some(watch_shop(router, ctx, now_ms, intent))
    }
}

fn watch_shop(
    router: &mut crate::ScenarioRouter,
    ctx: &crate::ScenarioContext<'_>,
    now_ms: u64,
    mut intent: ActionIntent,
) -> (ActionIntent, crate::StallReport) {
    let stall = router.evaluate_watchdog(now_ms, ctx.screen.scene, ctx.downloading);
    if stall.level == crate::StallLevel::Critical {
        intent = ActionIntent::Stop { reason: stall.reason.clone() };
    }
    // One touch per control until the game has had time to answer it.
    if let ActionIntent::Tap { x, y, .. } = intent
        && router.is_recent_nav_tap_with_frame(ctx.screen.scene, ctx.scene_subpage, x, y, now_ms, ctx.current_frame)
    {
        intent = wait_act("await skill shop answer");
    }
    (intent, stall)
}

#[cfg(test)]
#[path = "../vision_skill_shop_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../vision_skill_shop_opt_tests.rs"]
pub(crate) mod opt_tests;
#[cfg(test)]
mod inventory_tests;
#[cfg(test)]
mod live_tests;

#[cfg(test)]
mod regressions;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod list_tests;

#[cfg(test)]
mod test_support;
#[cfg(test)]
pub(crate) mod cn_shop_tests;
