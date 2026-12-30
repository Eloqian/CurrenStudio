//! Bind overlapping shop pages and plan only from a complete scan.

use super::*;
use crate::vision_skill_shop::{vision_plan, visit};
use uma_brain::{SkillPlanningError, normalize_skill_name};
use uma_core::ViewportMapper;
use uma_vision::{ScrollTrackConfig, SkillPlusState, measure_strip_scroll};

/// A skill card row spans ~14.5% of frame height; 1.5% absorbs 4K DBNet box
/// quantization (~4-16px) on overlapping pages without merging distinct rows.
pub(super) fn row_tolerance(height: u32) -> f64 {
    (f64::from(height) * 0.015).max(2.0)
}

pub(super) fn offer_on(card: &uma_vision::SkillShopCard, catalog: Option<&GameCatalog>) -> ScannedSkillOffer {
    let trusted = !normalize_skill_name(&card.name_ocr).is_empty() && visit::card_title_trusted(card, catalog);
    ScannedSkillOffer {
        // An unread name still anchors the row. It never becomes a
        // catalog match or a cart target.
        name_ocr: if trusted { card.name_ocr.clone() } else { String::new() },
        cost: card.cost,
        hint_discount_pct: card.hint_discount_pct,
        acquired: card.state == SkillPlusState::Acquired,
        buyable_now: card.state == SkillPlusState::Available,
    }
}

