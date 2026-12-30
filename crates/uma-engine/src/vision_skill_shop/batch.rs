//! Skill checkout binds the dispatched quote, the modal's own summary and the SP debit.

use uma_brain::{GameCatalog, normalize_skill_name};
use uma_core::{ActionIntent, AnchorZone, ConsumableKind, ViewportMapper};
use uma_vision::{ObservedSkillShop, OcrTextBox};

use super::{VisionSkillShopController, wait_act};
use crate::{CommittedSnapshot, ObservedControls};

mod review;

#[derive(Clone, Debug)]
pub enum SkillModal {
    Checkout { before: u32, after: u32, labels: Vec<String> },
    Review(uma_vision::skill_scan::SkillReview),
}

/// Reassemble SP rows split by OCR without joining adjacent card titles or descriptions.
pub(crate) fn observe_skill_modal(
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    button_y: i32,
) -> Option<SkillModal> {
    let mut body = uma_vision::AnchoredRegion {
        corners: [0.10, 0.03, 0.90, 0.95],
        zone: AnchorZone::Scale,
    }.pixels(mapper)?;
    let stage = mapper.stage;
    let bottom = u32::try_from(button_y).ok()?.checked_sub(stage.height / 32)?;
    body.y = body.y.max(stage.y + (stage.y + stage.height).checked_sub(bottom)?);
    body.height = bottom.checked_sub(body.y)?;
    let mut rows: Vec<_> = boxes.iter().filter(|b| b.centered_in(body)).collect();
    let cy = |b: &OcrTextBox| b.rect_px.y + b.rect_px.height / 2;
    rows.sort_by_key(|b| cy(b));
    let mut debit = None;
    let mut prompt = false;
    let mut labels = Vec::new();
    let mut remaining = rows.as_mut_slice();
    while let Some(first) = remaining.first() {
        let y = cy(first);
        let end = remaining.partition_point(|b| cy(b) - y <= first.rect_px.height / 2);
        let (line, rest) = remaining.split_at_mut(end);
        remaining = rest;
        line.sort_by_key(|b| b.rect_px.x);
        let text: String = line.iter().flat_map(|b| b.text.split_whitespace()).collect();
        let confident = line.iter().all(|b| b.confident_text(0.90).is_some());
        if let Some(amounts) = uma_vision::skill_scan::parse_skill_balance(&text) {
            if !confident || debit.replace(amounts).is_some() {
                return None;
            }
        } else if text.contains("是否获得以下技能") || text.contains("是否获取以下技能") {
            prompt = confident;
        } else if prompt && !matches!(text.as_str(), "技能点数" | "技能点数：" | "技能获取确认") {
            let mut title = String::new();
            let mut right = None;
            for b in line {
                let t = b.text.trim();
                let level = t.trim_start_matches("Lv").trim_start_matches("LV").trim_start_matches('.');
                if (level.len() < t.len() && level.chars().all(|c| c.is_ascii_digit()))
                    || t.starts_with("提示") || t.starts_with('※') || t.ends_with('。')
                {
                    continue;
                }
                let r = b.rect_px;
                if r.x < body.x || r.x + r.width > body.x + body.width || r.y + r.height > bottom {
                    return None;
                }
                if let Some(end) = right && (r.x < end || r.x - end > r.height) {
                    return None;
                }
                title.push_str(b.confident_text(0.90)?);
                right = Some(r.x + r.width);
            }
            if !title.is_empty() {
                labels.push(title);
            }
        }
    }
    let (before, after) = debit?;
    (prompt && !labels.is_empty()).then_some(SkillModal::Checkout { before, after, labels })
}

impl VisionSkillShopController {
    pub(super) fn cart_matches_price(&self, shop: &ObservedSkillShop, cost: u32) -> bool {
        shop.confirm_tap.is_some() && self.unspent_sp().and_then(|sp| sp.checked_sub(cost))
            .is_some_and(|after| shop.skill_pt == Some(after))
    }

