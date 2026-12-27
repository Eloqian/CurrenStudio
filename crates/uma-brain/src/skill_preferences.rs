use crate::skill_dp::{SkillOption, SkillPlanningError, SkillSnapshot};
use crate::skill_match::precedes;
use crate::{GameCatalog, SkillShopVisit};
use std::collections::{BTreeMap, BTreeSet};
use uma_core::{SkillBuyRule, SkillLeftoverRule, SkillPrefConfig};
use uma_core::config_parity::StagedSkillBudget;

const TIER_WEIGHT_STEP: i64 = 10_000;
const PRIORITY_WEIGHT_STEP: i64 = 2_500;
/// The tiers of a visit that follows the player's list. Must-buy skills come first, then
/// priority 3, 2 and 1. A wished `◎` whose `○` is wished as well follows.
const SECOND_RING: usize = 4;
/// Skills to buy only after the career.
const END_ONLY: usize = 5;
/// Cures for harmful skills.
const CURE: usize = 6;
/// The ticked types in their order, then the others that fit.
const TYPES: usize = 7;
/// The place of what the player gave none.
const LAST: usize = usize::MAX;

fn priority_bonus(level: i8) -> i64 {
    i64::from(level.max(-4)) * PRIORITY_WEIGHT_STEP
}

/// Observed traits aggregated across every unlearned step of a quoted option.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PurchaseTraits {
    pub double_circle: bool,
    pub inherited_unique: bool,
    pub max_discount: bool,
}

impl PurchaseTraits {
    pub(crate) fn include(&mut self, step: Self) {
        self.double_circle |= step.double_circle;
        self.inherited_unique |= step.inherited_unique;
        self.max_discount &= step.max_discount;
    }
}

/// The tier of a preferred skill and its place there. The least comes first.
type Wish = (usize, usize);
/// By final skill. One entry per preferred skill that the option brings.
type Wishes = BTreeMap<u32, Vec<Wish>>;

#[derive(Default)]
pub(crate) struct SkillConstraints {
    forbidden_options: BTreeSet<usize>,
    tier_bonuses: BTreeMap<u32, i64>,
    wishes: Wishes,
    /// `wishes` as indexes for the solver.
    tier_ranks: BTreeMap<u32, Vec<usize>>,
    curated_tier_count: usize,
}

fn active_stage(
    stages: &[StagedSkillBudget],
    turn: Option<u16>,
) -> Result<Option<&StagedSkillBudget>, SkillPlanningError> {
    for (idx, a) in stages.iter().enumerate() {
        if a.min_turn > a.max_turn {
            return Err(SkillPlanningError::Invalid(
                "staged skill budget min_turn exceeds max_turn",
            ));
        }
        for b in &stages[idx + 1..] {
            if b.min_turn > b.max_turn {
                return Err(SkillPlanningError::Invalid(
                    "staged skill budget min_turn exceeds max_turn",
                ));
            }
            if a.min_turn <= b.max_turn && b.min_turn <= a.max_turn {
                return Err(SkillPlanningError::Invalid(
                    "overlapping staged skill budgets",
                ));
            }
        }
    }
    Ok(turn.and_then(|t| {
        stages
            .iter()
            .find(|s| (s.min_turn..=s.max_turn).contains(&t))
    }))
}

fn ranked_skills(
    tiers: &[Vec<u32>],
) -> (BTreeSet<u32>, BTreeMap<u32, i64>, Wishes) {
    let mut allowed = BTreeSet::new();
    let mut tier_bonuses = BTreeMap::new();
    let mut wishes = BTreeMap::new();
    let total = tiers.len();
    for (idx, tier) in tiers.iter().enumerate() {
        let bonus = i64::try_from(total - idx)
            .unwrap_or(1)
            .saturating_mul(TIER_WEIGHT_STEP);
        for &id in tier {
            allowed.insert(id);
            tier_bonuses.entry(id).or_insert(bonus);
            wishes.entry(id).or_insert_with(|| vec![(idx, LAST)]);
        }
    }

    (allowed, tier_bonuses, wishes)
}