impl VisionSkillShopController {
    /// Track physical rows across overlapping pages. Normalized titles are
    /// catalog evidence, never row identities.
    pub(in crate::vision_skill_shop) fn upsert_visible(
        &mut self,
        shop: &ObservedSkillShop,
        height: u32,
        catalog: Option<&GameCatalog>,
    ) -> Result<(), &'static str> {
        let prior = self.scanned.len();
        if prior == 0 && !shop.scrollbar.at_top {
            return Err("skill scan missing first page");
        }
        if shop.cards.is_empty() && shop.scrollbar.has_bar {
            return Err("skill scan missing row anchors");
        }
        let y_tol = row_tolerance(height);
        for card in &shop.cards {
            let offer = offer_on(card, catalog);
            let y_px = card.card_y_norm * f64::from(height) + f64::from(self.scan_offset_px);
            match self.scanned[..prior].iter_mut().find(|r| (r.y_px - y_px).abs() <= y_tol) {
                Some(row) => row.read(offer, catalog),
                None => self.scanned.push(ScannedCardRecord::new(offer, y_px, catalog)),
            }
        }
        Ok(())
    }

    /// Where the page stands in the list, by the titles of rows already scanned.
    /// The rows repeat every 182 px and look alike, so the picture alone cannot
    /// always tell a shift from the same shift plus one row.
    pub(super) fn offset_by_titles(&self, shop: &ObservedSkillShop, height: u32) -> Option<i32> {
        self.offset_from_rows(shop.cards.iter(), height)
    }

    pub(super) fn offset_from_rows<'a>(
        &self, cards: impl Iterator<Item = &'a uma_vision::SkillShopCard>, height: u32,
    ) -> Option<i32> {
        let height = f64::from(height);
        let offsets: Vec<f64> = cards.filter_map(|card| {
            let title = normalize_skill_name(&card.name_ocr);
            let mut rows = self.scanned.iter().filter(|row| {
                !title.is_empty() && normalize_skill_name(&row.offer.name_ocr) == title
                    && row.offer.cost.zip(card.cost).is_none_or(|(a, b)| a == b)
            });
            let row = rows.next()?;
            rows.next().is_none().then_some(row.y_px - card.card_y_norm * height)
        }).collect();
        let first = *offsets.first()?;
        offsets.iter().all(|o| (o - first).abs() <= height * 0.015).then_some(first.round() as i32)
    }

    /// Where a drag of known length left the list. The drag loses a little
    /// at both ends but far less than a row, so only one shift fits the row grid.
    /// Every shared row then has to show the same price, discount and state.
    pub(super) fn offset_by_drag(&self, shop: &ObservedSkillShop, height: u32, travel: i32) -> Option<i32> {
        let (short, over) = (f64::from(height) * 0.05, f64::from(height) * 0.01);
        let travel = f64::from(travel);
        self.offset_within(shop, height, if travel > 0.0 { travel - short..=travel + over } else { travel - over..=travel + short })
    }

    fn offset_within(&self, shop: &ObservedSkillShop, height: u32, moved: std::ops::RangeInclusive<f64>) -> Option<i32> {
        let height = f64::from(height);
        let agree = |a: Option<u32>, b: Option<u32>| a.zip(b).is_none_or(|(a, b)| a == b);
        let mut found = None;
        for card in &shop.cards {
            for row in &self.scanned {
                let offset = row.y_px - card.card_y_norm * height;
                if !moved.contains(&(offset - f64::from(self.scan_offset_px))) {
                    continue;
                }
                let discounts = (row.offer.hint_discount_pct.map(u32::from), card.hint_discount_pct.map(u32::from));
                if row.offer.acquired != (card.state == SkillPlusState::Acquired)
                    || !agree(row.offer.cost, card.cost) || !agree(discounts.0, discounts.1)
                {
                    return None;
                }
                // A learned row has no price to compare.
                if row.offer.acquired || row.offer.cost.is_some() && card.cost.is_some() {
                    found.get_or_insert(offset);
                }
            }
        }
        found.map(|offset| offset.round() as i32)
    }

    /// A stalled or unmeasurable swipe never proves coverage of another page.
    pub(in crate::vision_skill_shop) fn eval_scroll(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        shop: &ObservedSkillShop,
    ) -> Result<ScanMotion, &'static str> {
        // Two rows are as long as one drag, so a lost drag would fit the grid as well.
        // The scrollbar tells whether the list moved.
        let forward = self.pending_scroll.as_ref().filter(|p| p.returning_from.is_none()
            && p.thumb.zip(shop.scrollbar.thumb_y_norm).is_none_or(|(before, now)| now > before));
        let known = self.offset_by_titles(shop, frame.height)
            .or_else(|| self.offset_by_drag(shop, frame.height, forward?.travel_px?));
        let unanswered = self.unanswered();
        let Some(prev) = &mut self.pending_scroll else {
            return Ok(ScanMotion::Ready { moved: false });
        };
        let thumb = shop.scrollbar.thumb_y_norm;
        if let Some(from) = prev.returning_from && thumb.is_none_or(|y| y >= from) {
            return Ok(if unanswered { ScanMotion::Backtrack } else { ScanMotion::Settling });
        }
        // Rows look alike, so the picture can match the wrong one. A title that
        // was read before names its place.
        if let Some(at) = known.filter(|&at| prev.returning_from.is_none()
            && (at - self.scan_offset_px) * 100 > frame.height as i32 * 3)
        {
            self.scan_offset_px = at;
            self.pending_scroll = None;
            return Ok(ScanMotion::Ready { moved: true });
        }
        let delta = measure_strip_scroll(
            &prev.frame,
            frame,
            mapper,
            &ScrollTrackConfig::new(shop.scroll_strip),
        );
        let Some(delta) = delta else {
            let reached = known.filter(|&at| at >= 0 && (at - self.scan_offset_px).unsigned_abs() * 100 > frame.height * 3);
            if let Some(at) = reached.filter(|&at| at > self.scan_offset_px || prev.returning_from.is_some()) {
                let moved = at > self.scan_offset_px;
                self.scan_offset_px = at;
                self.pending_scroll = None;
                return Ok(if moved { ScanMotion::Ready { moved } } else { ScanMotion::Restored });
            }
            // The thumb can establish direction, never coverage. Keep the last
            // matched image until a reverse drag restores measurable overlap.
            if let Some((from, to)) = prev.thumb.zip(thumb) && to > from {
                prev.returning_from = Some(to);
                return Ok(ScanMotion::Backtrack);
            }
            return Err("skill scan cannot measure page overlap");
        };
        if delta.at_boundary && thumb.is_some() && thumb == prev.thumb {
            if prev.returning_from.is_some() {
                // The reverse drag landed exactly on our original page. Its
                // coverage is unchanged, so re-anchor and shorten the next move.
                self.pending_scroll = None;
                return Ok(ScanMotion::Restored);
            }
            if unanswered {
                self.pending_scroll = None;
                return Ok(ScanMotion::Restored);
            }
            return Ok(ScanMotion::Settling);
        }
        if delta.dy_px < 0 && prev.returning_from.is_some()
            && prev.thumb.zip(thumb).is_some_and(|(base, now)| now < base)
        {
            // We moved above the last page, into an already measured interval.
            // Rebind only to a known row. An unverified page must not replace it.
            let offset = self.scan_offset_px + delta.dy_px;
            if offset >= 0 && shop.cards.iter().any(|card| {
                let y = f64::from(offset) + card.card_y_norm * f64::from(frame.height);
                self.scanned.iter().any(|row| !row.offer.name_ocr.is_empty()
                    && (row.y_px - y).abs() <= f64::from(frame.height) * 0.015
                    && row.offer.name_ocr == card.name_ocr && row.offer.cost == card.cost)
            }) {
                self.scan_offset_px = offset;
                self.pending_scroll = None;
                return Ok(ScanMotion::Restored);
            }
        }
        if delta.at_boundary || delta.dy_px <= 0 {
            return Err("skill scan did not advance");
        }
        self.scan_offset_px += delta.dy_px;
        self.pending_scroll = None;
        Ok(ScanMotion::Ready { moved: true })
    }

    pub(in crate::vision_skill_shop) fn plan_from_scanned(
        &mut self,
        game: &CommittedSnapshot,
        shop: &ObservedSkillShop,
        cat: &GameCatalog,
        prefs: &SkillPrefConfig,
        track_ctx: &vision_plan::ShopContext,
    ) -> PlanOutcome {
        use ShopExitOutcome::*;
        // Without permission to skip, every row that can still be bought has to be read.
        let skip_unknown = prefs.skip_unknown_skills || self.one_by_one;
        if !skip_unknown
            && self.scanned.iter().any(|row| !row.offer.acquired && row.offer.name_ocr.is_empty())
        {
            return PlanOutcome::Exit(InsufficientEvidence);
        }
        let mut offers = Vec::with_capacity(self.scanned.len());
        let mut learned = Vec::new();
        for row in &self.scanned {
            let mut offer = row.offer.clone();
            if offer.acquired {
                if let Some(skill) = cat.acquired_title(&offer.name_ocr) {
                    learned.push(skill.id);
                    offer.name_ocr.clone_from(&skill.name);
                } else {
                    self.incomplete_inventory = true;
                    if skip_unknown {
                        continue;
                    }
                }
            } else if let Some(skill) = cat.find_skill_by_ocr(&offer.name_ocr, true) {
                if self.unprovable.contains(&skill.id) {
                    continue;
                }
                // The second ring is only offered once the first one is learned.
                let first = cat.ring(skill, '◎', '○').map(|s| s.id);
                learned.extend(first.filter(|id| !learned.contains(id)));
            } else if skip_unknown {
                if offer.buyable_now {
                    tracing::warn!(title = offer.name_ocr, cost = offer.cost, "A row for sale names no known skill");
                }
                continue;
            }
            offers.push(offer);
        }
        // Missing mandatory IDs and selectors still reach the solver unmodified.
        self.learned = (!self.incomplete_inventory).then_some(learned);
        // A previously unreadable row disappearing on the rescan is not
        // evidence that an alternative is the best legal purchase.
        if skip_unknown && (self.one_by_one || self.looked_again || !self.missing_quotes.is_empty()) {
            // Two scans could not read the price. The other rows still count.
            offers.retain(|o| !o.buyable_now || o.cost.is_some());
        } else if self.missing_quotes.iter().any(|name| {
            !offers.iter().any(|o| {
                o.buyable_now && o.cost.is_some() && normalize_skill_name(&o.name_ocr) == *name
            })
        }) {
            return PlanOutcome::Exit(InsufficientEvidence);
        }
        let plan = match vision_plan::plan_vision_offers_cached(
            self,
            game,
            shop,
            cat,
            &offers,
            prefs,
            track_ctx.clone(),
        ) {
            Ok(plan) => plan,
            Err(err) => {
                self.set_plan_summary(vision_plan::error_to_summary(&err));
                return PlanOutcome::Exit(match err {
                    SkillPlanningError::MissingVisualAptitude(_) => InsufficientEvidence,
                    _ => InvalidConfig,
                });
            }
        };
        if !plan.unread_price_offers.is_empty() {
            return self.retry_quote(&offers);
        }
        let cache = self
            .cached_vision_plan
            .as_ref()
            .expect("successful plan is cached");
        let summary = vision_plan::plan_to_summary(cache, &offers, cat);
        let wish = |id: u32| {
            let tier = cat.skill_by_id(id).and_then(|s| cat.wish_tier(prefs, s));
            (tier.unwrap_or(usize::MAX), prefs.place(id).unwrap_or(usize::MAX))
        };
        let next = summary.purchase_order.iter().map(|s| s.skill_id).min_by_key(|&id| wish(id)).filter(|_| self.one_by_one);
        self.target_quotes = summary
            .purchase_order
            .iter()
            .filter(|s| next.is_none_or(|id| id == s.skill_id))
            .map(|s| (s.skill_id, s.cost))
            .collect();
        self.set_plan_summary(summary);
        self.targets = self.scanned.iter().filter(|row| row.offer.buyable_now).filter_map(|row| {
            let id = cat.find_skill_by_ocr(&row.offer.name_ocr, true)?.id;
            self.target_quotes.contains_key(&id).then_some((id, Look { y: row.y_px, tries: 0 }))
        }).collect();
        if plan.selected_skill_ids.is_empty() {
            return PlanOutcome::Exit(
                if self.spent_this_visit > 0 {
                    Completed
                } else {
                    PermittedEmpty
                },
            );
        }
        let cost = self.target_quotes.values().copied().try_fold(0u32, u32::checked_add);
        let whole = self.target_quotes.len() == plan.selected_skill_ids.len() && cost == Some(plan.total_cost);
        if !(whole || self.one_by_one) || cost.is_none_or(|cost| cost == 0) {
            return PlanOutcome::Exit(InsufficientEvidence);
        }
        self.batch_opening_sp = shop.skill_pt;
        self.missing_quotes.clear();
        self.phase = ShopPhase::Staging;
        PlanOutcome::StagedTargets
    }

    fn retry_quote(&mut self, offers: &[ScannedSkillOffer]) -> PlanOutcome {
        if self.looked_again || !self.missing_quotes.is_empty() {
            return PlanOutcome::Exit(ShopExitOutcome::InsufficientEvidence);
        }
        self.missing_quotes = offers
            .iter()
            .filter(|o| o.buyable_now && o.cost.is_none())
            .map(|o| normalize_skill_name(&o.name_ocr))
            .collect();
        PlanOutcome::Rescan
    }
}

