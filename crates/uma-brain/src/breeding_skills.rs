//! Factor-utility planning over the currently quoted skill portfolio.
use crate::{BreederContext, BreederError, BreederOption, BreederPriors, GameCatalog, MissingAptitudePolicy, SkillPlanningError, ScannedSkillOffer, VisionSkillPlan};
use crate::skill_match::{actionable_steps, build_vision_snapshot};
use crate::skill_preferences::{SkillConstraints, shop_preferences};
use uma_core::{SkillBuyRule, SkillPrefConfig};

fn breeder_option(catalog: &GameCatalog, id: u32, cost: u32, option_id: &str, family_id: &str) -> Result<BreederOption, SkillPlanningError> {
    let sk = catalog
        .skill_by_id(id)
        .ok_or(SkillPlanningError::Invalid("missing breeder skill"))?;
    Ok(BreederOption {
        option_id: option_id.into(),
        family_id: family_id.into(),
        final_skill_id: id,
        group_id: u32::try_from(sk.group_id)
            .map_err(|_| SkillPlanningError::Invalid("invalid breeder skill group"))?,
        rarity: u8::try_from(sk.rarity)
            .map_err(|_| SkillPlanningError::Invalid("invalid breeder skill rarity"))?,
        cost,
        is_double_circle: sk.name.ends_with('◎'),
        is_inherited_unique: id / 100_000 == 9,
        is_negative: sk.rate < 0 || sk.grade < 0,
        race_bashin: None,
    })
}

/// Score the normalized purchase options with the same priors used by a live shop.
fn plan_breeding_portfolio(
    catalog: &GameCatalog,
    snapshot: &crate::skill_dp::SkillSnapshot,
    priors: &BreederPriors,
    mut bctx: BreederContext,
    prefs: &SkillPrefConfig,
    visit: SkillShopVisit,
    debuffs: &[u32],
) -> Result<Option<crate::BreederPlan>, SkillPlanningError> {
    // A skill that leaves no factor worth anything does not fill up the points.
    let scored = |id| breeder_option(catalog, id, 0, "", "")
        .is_ok_and(|option| priors.option_factor_utility(&option, &bctx) > 0.0);
    let (constraints, budget) = match SkillConstraints::for_shop(catalog, snapshot, prefs, visit, debuffs, &scored) {
        Ok(settings) => settings,
        Err(SkillPlanningError::BelowMinimum) if bctx.min_bashin_floor == 0.0 => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut options = Vec::new();
    let mut replaced_utility = std::collections::HashMap::new();
    for (i, o) in snapshot.options.iter().enumerate() {
        if !constraints.allows(i) {
            continue;
        }
        let option = |id, cost| breeder_option(catalog, id, cost, &o.option_id, &o.family_id);
        // Only previously learned skills contribute to the baseline. Quoted
        // steps in the current purchase path have not earned a factor yet.
        for &id in &o.replaces_skill_ids {
            let previous = priors.option_factor_utility(&option(id, 0)?, &bctx);
            *replaced_utility.entry(o.final_skill_id).or_default() += previous;
        }
        options.push(option(o.final_skill_id, o.cost)?);
    }

    bctx.budget_pt = budget;
    priors
        .plan_constrained(&options, &bctx, &constraints, &replaced_utility)
        .map_err(|e| match e {
            BreederError::MissingVisualAptitude(m) => SkillPlanningError::MissingVisualAptitude(m),
            BreederError::InfeasibleFloor { floor, max_achievable } =>
                SkillPlanningError::InfeasibleFloor { floor, max_achievable },
            other => SkillPlanningError::Model(other.to_string()),
        }).map(Some)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SkillShopVisit {
    pub turn: Option<u16>,
    pub post_career: bool,
}

impl GameCatalog {
    /// False for a row a wishes-only visit cannot use at any price.
    pub fn price_matters(&self, title: &str, prefs: &SkillPrefConfig, visit: SkillShopVisit) -> bool {
        let staged = prefs.staged_budgets.iter().any(|s| visit.turn.is_some_and(|t| (s.min_turn..=s.max_turn).contains(&t))
            && !s.allowed_skill_tiers.is_empty());
        if visit.post_career || staged || prefs.buy_rule == SkillBuyRule::BestValue {
            return true;
        }
        self.find_skill_by_ocr(title, true).is_some_and(|skill| prefs.wished_skills().any(|id| {
            id == skill.id || skill.group_id > 0 && self.skill_by_id(id).is_some_and(|s| s.group_id == skill.group_id)
        }))
    }
}

pub fn plan_vision_breeding_skills(
    catalog: &GameCatalog, current_sp: u32, offers: &[ScannedSkillOffer],
    priors: &BreederPriors, context: &BreederContext, prefs: &SkillPrefConfig, visit: SkillShopVisit,
) -> Result<VisionSkillPlan, SkillPlanningError> {
    let mut built = build_vision_snapshot(catalog, current_sp, offers, prefs);
    built.unread_price_offers.retain(|title| catalog.price_matters(title, prefs, visit));
    let effective = shop_preferences(prefs, visit.post_career, &built.purple_debuff_ids, visit.turn);
    let Some(solved) = plan_breeding_portfolio(catalog, &built.snapshot, priors, context.clone(), &effective, visit, &built.purple_debuff_ids)? else {
        return Ok(VisionSkillPlan {
            unmatched_ocr: built.unmatched_ocr,
            unread_price_offers: built.unread_price_offers,
            ..Default::default()
        });
    };
    let mut chosen = solved.option_ids;
    if let Some(stage) = effective.staged_budgets.iter().find(|stage|
        visit.turn.is_some_and(|t| (stage.min_turn..=stage.max_turn).contains(&t)) && stage.allow_fallback_skills)
    {
        // Following a preferred prerequisite can reveal a new gold/circle quote. Buy the
        // preferred steps first, then recompute the rest of the same portfolio on that quote.
        let priority: std::collections::BTreeSet<_> = stage.allowed_skill_tiers.iter().flatten().copied()
            .chain(effective.must_buy().iter().copied()).collect();
        let selected = built.snapshot.options.iter().filter(|option| chosen.contains(&option.option_id));
        let mut preferred = Vec::new();
        let mut preferred_ids = Vec::new();
        for option in selected.filter(|option| priority.contains(&option.final_skill_id)) {
            preferred.push(option.option_id.clone());
            preferred_ids.extend(option.purchase_path.iter().map(|step| step.skill_id));
        }
        if catalog.has_curated_skill_followup(&preferred_ids, &effective, visit) {
            chosen = preferred;
        }
    }
    let (selected_names, selected_skill_ids, total_cost) = actionable_steps(&built.offer_order, &chosen);
    let degraded_factor_only = matches!(
        context.missing_aptitude_policy,
        MissingAptitudePolicy::DegradeToBreederFactorOnly
    ) && !context.aptitudes.missing_fields().is_empty()
        && context.min_bashin_floor <= 1e-9;
    let degradation_reason = degraded_factor_only.then(|| "missing_visual_aptitude_factor_only".into());
    Ok(VisionSkillPlan {
        selected_names,
        selected_skill_ids,
        total_cost,
        utility: (solved.total_breeder_utility * 10_000.0).round_ties_even() as i64,
        unmatched_ocr: built.unmatched_ocr,
        unread_price_offers: built.unread_price_offers,
        degradation_reason,
        warnings: solved.warnings,
    })
}
