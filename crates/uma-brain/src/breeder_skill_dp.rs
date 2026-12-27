//! Deterministic breeding (white-factor) Skill Utility Optimizer.
//!
//! Uses exact multi-choice 2D Pareto DP enforcing a hard `min_bashin_floor`
//! with optional curated tiers preceding `(round6(u), -cost, round6(true_b), -len, ids)`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;

pub use crate::breeder_skill_types::{
    BreederContext, BreederError, BreederItemBreakdown, BreederOption, BreederPlan, CareerTier,
    DedupMode,
};
use crate::skill_preferences::SkillConstraints;

#[derive(Deserialize)]
struct RawAffinity {
    shared_g1_bonus_per_win: f64,
}

#[derive(Deserialize)]
struct RawDedup {
    already_owned_floor: f64,
}

#[derive(Deserialize)]
struct RawPriors {
    schema_version: u32,
    white_factor_group_ids: Vec<u32>,
    white_factor_base_drop_rate: HashMap<String, f64>,
    parent_chain_boost_per_copy: f64,
    max_drop_rate: f64,
    star_distribution_by_rank_tier: HashMap<String, Vec<f64>>,
    default_star_utility: Vec<f64>,
    inspiration_base_rate_by_star: HashMap<String, f64>,
    inspiration_events_per_career: u32,
    affinity_mechanics: RawAffinity,
    default_dedup: RawDedup,
    #[serde(default)]
    career_survival_bashin: Vec<(u8, u8, u32, f64)>,
    #[serde(default)]
    career_survival_bashin_pooled: Vec<(u8, u32, f64)>,
}

/// Versioned white-factor prior tables loaded from `breeder_priors_v1.json`.
#[derive(Clone, Debug)]
pub struct BreederPriors {
    factorable_groups: HashSet<u32>,
    drop_rates: HashMap<String, f64>,
    parent_boost: f64,
    max_drop: f64,
    star_dists: HashMap<String, Vec<f64>>,
    star_util: Vec<f64>,
    insp_rates: BTreeMap<u8, f64>,
    insp_events: i32,
    shared_g1_bonus: f64,
    owned_floor: f64,
    career_ts: HashMap<(u8, u8, u32), f64>,
    career_t: HashMap<(u8, u32), f64>,
}

#[derive(Clone)]
struct DpState {
    tiers: Vec<u16>,
    u: f64,
    b_cap: f64,
    true_b: f64,
    ids: Vec<usize>,
}

fn round6(x: f64) -> i64 {
    (x * 1_000_000.0).round_ties_even() as i64
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round_ties_even() / 10_000.0
}

impl DpState {
    fn rank(&self, cost: u32, other: &Self, other_cost: u32) -> Ordering {
        self.tiers
            .cmp(&other.tiers)
            .then_with(|| round6(self.u).cmp(&round6(other.u)))
            .then_with(|| other_cost.cmp(&cost))
            .then_with(|| round6(self.true_b).cmp(&round6(other.true_b)))
            .then_with(|| other.ids.len().cmp(&self.ids.len()))
            .then_with(|| other.ids.cmp(&self.ids))
    }
}

fn prune_pareto(mut states: Vec<DpState>) -> Vec<DpState> {
    // Feasibility uses a 1e-9 epsilon. Rounding capacity to six decimals here
    // would allow an infeasible, higher-utility option to dominate a feasible one.
    states.sort_by(|a, b| b.b_cap.total_cmp(&a.b_cap).then_with(|| b.rank(0, a, 0)));
    let mut out = Vec::with_capacity(states.len());
    for s in states {
        if out.last().is_none_or(|best| s.rank(0, best, 0).is_gt()) {
            out.push(s);
        }
    }
    out
}