    pub(super) fn stage_observed(
        &self, step: &uma_brain::PurchaseStep, shop: &ObservedSkillShop, cat: Option<&GameCatalog>, height: u32,
    ) -> bool {
        let Some(catalog) = cat else { return false };
        let Some(skill) = catalog.skill_by_id(step.skill_id) else { return false };
        if !self.cart_matches_price(shop, step.cost) {
            return false;
        }
        let name = normalize_skill_name(&skill.name);
        // The points went down by exactly this price. The touched row proves the
        // skill by its place, unless its darkened name clearly is another skill's.
        let touched = |c: &uma_vision::SkillShopCard| {
            let y = (c.card_y_norm * f64::from(height)).round() as i32;
            y.abs_diff(self.stage_y) <= height * 15 / 1000 && c.minus_tap.is_some()
                && catalog.find_skill_by_ocr(&c.name_ocr, true).is_none_or(|read| {
                    read.id == skill.id || skill.group_id > 0 && read.group_id == skill.group_id
                })
        };
        shop.cards.iter().any(|c| {
            // A drag invalidates the touched screen position. For a faint title
            // require its exact identity, minus button and verified list position.
            if !matches!(self.phase, super::ShopPhase::Locating { .. }) && touched(c) { return true; }
            let observed = normalize_skill_name(&c.name_ocr);
            let selected = c.cart_state() == uma_vision::skill_scan::SkillCartState::Staged && observed == name
                && catalog.find_skill_by_ocr(&c.name_ocr, true).is_some_and(|read| read.id == skill.id);
            // The row then offers the next ring. Its plus is dark when the points are short.
            let upgraded = c.minus_tap.is_some()
                && name.strip_suffix('○').is_some_and(|stem| observed.strip_suffix('◎') == Some(stem))
                && catalog.find_skill_by_ocr(&c.name_ocr, true).is_some_and(|next| {
                    skill.group_id > 0 && next.group_id == skill.group_id && next.rate > skill.rate
                });
            (selected || upgraded) && (super::visit::card_title_trusted(c, cat)
                || matches!(self.phase, super::ShopPhase::Locating { .. }) && c.minus_tap.is_some()
                    && self.quoted_row_at(step.skill_id, shop, height, c.card_y_norm, catalog))
        })
    }

    pub(super) fn confirm_batch(
        &mut self,
        g: &CommittedSnapshot,
        controls: &ObservedControls,
        catalog: Option<&GameCatalog>,
        (x, y): (i32, i32),
    ) -> ActionIntent {
        let Some(opening_sp) = self.batch_opening_sp else {
            return wait_act("await opening skill points");
        };
        let Some((modal, cat)) = controls.skill_modal.as_ref().zip(catalog) else {
            return if self.unanswered() {
                ActionIntent::Stop { reason: "skill checkout page unreadable".into() }
            } else {
                wait_act("await skill modal batch")
            };
        };
        let labels = match modal {
            SkillModal::Checkout { labels, .. } => labels,
            SkillModal::Review(page) => &page.titles,
        };
        let cart = match self.cart_items(cat) {
            Ok(cart) => cart,
            Err(intent) => return intent,
        };
        let mut ids = Vec::with_capacity(labels.len());
        for label in labels {
            match cart.find(cat, label) {
                Ok(id) => ids.push(id),
                Err(intent) => return intent,
            }
        }
        let Some(cost) = self.staged.values().copied().try_fold(0u32, u32::checked_add) else {
            return ActionIntent::Stop { reason: "invalid skill batch cost".into() };
        };
        if self.staged != self.target_quotes || cost == 0 || cost > opening_sp {
            return ActionIntent::Stop { reason: "skill modal does not match approved batch".into() };
        }
        let expected = (opening_sp, opening_sp - cost);
        match modal {
            SkillModal::Checkout { before, after, .. } => {
                ids.sort_unstable();
                if (*before, *after) != expected || ids.into_iter().ne(self.staged.keys().copied().map(Some)) {
                    return ActionIntent::Stop { reason: "skill modal does not match approved batch".into() };
                }
            }
            SkillModal::Review(page) => {
                if let Err(intent) = self.review_page(page, &ids, &cart, expected) {
                    return intent;
                }
            }
        }
        ActionIntent::ConsumableTap {
            x,
            y,
            consumable: ConsumableKind::PurchaseSkill,
            action_key: self.purchase_key(&g.identity.run_id, g.turn, opening_sp),
            reason: "confirm vision skill modal".into(),
        }
    }

