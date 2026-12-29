use std::collections::BTreeSet;
use uma_core::{ActionIntent, ConsumableKind, SceneId, SnapshotIdentity};

use super::{ListSwipe, ScenarioContext, button, navigate, spend, stop, tap, wait};
use crate::vision_skill_shop::{
    skill_policy_signature,
};
use crate::flow::Point;

/// No recording shows where the button of the crane game lies, so the player plays it.
pub(crate) const CRANE_GAME: &str = "crane game is played by hand";

#[derive(Debug)]
pub struct SkillTraits {
    pub id: u32,
    pub double_circle: bool,
    pub max_discount: bool,
}

#[derive(Default, Debug)]
pub struct SkillListObservation {
    pub open: Option<Point>,
    pub career_completion: Option<Point>,
    /// The pages that fix a factor when the career ends.
    pub factor_order: Option<uma_vision::FactorOrderPage>,
    /// Gesture towards the next planned skill when it lies outside the visible rows.
    pub scroll: Option<ListSwipe>,
    pub traits: Vec<SkillTraits>,
    /// Detail row opens a price confirmation. Direct purchase rows stay in SkillScreen::offers.
    pub details: Vec<(u32, Point)>,
    /// Visible (id, family, rank, target). Banned rows still supply checkbox evidence.
    pub(crate) evolution_rows: Vec<(u32, i32, crate::vision_skill_shop::evo_bind::EvolutionRank, Point)>,
    pub(crate) evolution_unfinished: bool,
    pub(crate) evolution_stay: Option<StayGold>,
    pub(crate) evolution_scroll_up: Option<ListSwipe>,
    pub(crate) evolution_list_confirm: Option<Point>,
    pub evolution: BTreeSet<u32>,
    pub evolution_checked: BTreeSet<u32>,
    pub evolution_select_tap: Option<Point>,
    pub evolution_confirm: Option<(BTreeSet<u32>, Point)>,
    pub evolution_skip: Option<Point>,
    pub evolution_complete: Option<Point>,
    /// On the pages behind the choice: the way on, and the way back to it.
    pub evolution_go_on: Option<Point>,
    pub evolution_back: Option<Point>,
    pub(crate) scenario_options: Vec<ScenarioOption>,
    /// How many more the page takes.
    pub(crate) scenario_left: Option<u8>,
    pub(crate) scenario_unread: bool,
}

/// The whole page of evolutions while every gold skill is to stay as it is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StayGold {
    /// A 不进化 that is not chosen yet.
    pub select: Option<Point>,
    /// The way on, as long as no evolution is chosen.
    pub confirm: Option<Point>,
}

/// An evolution of the scenario that can be ticked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScenarioOption {
    pub id: u32,
    pub checked: bool,
    pub wanted: bool,
    pub target: Point,
}

mod evolution;
mod factors;
mod order;
mod scenario_evolution;
pub(crate) use factors::RerollOffer;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SkillVisitPurpose {
    MidCareer,
    PostCareer,
}

impl SkillVisitPurpose {
    fn from_post(post: bool) -> Self {
        if post { Self::PostCareer } else { Self::MidCareer }
    }
}

#[derive(Default)]
pub(crate) struct RunResults {
    evolution: Option<evolution::Portfolio>,
    /// The end of the career was on the screen and no choice of evolutions since. A trainee without
    /// one gets the page of the scenario first, and going back from there only opens it again.
    no_evolution_choice: bool,
    scenario: Option<scenario_evolution::Ticks>,
    asked: Option<factors::Asked>,
    /// Career in which the price of a reroll was refused or never read.
    rerolls_over: Option<RunKey>,
    order: Option<order::Order>,
    last_run: Option<RunKey>,
    /// Career that already has a roll worth keeping, so no TP goes into another one.
    hit_run: Option<RunKey>,
    /// Career whose accepted roll is the target the session stops for.
    target_run: Option<RunKey>,
    // The existing dispatch callback only gets identity and turn. Bind the
    // proposed exit's purpose and policy before dispatch, never its success.
    pub(super) skill_visit: Option<(bool, u64)>,
    pub(super) skills_finished: Option<(SnapshotIdentity, u16, SkillVisitPurpose, u64)>,
    pub(crate) completed: u32,
}

type RunKey = (String, String);

fn run_key(identity: &SnapshotIdentity) -> RunKey {
    (identity.instance_id.clone(), identity.run_id.clone())
}

fn same_run(a: &SnapshotIdentity, b: &SnapshotIdentity) -> bool {
    a.instance_id == b.instance_id && a.run_id == b.run_id && a.source_epoch == b.source_epoch
}

impl RunResults {
    pub(super) fn mark_skills_finished_for(
        &mut self, identity: &SnapshotIdentity, turn: u16, post: bool, policy_sig: u64,
    ) {
        self.skills_finished = Some((identity.clone(), turn, SkillVisitPurpose::from_post(post), policy_sig));
    }

    pub(super) fn is_skills_finished_for(
        &self, identity: &SnapshotIdentity, turn: u16, post: bool, policy_sig: u64,
    ) -> bool {
        self.finished_visit(identity, turn) == Some((SkillVisitPurpose::from_post(post), policy_sig))
    }

    pub(super) fn finished_visit(
        &self, identity: &SnapshotIdentity, turn: u16,
    ) -> Option<(SkillVisitPurpose, u64)> {
        let (id, t, purpose, sig) = self.skills_finished.as_ref()?;
        (same_run(id, identity) && *t == turn).then_some((*purpose, *sig))
    }