impl BreederPriors {
    pub fn load(path: &Path) -> Result<Self, BreederError> {
        let raw = std::fs::read_to_string(path).map_err(|e| BreederError::Io(e.to_string()))?;
        Self::from_json_str(&raw)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, BreederError> {
        let r: RawPriors =
            serde_json::from_str(raw).map_err(|e| BreederError::Json(e.to_string()))?;
        if r.schema_version != 1 {
            return Err(BreederError::Invalid("unsupported breeder priors schema"));
        }
        if !r.star_distribution_by_rank_tier.contains_key("below_ss") {
            return Err(BreederError::Invalid(
                "missing below_ss fallback star distribution",
            ));
        }
        let mut insp_rates = BTreeMap::new();
        for (k, v) in r.inspiration_base_rate_by_star {
            let star = k
                .parse::<u8>()
                .map_err(|_| BreederError::Invalid("non-numeric inspiration star key"))?;
            insp_rates.insert(star, v);
        }
        Ok(Self {
            factorable_groups: r.white_factor_group_ids.into_iter().collect(),
            drop_rates: r.white_factor_base_drop_rate,
            parent_boost: r.parent_chain_boost_per_copy,
            max_drop: r.max_drop_rate,
            star_dists: r.star_distribution_by_rank_tier,
            star_util: r.default_star_utility,
            insp_rates,
            insp_events: r.inspiration_events_per_career as i32,
            shared_g1_bonus: r.affinity_mechanics.shared_g1_bonus_per_win,
            owned_floor: r.default_dedup.already_owned_floor,
            career_ts: r
                .career_survival_bashin
                .into_iter()
                .map(|x| ((x.0, x.1, x.2), x.3))
                .collect(),
            career_t: r
                .career_survival_bashin_pooled
                .into_iter()
                .map(|x| ((x.0, x.1), x.2))
                .collect(),
        })
    }

    pub fn skill_tier(&self, opt: &BreederOption) -> &'static str {
        if opt.is_negative {
            "negative_purple"
        } else if opt.is_inherited_unique {
            "inherited_unique"
        } else if (3..=5).contains(&opt.rarity) {
            "native_unique"
        } else if !self.factorable_groups.contains(&opt.group_id) {
            "non_factorable"
        } else if opt.rarity == 6 {
            "evolution"
        } else if opt.rarity == 2 {
            "gold"
        } else if opt.is_double_circle {
            "double_circle"
        } else {
            "white_single"
        }
    }

    pub fn affinity_multiplier(&self, ctx: &BreederContext) -> f64 {
        let eff = ctx.base_affinity + f64::from(ctx.shared_g1_wins) * self.shared_g1_bonus;
        1.0 + eff / 100.0
    }

    pub fn drop_probability(&self, opt: &BreederOption, ctx: &BreederContext) -> f64 {
        let tier = self.skill_tier(opt);
        let base = self.drop_rates.get(tier).copied().unwrap_or(0.0);
        if base <= 0.0 {
            return 0.0;
        }
        let p_copies = ctx
            .parent_owned_copies
            .get(&opt.group_id)
            .copied()
            .unwrap_or(0)
            .min(2);
        (base * (1.0 + self.parent_boost * f64::from(p_copies))).min(self.max_drop)
    }

    fn star_distribution(&self, ctx: &BreederContext) -> &[f64] {
        self.star_dists.get(&ctx.eval_rank_tier).unwrap_or(&self.star_dists["below_ss"])
    }

    /// The average of a value per star over the stars a new white factor gets.
    pub(crate) fn star_average(&self, ctx: &BreederContext, by_stars: &[f64]) -> f64 {
        self.star_distribution(ctx).iter().zip(by_stars).map(|(p, value)| p * value).sum()
    }