/// Every skill an option teaches: the steps to it, and the white skill in the price of a
/// gold one.
fn taught(catalog: &GameCatalog, opt: &SkillOption) -> Vec<u32> {
    let mut ids: Vec<_> = opt.purchase_path.iter().map(|step| step.skill_id).collect();
    if let Some(white) = catalog.bundled_white_skill(opt.final_skill_id)
        && !opt.replaces_skill_ids.contains(&white.id) && !ids.contains(&white.id)
    {
        ids.push(white.id);
    }
    ids
}

impl SkillConstraints {
    fn build(
        catalog: &GameCatalog,
        snapshot: &SkillSnapshot,
        prefs: &SkillPrefConfig,
        visit: SkillShopVisit,
    ) -> Result<(Self, u32), SkillPlanningError> {
        let stage = active_stage(&prefs.staged_budgets, visit.turn)?;
        if snapshot.skill_pt < prefs.min_pt_to_buy {
            return Err(SkillPlanningError::BelowMinimum);
        }
        let banned: BTreeSet<_> = prefs.banned_skill_ids.iter().copied().collect();
        let mut forbidden_options = BTreeSet::new();
        for (i, opt) in snapshot.options.iter().enumerate() {
            let t = opt.traits;
            // An inherited unique stays out of a mix nobody chose. A named one was chosen.
            let named = prefs.names(opt.final_skill_id);
            let too_early = !visit.post_career && prefs.wish_rank(opt.final_skill_id).is_none()
                && taught(catalog, opt).iter().any(|id| prefs.end_only().contains(id));
            if (prefs.avoid_double_circle && t.double_circle)
                || (t.inherited_unique && !named)
                || (prefs.max_discount_only && !t.max_discount)
                || too_early
                || opt
                    .purchase_path
                    .iter()
                    .any(|step| banned.contains(&step.skill_id))
            {
                forbidden_options.insert(i);
            }
        }

        let mut tier_bonuses = BTreeMap::new();
        let mut wishes = BTreeMap::new();
        let mut curated_tier_count = 0;
        let mut budget = snapshot.skill_pt;
        if let Some(stage) = stage {
            budget = snapshot
                .skill_pt
                .saturating_sub(stage.reserve_pt)
                .min(stage.max_spend_pt.unwrap_or(u32::MAX));
            if !stage.allowed_skill_tiers.is_empty() {
                // The must-buy skills lead every stage.
                let tiers: Vec<_> = std::iter::once(prefs.must_buy().to_vec())
                    .chain(stage.allowed_skill_tiers.iter().cloned()).collect();
                curated_tier_count = tiers.len();
                let (allowed_ids, bonuses, listed) = ranked_skills(&tiers);
                tier_bonuses = bonuses;
                wishes = listed;
                if !stage.allow_fallback_skills {
                    for (i, opt) in snapshot.options.iter().enumerate() {
                        if !allowed_ids.contains(&opt.final_skill_id) {
                            forbidden_options.insert(i);
                        }
                    }
                }
            }
        }
        for (&id, &level) in &prefs.skill_priorities {
            // The tiers of `prefer_list` stand for the wishes.
            if level > 0 {
                continue;
            }
            let bonus = priority_bonus(level);
            tier_bonuses
                .entry(id)
                .and_modify(|cur| *cur = cur.saturating_add(bonus))
                .or_insert(bonus);
        }

        Ok((
            Self {
                forbidden_options,
                tier_bonuses,
                wishes,
                tier_ranks: BTreeMap::new(),
                curated_tier_count,
            },
            budget,
        ))
    }

    pub(crate) fn allows(&self, idx: usize) -> bool {
        !self.forbidden_options.contains(&idx)
    }
    pub(crate) fn tier_bonus(&self, skill_id: u32) -> i64 {
        self.tier_bonuses.get(&skill_id).copied().unwrap_or(0)
    }
    pub(crate) fn tier_ranks(&self, skill_id: u32) -> &[usize] {
        self.tier_ranks.get(&skill_id).map_or(&[], Vec::as_slice)
    }
    pub(crate) fn curated_tier_count(&self) -> usize {
        self.curated_tier_count
    }
}

