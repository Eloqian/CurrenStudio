//! One list row seen on several pages. Overlapping pages give each row two or
//! three readings, so a single misread is outvoted instead of ending the visit.
use uma_brain::{CatalogSkill, GameCatalog, ScannedSkillOffer, normalize_skill_name};

/// Readings of one value. Only a clear majority counts as read.
#[derive(Clone, Debug)]
struct Votes<T>(Vec<(T, u8)>);

impl<T> Default for Votes<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Clone + PartialEq> Votes<T> {
    fn add(&mut self, value: T) {
        match self.0.iter_mut().find(|(v, _)| *v == value) {
            Some((_, n)) => *n = n.saturating_add(1),
            None => self.0.push((value, 1)),
        }
    }

    fn winner(&self) -> Option<T> {
        let most = self.0.iter().map(|&(_, n)| n).max()?;
        let mut top = self.0.iter().filter(|&&(_, n)| n == most);
        let first = top.next()?;
        top.next().is_none().then(|| first.0.clone())
    }
}

#[derive(Clone, Debug)]
pub(in crate::vision_skill_shop) struct ScannedCardRecord {
    pub(in crate::vision_skill_shop) offer: ScannedSkillOffer,
    pub(super) y_px: f64,
    titles: Votes<String>,
    costs: Votes<u32>,
    discounts: Votes<u8>,
    /// Acquired, buyable.
    buttons: Votes<(bool, bool)>,
}

fn resolve<'a>(cat: &'a GameCatalog, title: &str, acquired: bool) -> Option<&'a CatalogSkill> {
    if acquired { cat.acquired_title(title) } else { cat.find_skill_by_ocr(title, true) }
}

impl ScannedCardRecord {
    pub(super) fn new(offer: ScannedSkillOffer, y_px: f64, cat: Option<&GameCatalog>) -> Self {
        let mut row = Self {
            offer: offer.clone(), y_px, titles: Default::default(), costs: Default::default(),
            discounts: Default::default(), buttons: Default::default(),
        };
        row.read(offer, cat);
        row
    }

    /// Text missing from one page does not erase what another page showed.
    pub(super) fn read(&mut self, seen: ScannedSkillOffer, cat: Option<&GameCatalog>) {
        self.buttons.add((seen.acquired, seen.buyable_now));
        seen.cost.into_iter().for_each(|v| self.costs.add(v));
        seen.hint_discount_pct.into_iter().for_each(|v| self.discounts.add(v));
        if !seen.name_ocr.is_empty() {
            self.titles.add(seen.name_ocr);
        }
        self.offer.cost = self.costs.winner();
        self.offer.hint_discount_pct = self.discounts.winner();
        let buttons = self.buttons.winner();
        (self.offer.acquired, self.offer.buyable_now) = buttons.unwrap_or_default();
        // Without a settled button nobody knows whether the row is for sale.
        self.offer.name_ocr = buttons.and_then(|(acquired, _)| self.title(cat, acquired)).unwrap_or_default();
    }

    /// The payment changed this row, so its earlier readings are void.
    pub(super) fn forget(&mut self) {
        let offer = ScannedSkillOffer {
            name_ocr: String::new(), cost: None, hint_discount_pct: None, acquired: false, buyable_now: false,
        };
        *self = Self {
            offer, y_px: self.y_px, titles: Default::default(), costs: Default::default(),
            discounts: Default::default(), buttons: Default::default(),
        };
    }

    pub(super) fn learn(&mut self, name: &str) {
        self.forget();
        self.titles.add(name.into());
        self.buttons.add((true, false));
        (self.offer.name_ocr, self.offer.acquired) = (name.into(), true);
    }

    /// Nothing more to learn from another look.
    pub(super) fn settled(&self) -> bool {
        !self.offer.name_ocr.is_empty() && (self.offer.acquired || self.offer.cost.is_some())
    }

    /// Titles that name a skill beat titles that name none. Two different
    /// skills need a majority.
    fn title(&self, cat: Option<&GameCatalog>, acquired: bool) -> Option<String> {
        let mut skills = Votes::default();
        for (title, n) in &self.titles.0 {
            if let Some(skill) = cat.and_then(|cat| resolve(cat, title, acquired)) {
                (0..*n).for_each(|_| skills.add(skill.id));
            }
        }
        if skills.0.is_empty() {
            return self.titles.winner();
        }
        let skill = cat?.skill_by_id(skills.winner()?)?;
        let printed = normalize_skill_name(&skill.name);
        let mut names = self.titles.0.iter().map(|(title, _)| title)
            .filter(|title| resolve(cat.expect("resolved above"), title, acquired).is_some_and(|s| s.id == skill.id));
        let first = names.clone().next()?;
        Some(names.find(|t| normalize_skill_name(t) == printed).unwrap_or(first).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision_skill_shop::opt_tests::opt_catalog;

    fn seen(name: &str, cost: Option<u32>) -> ScannedSkillOffer {
        ScannedSkillOffer { name_ocr: name.into(), cost, hint_discount_pct: None, acquired: false, buyable_now: true }
    }

    #[test]
    fn a_misread_title_or_price_is_outvoted_and_a_tie_stays_unknown() {
        let cat = opt_catalog();
        // The first glyph is lost once, as on a real career: 一心向前 / 心向前.
        for names in [["牌较量", "王牌较量"], ["王牌较量", "牌较量"]] {
            let mut row = ScannedCardRecord::new(seen(names[0], Some(360)), 0.0, Some(&cat));
            row.read(seen(names[1], None), Some(&cat));
            assert_eq!((row.offer.name_ocr.as_str(), row.offer.cost), ("王牌较量", Some(360)));
        }
        let mut row = ScannedCardRecord::new(seen("王牌较量", Some(360)), 0.0, Some(&cat));
        row.read(seen("短途齿轮", Some(300)), Some(&cat));
        assert_eq!((row.offer.name_ocr.as_str(), row.offer.cost), ("", None), "two skills, one reading each");
        row.read(seen("王牌较量", Some(360)), Some(&cat));
        assert_eq!((row.offer.name_ocr.as_str(), row.offer.cost), ("王牌较量", Some(360)));
        row.read(ScannedSkillOffer { acquired: true, buyable_now: false, ..seen("", None) }, Some(&cat));
        assert!(row.offer.buyable_now, "three pages against one");
    }
}