    pub fn option_factor_utility(&self, opt: &BreederOption, ctx: &BreederContext) -> f64 {
        let p_drop = self.drop_probability(opt, ctx);
        if p_drop <= 0.0 {
            return 0.0;
        }
        let w = ctx
            .target_group_weights
            .get(&opt.group_id)
            .copied()
            .unwrap_or(ctx.default_factor_weight);
        if w <= 0.0 {
            return 0.0;
        }
        let aff_mult = self.affinity_multiplier(ctx);
        let p_copies = ctx
            .parent_owned_copies
            .get(&opt.group_id)
            .copied()
            .unwrap_or(0)
            .min(2);
        let gp_copies = ctx
            .grandparent_owned_copies
            .get(&opt.group_id)
            .copied()
            .unwrap_or(0)
            .min(4);

        match ctx.dedup_mode {
            DedupMode::DiminishingCoverage => {
                let e_star = self.star_average(ctx, &self.star_util);
                let dedup = ((1.0 - ctx.parent_copy_decay).powi(i32::from(p_copies))
                    * (1.0 - ctx.grandparent_copy_decay).powi(i32::from(gp_copies)))
                .max(self.owned_floor);
                w * p_drop * e_star * dedup * (aff_mult / 2.2)
            }
            DedupMode::MarginalInspirationProb => {
                let avg_anc_rate = (0.06 * aff_mult).min(0.95);
                let existing = i32::from(p_copies) + i32::from(gp_copies);
                let p_miss_exist = (1.0 - avg_anc_rate).powi(existing);
                let p_hit_exist = 1.0 - p_miss_exist.powi(self.insp_events);
                let mut exp_hit = 0.0;
                for (idx, &sp) in self.star_distribution(ctx).iter().enumerate() {
                    let star = (idx + 1) as u8;
                    let r_new =
                        (self.insp_rates.get(&star).copied().unwrap_or(0.0) * aff_mult).min(0.95);
                    let p_miss_new = p_miss_exist * (1.0 - r_new);
                    exp_hit += sp * (1.0 - p_miss_new.powi(self.insp_events));
                }
                let delta = (exp_hit - p_hit_exist).max(0.0);
                w * p_drop * delta * 100.0
            }
        }
    }

    pub fn option_race_bashin(&self, opt: &BreederOption, ctx: &BreederContext) -> f64 {
        if let Some(v) = opt.race_bashin {
            return v;
        }
        let ti = match ctx.career_tier {
            CareerTier::Classic => 0,
            CareerTier::Senior => 1,
        };
        self.career_ts
            .get(&(ti, ctx.surface, opt.final_skill_id))
            .or_else(|| self.career_t.get(&(ti, opt.final_skill_id)))
            .copied()
            .unwrap_or(0.0)
    }

    pub fn plan(
        &self,
        options: &[BreederOption],
        ctx: &BreederContext,
    ) -> Result<BreederPlan, BreederError> {
        self.plan_constrained(options, ctx, &SkillConstraints::default(), &HashMap::new())
    }

    pub(crate) fn plan_constrained(
        &self,
        options: &[BreederOption],
        ctx: &BreederContext,
        constraints: &SkillConstraints,
        replaced_utility: &HashMap<u32, f64>,
    ) -> Result<BreederPlan, BreederError> {
        let floor = ctx.min_bashin_floor;
        if !floor.is_finite() || floor < 0.0 {
            return Err(BreederError::Invalid(
                "min_bashin_floor must be finite and >= 0",
            ));
        }
        let (_, warnings) = ctx
            .aptitudes
            .resolve(ctx.missing_aptitude_policy, floor > 0.0)
            .map_err(BreederError::MissingVisualAptitude)?;

        let mut families: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, o) in options.iter().enumerate() {
            families.entry(o.family_id.as_str()).or_default().push(i);
        }
        let opt_u: Vec<f64> = options
            .iter()
            .map(|o| {
                // Live utility is reported in ten-thousandths of a factor unit.
                self.option_factor_utility(o, ctx)
                    - replaced_utility.get(&o.final_skill_id).copied().unwrap_or_default()
                    + constraints.tier_bonus(o.final_skill_id) as f64 / 10_000.0
            })
            .collect();
        let opt_b: Vec<f64> = options
            .iter()
            .map(|o| self.option_race_bashin(o, ctx))
            .collect();
        if opt_u.iter().any(|x| !x.is_finite()) {
            return Err(BreederError::Invalid("factor utility must be finite"));
        }
        if opt_b.iter().any(|x| !x.is_finite()) {
            return Err(BreederError::Invalid("race_bashin must be finite"));
        }
        let need_floor = floor > 1e-9;
        let all_nonneg_b = opt_b.iter().all(|&x| x >= 0.0);

