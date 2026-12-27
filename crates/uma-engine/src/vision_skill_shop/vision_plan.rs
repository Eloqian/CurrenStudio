use std::sync::Arc;
use uma_brain::{
    BreederContext, BreederPriors, CareerTier, GameCatalog, MissingAptitudePolicy,
    ObservedAptitudes, ScannedSkillOffer, SkillPlanningError, SkillShopVisit, VisionSkillPlan,
    plan_vision_breeding_skills,
};
use uma_core::{AptitudeProvenance, FactorTargetConfig, SkillPrefConfig};
use uma_vision::ObservedSkillShop;
use crate::CommittedSnapshot;
use super::{SkillVisitPhase, VisionSkillShopController};

#[derive(Clone, Default)]
pub(crate) struct ShopContext {
    pub visit_phase: SkillVisitPhase,
    pub aptitude_provenance: AptitudeProvenance,
    pub aptitude_revision: Option<u64>,
    pub observed_trainee_id: Option<u32>,
    pub breeder_priors: Option<Arc<BreederPriors>>,
    pub aptitudes: ObservedAptitudes,
    pub factor_targets: FactorTargetConfig,
}

impl ShopContext {
    pub(crate) fn for_live_runtime(priors: Option<&Arc<BreederPriors>>) -> Self {
        Self { breeder_priors: priors.cloned(), ..Default::default() }
    }
    pub(crate) fn project_aptitudes(&mut self, tracker: &crate::vision_aptitudes::AptitudeTracker, surface: uma_core::RaceSurface) {
        (self.aptitudes, self.aptitude_provenance, self.aptitude_revision) = tracker.project(Some(surface), None);
    }
    pub(super) fn visit(&self, turn: Option<u16>) -> SkillShopVisit {
        SkillShopVisit { turn, post_career: self.visit_phase == SkillVisitPhase::PostCareer }
    }
    fn approval(&self) -> Approval {
        Approval {
            phase: self.visit_phase, source: self.aptitude_provenance,
            revision: self.aptitude_revision, trainee_id: self.observed_trainee_id, aptitudes: self.aptitudes,
            factor_targets: self.factor_targets.clone(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Approval {
    phase: SkillVisitPhase,
    source: AptitudeProvenance,
    revision: Option<u64>,
    trainee_id: Option<u32>,
    aptitudes: ObservedAptitudes,
    factor_targets: FactorTargetConfig,
}

pub(super) struct VisionPlanCache {
    run_id: String,
    turn: Option<u16>,
    sp: u32,
    offers: Vec<ScannedSkillOffer>,
    priors: Arc<BreederPriors>,
    approval: Approval,
    pub(super) prefs: SkillPrefConfig,
    plan: VisionSkillPlan,
}

impl VisionSkillShopController {
    pub(super) fn approved_for(&self, prefs: &SkillPrefConfig, ctx: &ShopContext, turn: Option<u16>) -> bool {
        self.cached_vision_plan.as_ref().is_some_and(|c| {
            c.turn == turn && c.approval == ctx.approval()
                && c.prefs == self.budget_for_round(prefs, turn)
                && ctx.breeder_priors.as_ref().is_some_and(|p| Arc::ptr_eq(p, &c.priors))
        })
    }
}

pub(super) fn plan_vision_offers_cached(
    ctrl: &mut VisionSkillShopController, game: &CommittedSnapshot, shop: &ObservedSkillShop,
    catalog: &GameCatalog, offers: &[ScannedSkillOffer], prefs: &SkillPrefConfig, ctx: ShopContext,
) -> Result<VisionSkillPlan, SkillPlanningError> {
    let sp = shop.skill_pt.ok_or(SkillPlanningError::Invalid("skill points unobserved"))?;
    let turn = game.valid_turn();
    let priors = ctx.breeder_priors.as_ref().ok_or_else(|| SkillPlanningError::Model("skill_data_missing".into()))?;
    let approval = ctx.approval();
    let round_prefs = ctrl.budget_for_round(prefs, turn);
    if let Some(cache) = &ctrl.cached_vision_plan
        && cache.turn == turn && cache.run_id == game.identity.run_id && cache.sp == sp
        && cache.offers == offers && cache.prefs == round_prefs && cache.approval == approval
        && Arc::ptr_eq(&cache.priors, priors)
    {
        return Ok(cache.plan.clone());
    }
    ctrl.cached_vision_plan = None;
    let mut context = BreederContext {
        aptitudes: ctx.aptitudes, surface: prefs.surface as u8,
        career_tier: if turn.is_some_and(|t| t <= 48) { CareerTier::Classic } else { CareerTier::Senior },
        missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly,
        ..Default::default()
    };
    let visit = ctx.visit(turn);
    if visit.post_career {
        context.score_factors(catalog, priors, &ctx.factor_targets, &round_prefs);
    }
    let mut plan = plan_vision_breeding_skills(catalog, sp, offers, priors, &context, &round_prefs, visit)?;
    plan.warnings.push("WarningCode::BreederLineageAndSharedWinsUnobserved".into());
    ctrl.cached_vision_plan = Some(VisionPlanCache {
        run_id: game.identity.run_id.clone(), turn, offers: offers.to_vec(), sp, approval,
        priors: Arc::clone(priors), prefs: round_prefs, plan: plan.clone(),
    });
    Ok(plan)
}

/// The player named no skill, so a visit during the career buys nothing.
pub(crate) fn nothing_configured() -> crate::SkillPlanSummary {
    crate::SkillPlanSummary {
        note: "No skill is configured, so nothing is bought during the career".into(),
        degradation_reason: Some("no_configured_skills".into()), ..Default::default()
    }
}

pub(super) fn plan_to_summary(cache: &VisionPlanCache, offers: &[ScannedSkillOffer], cat: &GameCatalog) -> crate::SkillPlanSummary {
    let plan = &cache.plan;
    if cache.approval.phase != SkillVisitPhase::PostCareer && !cache.prefs.can_buy_mid_career(cache.turn.unwrap_or(0)) {
        return nothing_configured();
    }
    let purchase_order: Vec<uma_brain::PurchaseStep> = plan
        .selected_skill_ids
        .iter()
        .filter_map(|&skill_id| {
            let cost = offers.iter()
                .find(|o| o.buyable_now && cat.find_skill_by_ocr(&o.name_ocr, true)
                    .is_some_and(|s| s.id == skill_id))
                .and_then(|o| o.cost)?;
            Some(uma_brain::PurchaseStep { skill_id, cost })
        })
        .collect();
    crate::SkillPlanSummary {
        total_cost: plan.total_cost, score: plan.utility as f64, purchase_order,
        note: format!("Purchased portfolio ({} skills)",plan.selected_skill_ids.len()),
        degradation_reason: plan.degradation_reason.clone(),
        degradation_detail: plan.degradation_reason.as_ref().map(|_| "Incomplete visual aptitudes".into()),
        warnings: plan.warnings.clone(),
    }
}

pub(super) fn error_to_summary(err: &SkillPlanningError) -> crate::SkillPlanSummary {
    let reason = match err {
        SkillPlanningError::Model(text) if text == "skill_data_missing" => "skill_data_missing",
        SkillPlanningError::Invalid(_) => "invalid_skill_snapshot",
        _ => "skill_plan_unavailable",
    };
    crate::SkillPlanSummary {
        note: "Skill plan unavailable".into(),
        degradation_reason: Some(reason.into()), degradation_detail: Some(err.to_string()), ..Default::default()
    }
}