#[test]
fn a_known_drag_places_a_page_whose_titles_are_misread() {
    use crate::vision_skill_shop::{opt_tests::card, regressions::short_shop};
    let page = |rows: &[(&str, Option<u32>, f64)]| short_shop(738, rows.iter().map(|&(name, cost, y)| {
        let state = if cost.is_some() { SkillPlusState::Available } else { SkillPlusState::Acquired };
        let mut c = card(name, cost, state);
        c.card_y_norm = y / 1280.0;
        c
    }).collect());
    let mut ctrl = VisionSkillShopController::default();
    // Two pictures of a real list, 219 px apart after a drag of 262 px.
    let mut first = page(&[("Shadow Break", None, 567.0), ("飞扑", Some(160), 745.0), ("冲刺（一", Some(180), 926.0)]);
    first.scrollbar.at_top = true;
    ctrl.upsert_visible(&first, 1280, None).unwrap();
    let at = |rows: &[(&str, Option<u32>, f64)], travel| ctrl.offset_by_drag(&page(rows), 1280, travel);
    let moved = [("", Some(160), 526.0), ("冲刺一（", Some(180), 707.0), ("win", Some(140), 889.0)];
    assert_eq!(at(&moved, 262), Some(219));
    assert_eq!(at(&moved, 131), None, "another drag");
    assert_eq!(at(&[("", Some(160), 526.0), ("冲刺一（", Some(150), 707.0)], 262), None, "another price");
    assert_eq!(at(&[("", None, 526.0)], 262), None, "another state");
}