        let mut dp: BTreeMap<u32, Vec<DpState>> = BTreeMap::from([(
            0,
            vec![DpState {
                tiers: vec![0; constraints.curated_tier_count()],
                u: 0.0,
                b_cap: 0.0,
                true_b: 0.0,
                ids: Vec::new(),
            }],
        )]);
        for fam_opts in families.values() {
            let mut nxt: BTreeMap<u32, Vec<DpState>> = BTreeMap::new();
            for (cost, frontier) in &dp {
                nxt.entry(*cost)
                    .or_default()
                    .extend(frontier.iter().cloned());
                for &oi in fam_opts.iter() {
                    let Some(nc) = cost.checked_add(options[oi].cost) else {
                        continue;
                    };
                    if nc > ctx.budget_pt {
                        continue;
                    }
                    let ranks = constraints.tier_ranks(options[oi].final_skill_id);
                    let du = opt_u[oi];
                    let db = opt_b[oi];
                    let bucket = nxt.entry(nc).or_default();
                    for st in frontier {
                        let ntb = st.true_b + db;
                        let nb = if need_floor {
                            if all_nonneg_b {
                                (st.b_cap + db).min(floor)
                            } else {
                                ntb
                            }
                        } else {
                            0.0
                        };
                        let mut ids = st.ids.clone();
                        ids.push(oi);
                        let mut tiers = st.tiers.clone();
                        for &idx in ranks {
                            tiers[idx] += 1;
                        }
                        bucket.push(DpState {
                            tiers,
                            u: st.u + du,
                            b_cap: nb,
                            true_b: ntb,
                            ids,
                        });
                    }
                }
            }
            for lst in nxt.values_mut() {
                let candidates = std::mem::take(lst);
                if need_floor {
                    *lst = prune_pareto(candidates);
                } else if let Some(best) = candidates.into_iter().max_by(|a, b| a.rank(0, b, 0)) {
                    *lst = vec![best];
                }
            }
            dp = nxt;
        }

        let mut best: Option<(u32, DpState)> = None;
        let mut max_bashin = f64::NEG_INFINITY;
        for (cost, frontier) in dp {
            for st in frontier {
                max_bashin = max_bashin.max(st.true_b);
                if (!need_floor || st.true_b + 1e-9 >= floor)
                    && best
                        .as_ref()
                        .is_none_or(|(bc, bs)| st.rank(cost, bs, *bc).is_gt())
                {
                    best = Some((cost, st));
                }
            }
        }
        let Some((cost, chosen)) = best else {
            return Err(BreederError::InfeasibleFloor {
                floor,
                max_achievable: max_bashin,
            });
        };

        let mut chosen_sorted = chosen.ids;
        chosen_sorted.sort_by(|&a, &b| {
            options[a]
                .final_skill_id
                .cmp(&options[b].final_skill_id)
                .then_with(|| options[a].option_id.cmp(&options[b].option_id))
        });
        let breakdown = chosen_sorted
            .iter()
            .map(|&i| {
                let o = &options[i];
                BreederItemBreakdown {
                    option_id: o.option_id.clone(),
                    skill_id: o.final_skill_id,
                    group_id: o.group_id,
                    tier: self.skill_tier(o),
                    cost: o.cost,
                    drop_prob: round4(self.drop_probability(o, ctx)),
                    factor_utility: round4(opt_u[i]),
                    utility_per_100pt: round4(opt_u[i] / f64::from(o.cost.max(1)) * 100.0),
                    race_bashin: round4(opt_b[i]),
                }
            })
            .collect();
        Ok(BreederPlan {
            option_ids: chosen_sorted
                .iter()
                .map(|&i| options[i].option_id.clone())
                .collect(),
            final_skill_ids: chosen_sorted
                .iter()
                .map(|&i| options[i].final_skill_id)
                .collect(),
            total_cost: cost,
            total_breeder_utility: round4(chosen.u),
            total_race_bashin: round4(chosen.true_b),
            floor_satisfied: true,
            warnings,
            item_breakdown: breakdown,
        })
    }
}