    pub(crate) fn mark_vision_run_completed(&mut self, identity: &SnapshotIdentity) -> bool {
        let key = run_key(identity);
        if self.last_run.as_ref() != Some(&key) {
            self.last_run = Some(key);
            self.completed += 1;
            true
        } else {
            false
        }
    }

    /// The career that ended last kept the roll the session stops for.
    pub(crate) fn target_kept(&self) -> bool {
        self.target_run.is_some() && self.target_run == self.last_run
    }

    pub(crate) fn revert_unsent(&mut self, identity: &SnapshotIdentity, intent: &ActionIntent) {
        if let Some(portfolio) = &mut self.evolution {
            portfolio.revert_unsent(identity, intent);
        }
    }

    pub(crate) fn clear_uncommitted(&mut self) {
        self.evolution = None;
        self.scenario = None;
        self.asked = None;
    }

    pub(crate) fn decide(&mut self, ctx: &ScenarioContext<'_>) -> Option<ActionIntent> {
        if let Some(reason) = super::PrepFlow::stop_reason(ctx.screen.scene, &ctx.config.prep)
            .filter(|_| !ctx.skill_stop_answered)
        {
            return Some(stop(reason));
        }
        Some(match ctx.screen.scene {
            SceneId::CraneGame => stop(CRANE_GAME),
            SceneId::SkillEvolution => self.evolution(ctx),
            SceneId::SkillPurchase => self.purchase(ctx),
            // The factor controller has answered every page it could read.
            SceneId::FactorResult | SceneId::FactorConfirm =>
                wait(if ctx.awaiting_receipt { "await factor reroll receipt" } else { "await factor page" }),
            _ => return None,
        })
    }

    fn purchase(&mut self, ctx: &ScenarioContext<'_>) -> ActionIntent {
        let sig = skill_policy_signature(ctx.config);
        let prefs = &ctx.config.skill_prefs;
        let finished = self.is_skills_finished_for(&ctx.game.identity, ctx.game.turn, true, sig);
        let Some(skills) = &ctx.flow_input.skills else {
            let origin = &ctx.game.identity;
            if finished && let Some(intent) = self.order_factor(ctx) {
                return intent;
            }
            // The shop controller releases a modal only after the owning visit
            // finishes. A generic affirmative button never identifies completion.
            if ctx.flow_input.dismiss_notice.is_some() {
                if !finished && ctx.skill_list.career_completion.is_some() {
                    // Opened before this program started. The skills are looked at first.
                    return navigate(ctx.flow_input.dismiss_notice, "leave the end of the career for its skills");
                }
                return navigate(finished.then_some(()).and(ctx.skill_list.career_completion), "confirm career completion");
            }
            if finished && ctx.skill_list.open.is_some() {
                return navigate(ctx.flow_input.continue_button, "finish post-run skill hub");
            }
            let sp = ctx.game.valid_skill_pt();
            if let Some(open) = ctx.skill_list.open
                // Unread points do not hold up the run. The shop prints them too.
                && sp.is_none_or(|v| v > 0 && v >= prefs.min_pt_to_buy)
            {
                self.skill_visit = Some((true, sig));
                return tap(open, "open post-run skill purchase");
            }
            if sp.is_some_and(|v| v == 0 || (ctx.skill_list.open.is_some() && v < ctx.config.skill_prefs.min_pt_to_buy)) {
                self.mark_skills_finished_for(origin, ctx.game.turn, true, sig);
                return navigate(ctx.flow_input.continue_button, "finish zero-pt skill screen");
            }
            return wait("await skill plan");
        };
        let Some(remaining) = skills.purchase_path.strip_prefix(skills.purchased) else {
            return stop("purchase receipt differs from plan");
        };
        let list = &ctx.skill_list;
        let Some(&(id, cost)) = remaining.first() else {
            // A direct SkillScreen also serves scheduled mid-career purchases.
            // Only an observed final-hub opening can bind this path to PostCareer.
            let post = self.skill_visit.take() == Some((true, sig));
            self.mark_skills_finished_for(&ctx.game.identity, ctx.game.turn, post, sig);
            return tap(skills.finish, "finish skill purchases");
        };
        if skills.purchased.is_empty() && ctx.game.skill_pt < prefs.min_pt_to_buy {
            return tap(skills.finish, "below skill point threshold");
        }
        if cost > ctx.game.skill_pt {
            return stop("insufficient points for next skill");
        }
        let traits = list.traits.iter().find(|t| t.id == id);
        let discount_only = prefs.max_discount_only && self.skill_visit != Some((true, sig));
        if prefs.banned_skill_ids.contains(&id)
            || traits.is_some_and(|t| {
                prefs.avoid_double_circle && t.double_circle
                    || discount_only && !t.max_discount
            })
        {
            return stop("next planned skill conflicts with skill preferences");
        }
        if let Some((_, _, p)) = skills
            .offers
            .iter()
            .find(|(skill, price, _)| (*skill, *price) == (id, cost))
        {
            if traits.is_none()
                && (prefs.avoid_double_circle || discount_only)
            {
                return wait("await skill traits");
            }
            return spend(
                *p,
                ConsumableKind::PurchaseSkill,
                format!("skill-{id}-{cost}"),
            );
        }
        if skills.offers.iter().any(|(skill, _, _)| *skill == id) {
            return wait("await exact next skill and price");
        }
        if let Some(p) = button(&list.details, id) {
            return tap(p, "open planned skill");
        }
        list.scroll.map_or_else(
            || wait("await exact next skill and price"),
            |s| s.intent("scroll to planned skill"),
        )
    }
}