#[test]
fn titles_place_a_page_the_repeating_rows_cannot() {
    use crate::vision_skill_shop::{opt_tests::card, regressions::short_shop};
    // Measured on a real list: rows 182 px apart, one drag of 262 px.
    let page = |rows: &[(&str, u32, f64)]| short_shop(2067, rows.iter().map(|&(name, cost, y)| {
        let mut c = card(name, Some(cost), SkillPlusState::Available);
        c.card_y_norm = y / 1280.0;
        c
    }).collect());
    let mut ctrl = VisionSkillShopController::default();
    let mut first = page(&[("胜利者", 180, 599.0), ("逆时针○", 54, 781.0), ("中山赛场○", 81, 963.0)]);
    first.scrollbar.at_top = true;
    ctrl.upsert_visible(&first, 1280, None).unwrap();
    let at = |rows: &[(&str, u32, f64)]| ctrl.offset_by_titles(&page(rows), 1280);
    assert_eq!(at(&[("逆时针○", 54, 519.0), ("中山赛场○", 81, 701.0), ("大井赛场○", 81, 883.0)]), Some(262));
    assert_eq!(at(&[("", 54, 519.0), ("中山赛场○", 81, 701.0)]), Some(262));
    assert_eq!(at(&[("大井赛场○", 81, 701.0)]), None, "no shared row");
    assert_eq!(at(&[("逆时针○", 54, 519.0), ("中山赛场○", 81, 883.0)]), None, "rows disagree");
    assert_eq!(at(&[("逆时针○", 63, 519.0)]), None, "another price");
}