    pub(super) fn purchase_key(&self, run: &str, turn: u16, opening_sp: u32) -> String {
        let batch = self
            .staged
            .iter()
            .map(|(id, cost)| format!("{id}:{cost}"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "vision-skill-buy-{run}-{turn}-r{}-batch{batch}-sp{opening_sp}",
            self.rescan_rounds
        )
    }
}

/// Journaled ID/price pairs survive a restart. A legacy key without a batch has no proof of cost.
pub(crate) fn expected_skill_sp(key: &str) -> Option<u32> {
    let (_, entries, opening) = payment_parts(key)?;
    entries.split(',').try_fold(opening, |sp, entry| sp.checked_sub(payment_item(entry)?.cost?))
}

fn payment_parts(key: &str) -> Option<(&str, &str, u32)> {
    let (batch, opening) = key.rsplit_once("-sp")?;
    let (prefix, entries) = batch.rsplit_once("-batch")?;
    Some((prefix, entries, opening.parse().ok()?))
}

fn payment_item(entry: &str) -> Option<crate::career_report::LearnedSkill> {
    let (id, cost) = entry.split_once(':')?;
    Some(crate::career_report::LearnedSkill { id: id.parse().ok()?, cost: Some(cost.parse().ok()?) })
}

/// Only called for reconciled payments. Run IDs can themselves contain hyphens.
pub(crate) fn skill_payment(key: &str) -> Option<(&str, Vec<crate::career_report::LearnedSkill>)> {
    let (prefix, entries, _) = payment_parts(key)?;
    let (turn, _) = prefix.strip_prefix("vision-skill-buy-")?.rsplit_once("-r")?;
    let (run, _) = turn.rsplit_once('-')?;
    Some((run, entries.split(',').map(payment_item).collect::<Option<_>>()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_parity::state::RuntimeController;
    use crate::vision_skill_shop::{ShopPhase, opt_tests::*};
    use crate::{EngineService, ScenarioContext, SessionRunStatus};
    use uma_core::{AppConfig, SceneId};
    use uma_vision::{ObservedScrollbar, SkillPlusState};

    fn page(staged: bool) -> ObservedSkillShop {
        let target = if staged {
            card("王牌较量", Some(360), SkillPlusState::Disabled)
        } else {
            card("王牌较量", Some(360), SkillPlusState::Available)
        };
        bar_shop(
            if staged { 140 } else { 500 },
            vec![target, card("短途齿轮", None, SkillPlusState::Acquired)],
            ObservedScrollbar {
                at_top: true,
                at_bottom: true,
                ..Default::default()
            },
            staged.then_some((40, 120)),
        )
    }

    fn checkout() -> EngineService {
        let cfg = AppConfig {
            skill_prefs: opt_prefs(),
            ..Default::default()
        };
        let engine = EngineService::new(cfg.clone());
        engine.set_run_status(SessionRunStatus::Running);
        let (g, cat) = (vision_game(500), opt_catalog());
        let mut rt = engine.runtime.lock().unwrap();
        let ctrl = &mut rt.vision_skill_shop;
        ctrl.observe_visit_phase(&g, g.scene, false, false);
        for (id, staged) in [(1, false), (2, true)] {
            let (f, m) = blank_frame(id, 10);
            let (act, _) = ctrl.decide_with_track(
                &f,
                &m,
                &g,
                id,
                &page(staged),
                Some(&cat),
                &cfg.skill_prefs,
                false,
                crate::vision_skill_shop::ShopContext { visit_phase: crate::vision_skill_shop::SkillVisitPhase::PostCareer, ..crate::vision_skill_shop::ShopContext::breeding_fixture() },
            );
            ctrl.note_dispatched(id, &g, &act);
        }
        assert!(matches!(ctrl.phase, ShopPhase::AwaitingModal));
        drop(rt);
        engine
    }

    fn modal(engine: &EngineService, cfg: &AppConfig) -> ActionIntent {
        let g = vision_game(500);
        let mut rt = engine.runtime.lock().unwrap();
        let RuntimeController {
            vision_skill_shop,
            router,
            ..
        } = &mut *rt;
        let scr = crate::runtime_tests::screen(SceneId::SkillPurchase);
        let (f, m) = blank_frame(scr.frame_id, 10);
        let ctx = ScenarioContext::new(&g, &scr, cfg, 100);
        let c = ObservedControls {
            dismiss_notice: Some((20, 145)),
            continue_button: Some((70, 145)),
            skill_modal: Some(SkillModal::Checkout {
                before: 500, after: 140,
                labels: vec!["王牌较量".into()],
            }),
            ..Default::default()
        };
        vision_skill_shop
            .drive(&f, &m, &g, router, &ctx, &c, Some(&opt_catalog()), 100)
            .unwrap()
            .0
    }

    #[test]
    fn pause_ban_and_resume_revokes_staged_skill_checkout() {
        let engine = checkout();
        engine.set_run_status(SessionRunStatus::paused("manual"));
        let mut cfg = engine.config_snapshot();
        cfg.skill_prefs.banned_skill_ids.push(201901);
        engine.update_config(cfg.clone()).unwrap();
        engine.set_run_status(SessionRunStatus::Running);
        {
            let rt = engine.runtime.lock().unwrap();
            assert!(rt.vision_skill_shop.cached_vision_plan.is_none());
            assert!(rt.vision_skill_shop.staged.is_empty());
        }
        assert!(matches!(
            modal(&engine, &cfg),
            ActionIntent::Tap { x: 20, y: 145, .. }
        ));
    }

    #[test]
    fn modal_checks_current_policy_even_without_handoff() {
        let engine = checkout();
        let mut cfg = engine.config_snapshot();
        cfg.skill_prefs.banned_skill_ids.push(201901);
        assert!(matches!(
            modal(&engine, &cfg),
            ActionIntent::Tap { x: 20, y: 145, .. }
        ));
    }

    #[test]
    fn lease_handoff_keeps_dispatched_batch_until_exact_debit() {
        let engine = checkout();
        let cfg = engine.config_snapshot();
        let g = vision_game(500);
        let act = modal(&engine, &cfg);
        assert!(matches!(act, ActionIntent::ConsumableTap { .. }));
        engine
            .runtime
            .lock()
            .unwrap()
            .vision_skill_shop
            .note_dispatched(77, &g, &act);
        engine.set_input_lease(uma_core::InputLease::HudReadOnly);
        engine.set_input_lease(uma_core::InputLease::Auto);
        let mut rt = engine.runtime.lock().unwrap();
        let RuntimeController {
            vision_skill_shop: ctrl,
            router,
            ..
        } = &mut *rt;
        let (f, m) = blank_frame(78, 10);
        let scr = crate::runtime_tests::screen(SceneId::CultivationLobby);
        let mut ctx = ScenarioContext::new(&g, &scr, &cfg, 100);
        ctx.awaiting_receipt = true;
        let lobby = ctrl.drive(
            &f,
            &m,
            &g,
            router,
            &ctx,
            &ObservedControls::default(),
            None,
            100,
        );
        assert!(lobby.is_none());
        for post in [141, 140] {
            assert!(matches!(ctrl.phase, ShopPhase::AwaitingDebit));
            let mut shop = page(false);
            shop.skill_pt = Some(post);
            ctrl.decide_with_track(
                &f,
                &m,
                &g,
                78,
                &shop,
                Some(&opt_catalog()),
                &cfg.skill_prefs,
                post == 141,
                crate::vision_skill_shop::ShopContext { visit_phase: crate::vision_skill_shop::SkillVisitPhase::PostCareer, ..crate::vision_skill_shop::ShopContext::breeding_fixture() },
            );
        }
        assert_eq!(ctrl.spent_this_visit, 360);
    }

    #[test]
    fn learned_evidence_requires_complete_scan_and_matching_run() {
        let (g, cat) = (vision_game(500), opt_catalog());
        let (f, m) = blank_frame(1, 10);
        for complete in [false, true] {
            let mut ctrl = VisionSkillShopController::default();
            ctrl.sync_scene(g.scene, &g.identity, g.turn);
            let mut shop = page(false);
            shop.scrollbar.at_top = complete;
            ctrl.decide(&f, &m, &g, 1, &shop, Some(&cat), &opt_prefs(), false);
            ctrl.sync_scene(SceneId::FactorResult, &g.identity, g.turn);
            assert_eq!(
                ctrl.completed_learned(&g.identity),
                complete.then_some(&[200652][..])
            );
            let mut other = g.identity.clone();
            other.run_id = "other".into();
            assert_eq!(ctrl.completed_learned(&other), None);
        }
    }

}