impl GameCatalog {
    /// The tier a skill is wished in. The gold version of a wished skill is wished
    /// like it, unless it has an entry of its own. A `◎` adds little to the factor its
    /// `○` already gives, so beside a wished `○` it comes after every other wish, unless
    /// the player gave it a place.
    pub fn wish_tier(&self, prefs: &SkillPrefConfig, skill: &crate::CatalogSkill) -> Option<usize> {
        if let Some(rank) = prefs.wish_rank(skill.id) {
            let beside_first = || self.ring(skill, '◎', '○').is_some_and(|first| prefs.wish_rank(first.id).is_some());
            let second = rank > 0 && prefs.place(skill.id).is_none() && beside_first();
            return Some(if second { SECOND_RING } else { rank });
        }
        self.whites_it_stands_for(prefs, skill).filter_map(|white| prefs.wish_rank(white)).min()
    }

    /// The white skills of a gold one that has no entry of its own.
    fn whites_it_stands_for(&self, prefs: &SkillPrefConfig, skill: &crate::CatalogSkill) -> impl Iterator<Item = u32> {
        let open = skill.rarity == 2 && ![&prefs.banned_skill_ids, &prefs.end_only_skill_ids].iter().any(|ids| ids.contains(&skill.id))
            && !prefs.skill_priorities.contains_key(&skill.id);
        self.skills.values().filter(move |white| open && precedes(white, skill)).map(|white| white.id)
    }

    /// The place, from `END_ONLY` on, of a skill nobody wished for during the career. A
    /// `◎` only improves the factor of its `○`, so it has no place beside a named or an
    /// unnamed one and offers its own gain.
    fn end_tier(&self, prefs: &SkillPrefConfig, skill: &crate::CatalogSkill, scored: &dyn Fn(u32) -> bool) -> Option<usize> {
        let first = self.ring(skill, '◎', '○');
        let named = prefs.names(skill.id) || self.whites_it_stands_for(prefs, skill).any(|white| prefs.names(white));
        if named {
            let own_place = prefs.place(skill.id).is_some();
            return (own_place || first.is_none_or(|first| !prefs.names(first.id))).then_some(END_ONLY);
        }
        let unwanted = prefs.skill_priorities.get(&skill.id).is_some_and(|&level| level < 0);
        let by_value = prefs.leftover_rule == SkillLeftoverRule::BestValue;
        if by_value || first.is_some() || unwanted || !scored(skill.id) {
            return None;
        }
        self.type_tier(&prefs.skill_types, skill.id).map(|tier| TYPES + tier)
    }

    /// Only acquired rows can use display truncation. A prefix never authorizes a purchase.
    pub fn acquired_title(&self, label: &str) -> Option<&crate::CatalogSkill> {
        if !self.exact_skill_peers(label).is_empty() {
            return self.find_skill_by_ocr(label, false);
        }
        let raw = label.trim();
        let stem = raw.strip_suffix("...").or_else(|| raw.strip_suffix("．．．"))
            .or_else(|| raw.strip_suffix(['…', '⋯']))?;
        let key = crate::normalize_skill_name(stem.trim_end_matches(['…', '⋯']));
        if key.chars().count() < 4 {
            return None;
        }
        let mut matches = self.skills.values().filter(|s| {
            let name = crate::normalize_skill_name(&s.name);
            name.len() > key.len() && name.starts_with(&key)
        });
        let only = matches.next()?;
        matches.next().is_none().then_some(only)
    }
}

pub(crate) fn shop_preferences(
    prefs: &SkillPrefConfig,
    post: bool,
    purple: &[u32],
    turn: Option<u16>,
) -> SkillPrefConfig {
    let mut out = prefs.clone();
    if post {
        out.max_discount_only = false;
    }
    if !purple.is_empty()
        && let Some(stage) = out.staged_budgets.iter_mut()
            .find(|s| turn.is_some_and(|t| (s.min_turn..=s.max_turn).contains(&t)))
        && !stage.allowed_skill_tiers.is_empty()
    {
        stage.allowed_skill_tiers.insert(0, purple.to_vec());
    }
    out
}

