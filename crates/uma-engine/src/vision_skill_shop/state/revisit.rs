//! Go straight to rows whose place in the list is known: to put them in the cart,
//! or to read them once more. Both work on the scanned list, so the whole list is
//! read only once per visit.
use super::*;
use super::scan::{offer_on, row_tolerance};
use uma_brain::SkillShopVisit;

/// A row is brought into view at two heights before it is given up.
const MAX_TRIES: u8 = 2;

#[derive(Clone, Copy, Debug)]
pub(in crate::vision_skill_shop) struct Look {
    pub y: f64,
    pub tries: u8,
}

pub(in crate::vision_skill_shop) fn fits_one_page(shop: &ObservedSkillShop) -> bool {
    shop.scrollbar.at_top && shop.scrollbar.at_bottom
}

/// Which row to go to next. A row in view comes first. Otherwise the list goes to the
/// end that has the nearer last row, taking the rows on the way, and then once to the
/// other end. The nearest row each time would send it back and forth.
fn next_row(view: ListView, offset: i32, rows: impl Iterator<Item = f64> + Clone) -> Option<usize> {
    let at = f64::from(offset);
    let middle = at + view.middle();
    let far = |up: bool| rows.clone().map(|y| if up { middle - y } else { y - middle }).fold(0.0, f64::max);
    let (above, below) = (far(true), far(false));
    let up = below == 0.0 || above > 0.0 && above <= below;
    rows.enumerate().min_by(|(_, a), (_, b)| {
        let order = |y: f64| (!view.clear(y - at), (y < middle) != up, (y - middle).abs());
        let (a, b) = (order(*a), order(*b));
        (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
    }).map(|(i, _)| i)
}

impl VisionSkillShopController {
    /// Where the page stands after a jump. The titles tell. Without them the row
    /// grid does, and the length of the drag is the last resort: a touch still
    /// needs the right title and price on the page.
    pub(in crate::vision_skill_shop) fn place_page(&mut self, shop: &ObservedSkillShop, height: u32) -> bool {
        let jump = self.jump.take();
        let found = self.offset_by_titles(shop, height)
            .or_else(|| self.offset_by_drag(shop, height, jump.as_ref()?.0));
        let (_, shift) = jump.unwrap_or_default();
        let end = self.list_end_px.max(self.scan_offset_px);
        self.scan_offset_px = found.unwrap_or(match shop.scrollbar {
            bar if bar.at_top => 0,
            bar if bar.at_bottom => end,
            _ => (self.scan_offset_px + shift).clamp(0, end),
        });
        found.is_some()
    }

    fn seek_row(&mut self, shop: &ObservedSkillShop, height: u32, y: f64, reason: &str) -> Option<ActionIntent> {
        let at = self.scan_offset_px;
        let pull = ListView::new(shop, height)?.seek(y - f64::from(at), (at, (self.list_end_px - at).max(0)), reason)?;
        self.jump = Some((pull.travel, pull.shift));
        Some(pull.intent)
    }

    /// A darkened row can still be placed against the scanned list. A predicted
    /// drag distance alone cannot prove which row carries a minus button.
    pub(in crate::vision_skill_shop) fn quoted_row_at(
        &self, id: u32, shop: &ObservedSkillShop, height: u32, card_y: f64, catalog: &GameCatalog,
    ) -> bool {
        let Some(look) = self.targets.get(&id) else { return false };
        let neighbors = shop.cards.iter().filter(|c| {
            c.card_y_norm != card_y && super::super::visit::card_title_trusted(c, Some(catalog))
        });
        self.offset_from_rows(neighbors, height).is_some_and(|offset| {
            (look.y - f64::from(offset) - card_y * f64::from(height)).abs() <= row_tolerance(height)
        })
    }

    /// Stay with the dispatched quote. An unread plus in view may be brought to
    /// a different height once. Never retry the touch merely because we scrolled.
    pub(in crate::vision_skill_shop) fn seek_outstanding(
        &mut self, shop: &ObservedSkillShop, view: ListView, id: u32,
    ) -> Option<ActionIntent> {
        let look = self.targets.get(&id)?;
        let y = look.y;
        let in_view = view.clear(y - f64::from(self.scan_offset_px));
        // A scan that fit on one page has no alternative height. On a longer
        // list even a small shift can obscure the title without hiding the row.
        if self.list_end_px == 0 || in_view && (look.tries > 0 || !self.unanswered() || self.unspent_sp() != shop.skill_pt) {
            return None;
        }
        let intent = self.seek_row(shop, view.screen, y, TO_TARGET)?;
        if in_view {
            self.targets.get_mut(&id)?.tries += 1;
        }
        Some(intent)
    }

    /// The drag that shows the next skill still missing in the cart, or the
    /// skill that was in view without being recognised.
    pub(in crate::vision_skill_shop) fn seek_target(
        &mut self, shop: &ObservedSkillShop, height: u32, view: ListView,
    ) -> Result<ActionIntent, u32> {
        let at = f64::from(self.scan_offset_px);
        let staged = &self.staged;
        let open = self.targets.iter().filter(|(id, _)| !staged.contains_key(id));
        let next = next_row(view, self.scan_offset_px, open.map(|(_, look)| look.y));
        let (&id, look) = next.and_then(|i| self.targets.iter_mut().filter(|(id, _)| !staged.contains_key(id)).nth(i))
            .expect("every planned skill has a row");
        if view.clear(look.y - at) {
            look.tries += 1;
            if look.tries > MAX_TRIES {
                return Err(id);
            }
        }
        let y = look.y;
        self.seek_row(shop, height, y, TO_TARGET).ok_or(id)
    }

    /// The plan after the payment offers this skill again.
    pub(in crate::vision_skill_shop) fn leave_out(&mut self, id: u32) {
        if self.one_by_one {
            return; // `go_on_alone` gives up the only target.
        }
        self.target_quotes.remove(&id);
        self.left_out.extend(self.targets.remove(&id).map(|look| look.y));
    }

    /// Rows whose title, or a price that matters, stayed unread. A row for
    /// sale whose title names no skill gets one more look.
    pub(in crate::vision_skill_shop) fn unread_rows(
        &self, cat: &GameCatalog, prefs: &SkillPrefConfig, visit: SkillShopVisit,
    ) -> Vec<Look> {
        self.scanned.iter().filter_map(|row| {
            let offer = &row.offer;
            let title = offer.name_ocr.as_str();
            let look = |tries| Some(Look { y: row.y_px, tries });
            if title.is_empty() {
                // What is learned already only counts once the career is over.
                return if visit.post_career || !offer.acquired { look(0) } else { None };
            }
            let misread = !offer.acquired && cat.exact_skill_peers(title).is_empty() && cat.find_skill_by_ocr(title, true).is_none();
            if misread {
                return look(MAX_TRIES - 1);
            }
            let unpriced = offer.buyable_now && offer.cost.is_none() && cat.price_matters(title, prefs, visit);
            if unpriced { look(0) } else { None }
        }).collect()
    }

    pub(in crate::vision_skill_shop) fn begin_looks(&mut self, rows: Vec<Look>) {
        self.looked_again = !rows.is_empty();
        self.looks = rows;
        self.phase = ShopPhase::Rereading;
    }

    /// Read the wanted rows on a page that no scan has counted yet.
    pub(in crate::vision_skill_shop) fn read_looks(&mut self, shop: &ObservedSkillShop, height: u32, cat: &GameCatalog) {
        let placed = self.place_page(shop, height);
        let Some(view) = ListView::new(shop, height) else { return };
        let at = f64::from(self.scan_offset_px);
        let tolerance = row_tolerance(height);
        for look in self.looks.iter_mut().filter(|look| view.clear(look.y - at)) {
            look.tries += 1;
            let card = shop.cards.iter().filter(|_| placed)
                .find(|c| (c.card_y_norm * f64::from(height) + at - look.y).abs() <= tolerance);
            if let Some((card, row)) = card.zip(self.scanned.iter_mut().find(|r| r.y_px == look.y)) {
                row.read(offer_on(card, Some(cat)), Some(cat));
            }
        }
        let rows = &self.scanned;
        self.looks.retain(|look| look.tries < MAX_TRIES && !rows.iter().any(|r| r.y_px == look.y && r.settled()));
    }

    /// The drag to the next row that is still to be read. None when all are done.
    pub(in crate::vision_skill_shop) fn next_look(&mut self, shop: &ObservedSkillShop, height: u32) -> Option<ActionIntent> {
        let view = ListView::new(shop, height)?;
        while let Some(next) = next_row(view, self.scan_offset_px, self.looks.iter().map(|look| look.y)) {
            if let Some(intent) = self.seek_row(shop, height, self.looks[next].y, REREAD) {
                return Some(intent);
            }
            self.looks.swap_remove(next);
        }
        None
    }

    /// The page and the order of the list stay as they were after a payment (five of
    /// five recorded ones). A bought row shows the next ring or that the skill is
    /// learned, and a gold skill gets cheaper once its white one is paid. Only those
    /// rows are read again.
    pub(in crate::vision_skill_shop) fn settle_bought_rows(
        &mut self, cat: &GameCatalog, prefs: &SkillPrefConfig, visit: SkillShopVisit, usable: u32,
    ) -> Vec<Look> {
        let mut looks: Vec<f64> = std::mem::take(&mut self.left_out);
        for (&id, &paid) in &self.staged {
            let Some(bought) = cat.skill_by_id(id) else { continue };
            let upgrade = cat.min_unlocked_followup_cost(id, paid, prefs, visit).is_some_and(|cost| cost <= usable);
            for row in &mut self.scanned {
                let Some(skill) = cat.find_skill_by_ocr(&row.offer.name_ocr, true) else { continue };
                if upgrade && (skill.id == id || bought.group_id > 0 && skill.group_id == bought.group_id) {
                    looks.push(row.y_px);
                } else if skill.id == id {
                    row.learn(&bought.name);
                }
            }
        }
        for row in self.scanned.iter_mut().filter(|r| looks.contains(&r.y_px)) {
            row.forget();
        }
        looks.into_iter().map(|y| Look { y, tries: 0 }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::StageRect;

    /// The rows bought in the career of 24 December. The list turned nine times for them.
    #[test]
    fn rows_on_both_sides_take_one_turn() {
        let view = ListView { list: StageRect { x: 24, y: 468, width: 672, height: 556 }, screen: 1280 };
        for start in [0, 900, 2_000, 3_600, 7_000] {
            let mut rows: Vec<f64> = (0..40).map(|i| 560.0 + 182.0 * f64::from(i)).filter(|y| y % 3.0 != 0.0).collect();
            let (mut offset, mut turns, mut last) = (start, 0, 0);
            // What is in view is read before the list moves.
            rows.retain(|y| !view.clear(y - f64::from(start)));
            while let Some(i) = next_row(view, offset, rows.iter().copied()) {
                let step = view.seek(rows[i] - f64::from(offset), (offset, 8_000 - offset), "").map_or(0, |pull| pull.shift);
                if step.signum() * last < 0 {
                    turns += 1;
                }
                last = if step == 0 { last } else { step.signum() };
                offset += step;
                rows.retain(|y| !view.clear(y - f64::from(offset)));
            }
            assert!(turns <= 1, "{turns} turns from {start}");
        }
    }
}