#[test]
fn a_known_title_outranks_a_picture_that_matches_the_wrong_row() {
    use crate::vision_skill_shop::{opt_tests::card, regressions::short_shop};
    // Every row looks the same, so 219 px also looks like 37 or -145.
    let list = |id: u64, shift: usize| {
        let mut bytes = Vec::with_capacity(720 * 1280 * 4);
        for y in 0..1280 {
            let v = if (y + shift) % 182 < 20 { 40 } else { 230 };
            bytes.extend([v, v, v, 255].repeat(720));
        }
        Frame { frame_id: id, width: 720, height: 1280, captured_at_ms: 0,
            format: uma_core::PixelFormat::Rgba8, bytes: bytes.into() }
    };
    let page = |rows: &[(&str, u32, f64)]| {
        let mut shop = short_shop(518, rows.iter().map(|&(name, cost, y)| {
            let mut c = card(name, Some(cost), SkillPlusState::Available);
            c.card_y_norm = y / 1280.0;
            c
        }).collect());
        shop.scrollbar.at_top = rows.len() > 1;
        shop
    };
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let place = |title: &str| {
        let mut ctrl = VisionSkillShopController::default();
        ctrl.upsert_visible(&page(&[("中距离直线○", 100, 692.0), ("长距离直线◎", 77, 874.0)]), 1280, None).unwrap();
        ctrl.pending_scroll = Some(ScanAnchor { frame: list(1, 0), thumb: None, returning_from: None, travel_px: None });
        let moved = matches!(ctrl.eval_scroll(&list(2, 219), &mapper, &page(&[(title, 77, 655.0)])),
            Ok(ScanMotion::Ready { moved: true }));
        moved.then_some(ctrl.scan_offset_px)
    };
    assert_eq!(place("长距离直线◎"), Some(219));
    assert_ne!(place("另一个技能"), Some(219), "the picture alone");
}