impl SkillConstraints {
    /// A cure is the first preference even without a scheduled budget. Preserve
    /// all exclusions and required groups and keep ordinary options eligible.
    pub(crate) fn for_shop(
        catalog: &GameCatalog, snapshot: &SkillSnapshot, prefs: &SkillPrefConfig, visit: SkillShopVisit, purple: &[u32],
        scored: &dyn Fn(u32) -> bool,
    ) -> Result<(Self, u32), SkillPlanningError> {
        let (mut rules, budget) = Self::build(catalog, snapshot, prefs, visit)?;
        let staged = rules.curated_tier_count > 0;
        let mut cure = rules.curated_tier_count;
        if prefs.buy_rule == SkillBuyRule::ConfiguredOnly {
            cure += CURE;
            rules.prefer_list(catalog, snapshot, prefs, visit, scored);
        }
        if !purple.is_empty() && !staged {
            for &id in purple {
                rules.wishes.entry(id).or_insert_with(|| vec![(cure, LAST)]);
                *rules.tier_bonuses.entry(id).or_default() += TIER_WEIGHT_STEP;
            }
        }
        rules.count_wishes();
        Ok((rules, budget))
    }

    /// Gives the solver one count for each different wish.
    fn count_wishes(&mut self) {
        let kinds: BTreeSet<Wish> = self.wishes.values().flatten().copied().collect();
        self.curated_tier_count = kinds.len();
        self.tier_ranks = self.wishes.iter()
            .map(|(&id, wishes)| (id, wishes.iter().map(|wish| kinds.range(..wish).count()).collect()))
            .collect();
    }

    /// The solver compares the number of skills per tier before any value, so a
    /// lower priority never displaces a higher one. Skills with a place are compared one by
    /// one inside their tier, before the rest of it. A wished `○` on the way to a
    /// wished `◎` counts as well, and so does the white skill in the price of a gold
    /// one, each in its own tier. Otherwise the lesser skill alone would look just as
    /// good. After the career points that buy no wish are lost with it, so the types of
    /// the other skills follow and what fits none of them comes last. When the player left
    /// that to the solver, all the other skills compare by value alone. A `◎` beside its
    /// wished `○` then has only its own gain to offer.
    fn prefer_list(
        &mut self, catalog: &GameCatalog, snapshot: &SkillSnapshot, prefs: &SkillPrefConfig, visit: SkillShopVisit,
        scored: &dyn Fn(u32) -> bool,
    ) {
        let first = self.curated_tier_count;
        let staged = std::mem::take(&mut self.wishes);
        let rank = |id: u32| {
            staged.get(&id).map(|wishes| wishes[0]).or_else(|| {
                let skill = catalog.skill_by_id(id)?;
                let tier = match catalog.wish_tier(prefs, skill) {
                    Some(SECOND_RING) if visit.post_career => None,
                    None if visit.post_career => catalog.end_tier(prefs, skill, scored),
                    tier => tier,
                };
                tier.map(|tier| (first + tier, prefs.place(id).unwrap_or(LAST)))
            })
        };
        for (i, opt) in snapshot.options.iter().enumerate() {
            let id = opt.final_skill_id;
            if rank(id).is_none() && !visit.post_career {
                self.forbidden_options.insert(i);
            }
            let taught = taught(catalog, opt);
            // Nobody chose this gold skill, so it does not bring a banned white one along.
            if visit.post_career && !prefs.names(id) && taught.iter().any(|id| prefs.banned_skill_ids.contains(id)) {
                self.forbidden_options.insert(i);
            }
            let wishes: Vec<_> = taught.into_iter().filter_map(rank).collect();
            if !wishes.is_empty() {
                self.wishes.insert(id, wishes);
            }
        }
    }
}
