//! A shop plan budgets the complete quoted family path, but only its currently
//! enabled first step may be purchased. The next scan must confirm the new price.

use super::{BTreeMap, BTreeSet, CatalogSkill, GameCatalog, PurchaseStep, SkillOption, SkillPrefConfig};

pub(crate) fn precedes(parent: &CatalogSkill, child: &CatalogSkill) -> bool {
    parent.group_id > 0
        && parent.group_id == child.group_id
        && ((parent.rate < 0 && child.rate > 0 && !child.name.ends_with('◎') && child.rarity == 1)
            || (parent.rate > 0 && parent.rarity == 1 && child.rarity == 2)
            || (parent.name.ends_with('○')
                && child.name.ends_with('◎')
                && parent.rate < child.rate))
}

impl GameCatalog {
    /// The other ring of a skill: from `○` to `◎` or back.
    pub fn ring(&self, skill: &CatalogSkill, from: char, to: char) -> Option<&CatalogSkill> {
        let stem = skill.name.strip_suffix(from)?;
        self.skills.values().find(|s| skill.group_id > 0 && s.group_id == skill.group_id
            && s.name.strip_suffix(to) == Some(stem))
    }

    /// A directly available gold row may include its white prerequisite in
    /// the displayed price. The confirmation lists both, but charges once.
    pub fn bundled_white_skill(&self, gold_id: u32) -> Option<&CatalogSkill> {
        let gold = self.skill_by_id(gold_id)?;
        if gold.rarity != 2 {
            return None;
        }
        let mut candidates = self.skills.values().filter(|s| s.cost > 0 && precedes(s, gold));
        let first = candidates.next()?;
        candidates.next().is_none().then_some(first)
    }
}

/// The list shows `◎` only after `○` was bought. A wished `◎` therefore counts as
/// an offer behind its `○`, at the catalog price with the same discount.
pub(super) fn hidden_rings<'a>(
    catalog: &'a GameCatalog,
    prefs: &SkillPrefConfig,
    options: &BTreeMap<u32, SkillOption>,
    locked: &[(&CatalogSkill, SkillOption)],
) -> Vec<(&'a CatalogSkill, SkillOption)> {
    options.values().filter_map(|first| {
        let base = &catalog.skills[&first.final_skill_id];
        let second = catalog.ring(base, '○', '◎')?;
        if !prefs.names(second.id) || options.contains_key(&second.id)
            || locked.iter().any(|(s, _)| s.id == second.id)
        {
            return None;
        }
        let (paid, full, next) = (u64::from(first.cost), u64::try_from(base.cost).ok()?, u64::try_from(second.cost).ok()?);
        let cost = u32::try_from((next * paid).div_ceil(full.max(1))).ok()?;
        let mut option = first.clone();
        option.option_id.clone_from(&second.name);
        option.final_skill_id = second.id;
        option.traits.double_circle = true;
        option.purchase_path = vec![PurchaseStep { skill_id: second.id, cost }];
        option.cost = cost;
        Some((second, option))
    }).collect()
}

pub(super) fn attach_paths(
    catalog: &GameCatalog,
    learned: &BTreeSet<u32>,
    options: &mut BTreeMap<u32, SkillOption>,
    mut locked: Vec<(&CatalogSkill, SkillOption)>,
    quotes: &mut [VisionQuote],
) {
    options.retain(|id, opt| {
        let skill = &catalog.skills[id];
        for &owned in learned {
            let parent = &catalog.skills[&owned];
            if skill.group_id > 0 && parent.group_id == skill.group_id {
                if !precedes(parent, skill) || !opt.replaces_skill_ids.is_empty() {
                    return false;
                }
                opt.replaces_skill_ids.insert(owned);
            }
        }
        true
    });
    locked.sort_by_key(|(skill, _)| (skill.rarity, skill.rate));
    for (child, mut opt) in locked {
        if options.contains_key(&child.id) || learned.contains(&child.id) {
            continue;
        }
        let mut parents = options
            .values()
            .filter(|p| precedes(&catalog.skills[&p.final_skill_id], child));
        let Some(parent) = parents.next() else {
            continue;
        };
        if parents.next().is_some() {
            continue; // Group membership alone cannot identify a branching prerequisite.
        }
        let Some(cost) = parent.cost.checked_add(opt.cost) else {
            continue;
        };
        opt.cost = cost;
        opt.traits.include(parent.traits);
        opt.purchase_path
            .splice(..0, parent.purchase_path.iter().cloned());
        opt.replaces_skill_ids
            .clone_from(&parent.replaces_skill_ids);
        let quote = quotes
            .iter_mut()
            .find(|q| q.step.skill_id == opt.purchase_path[0].skill_id)
            .expect("the first step is an enabled offer");
        quote.unlocks.push(opt.option_id.clone());
        options.insert(child.id, opt);
    }
}

pub(crate) struct VisionQuote {
    name: String,
    step: PurchaseStep,
    unlocks: Vec<String>,
}

impl VisionQuote {
    pub(super) fn new(opt: &SkillOption) -> Self {
        Self {
            name: opt.option_id.clone(),
            step: opt.purchase_path[0].clone(),
            unlocks: Vec::new(),
        }
    }
}

pub(crate) fn actionable_steps(
    quotes: &[VisionQuote],
    selected: &[String],
) -> (Vec<String>, Vec<u32>, u32) {
    let mut names = Vec::new();
    let mut ids = Vec::new();
    let mut cost = 0;
    for quote in quotes {
        if selected.contains(&quote.name) || quote.unlocks.iter().any(|id| selected.contains(id)) {
            names.push(quote.name.clone());
            ids.push(quote.step.skill_id);
            cost += quote.step.cost;
        }
    }
    ids.sort_unstable();
    (names, ids, cost)
}
